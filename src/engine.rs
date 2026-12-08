//! Motor: sondeo de archivos, construcción de comandos FFmpeg y ejecución con progreso.

use crate::model::*;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const CANCELLED: &str = "__cancelled__";

#[allow(unused_mut)]
pub fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

// ───────────────────────── utilidades ─────────────────────────

pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    if s.is_empty() {
        return None;
    }
    let mut total = 0.0;
    for (i, part) in s.rsplit(':').enumerate() {
        let v: f64 = part.trim().parse().ok()?;
        total += v * 60f64.powi(i as i32);
    }
    Some(total)
}

pub fn human_time(secs: f64) -> String {
    let t = secs.max(0.0) as u64;
    let (h, m, s) = (t / 3600, (t / 60) % 60, t % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn human_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.0} KB", b / 1e3)
    }
}

pub fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in s.chars() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    has = true;
                }
                c if c.is_whitespace() => {
                    if has || !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                        has = false;
                    }
                }
                _ => cur.push(c),
            },
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn find_ffmpeg(manual: &str) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = vec![];
    if !manual.trim().is_empty() {
        cands.push(PathBuf::from(manual.trim()));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }));
        }
    }
    cands.push(PathBuf::from("ffmpeg"));
    cands.into_iter().find(|p| {
        command(p)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

// ───────────────────────── sondeo ─────────────────────────

#[derive(Clone, Default, Debug)]
pub struct MediaInfo {
    pub duration: Option<f64>,
    pub dims: Option<(u32, u32)>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub fps: Option<f32>,
    pub size: u64,
}

impl MediaInfo {
    pub fn describe(&self) -> String {
        let mut p: Vec<String> = vec![];
        if let Some((w, h)) = self.dims {
            p.push(format!("{w}×{h}"));
        }
        if let Some(v) = &self.vcodec {
            p.push(v.clone());
        }
        if let Some(f) = self.fps {
            p.push(format!("{} fps", (f * 100.0).round() / 100.0));
        }
        if let Some(a) = &self.acodec {
            p.push(format!("audio {a}"));
        }
        if let Some(d) = self.duration {
            p.push(human_time(d));
        }
        if self.size > 0 {
            p.push(human_size(self.size));
        }
        p.join("  ·  ")
    }
}

pub fn probe(ffmpeg: &Path, path: &Path) -> MediaInfo {
    let txt = command(ffmpeg)
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(path)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).to_string())
        .unwrap_or_default();
    let mut info = MediaInfo {
        size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        ..Default::default()
    };
    if let Some(pos) = txt.find("Duration: ") {
        let t = txt[pos + 10..].split(',').next().unwrap_or("").trim().to_string();
        info.duration = parse_time(&t);
    }
    if let Some(l) = txt.lines().find(|l| l.contains("Video:") && !l.contains("attached pic")) {
        info.vcodec = l
            .split("Video: ")
            .nth(1)
            .and_then(|r| r.split(|c| c == ' ' || c == ',').next())
            .map(|s| s.to_string());
        for tok in l.split(|c| c == ' ' || c == ',' || c == '[') {
            if let Some((a, b)) = tok.split_once('x') {
                if let (Ok(w), Ok(h)) = (a.parse::<u32>(), b.parse::<u32>()) {
                    if w >= 64 && h >= 64 {
                        info.dims = Some((w, h));
                        break;
                    }
                }
            }
        }
        info.fps = l
            .split(',')
            .find(|p| p.trim().ends_with(" fps"))
            .and_then(|p| p.trim().trim_end_matches(" fps").trim().parse().ok());
    }
    if let Some(l) = txt.lines().find(|l| l.contains("Audio:")) {
        info.acodec = l
            .split("Audio: ")
            .nth(1)
            .and_then(|r| r.split(|c| c == ' ' || c == ',').next())
            .map(|s| s.to_string());
    }
    info
}

// ───────────────────────── capacidades ─────────────────────────

#[derive(Default, Clone)]
pub struct Caps {
    pub ok: HashSet<String>,
    pub ready: bool,
}

impl Caps {
    pub fn has(&self, name: &str) -> bool {
        self.ok.contains(name)
    }
    pub fn summary(&self) -> String {
        if !self.ready {
            return "detectando…".into();
        }
        let mut v = vec![];
        for (n, l) in [("nvenc", "NVIDIA NVENC"), ("amf", "AMD AMF"), ("qsv", "Intel QSV")] {
            let codecs: Vec<&str> = [("h264", "H.264"), ("hevc", "H.265"), ("av1", "AV1")]
                .iter()
                .filter(|(c, _)| self.has(&format!("{c}_{n}")))
                .map(|(_, t)| *t)
                .collect();
            if !codecs.is_empty() {
                v.push(format!("{l} ({})", codecs.join(", ")));
            }
        }
        if v.is_empty() {
            "sin aceleración por GPU".into()
        } else {
            v.join(" · ")
        }
    }
}

fn test_encoder(ffmpeg: &Path, name: &str) -> bool {
    command(ffmpeg)
        .args([
            "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
            "color=c=black:s=256x256:d=0.2", "-c:v", name, "-f", "null", "-",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn detect_caps(ffmpeg: &Path) -> Caps {
    let list = command(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let mut ok = HashSet::new();
    for n in [
        "libx264", "libx265", "libsvtav1", "libvpx-vp9", "libmp3lame", "libopus", "libvorbis",
        "prores_ks",
    ] {
        if list.contains(&format!(" {n} ")) {
            ok.insert(n.to_string());
        }
    }
    for n in [
        "h264_nvenc", "hevc_nvenc", "av1_nvenc", "h264_amf", "hevc_amf", "av1_amf", "h264_qsv",
        "hevc_qsv", "av1_qsv",
    ] {
        if list.contains(&format!(" {n} ")) && test_encoder(ffmpeg, n) {
            ok.insert(n.to_string());
        }
    }
    Caps { ok, ready: true }
}

pub fn gpu_encoder(codec: VCodec, e: Engine) -> Option<&'static str> {
    match (codec, e) {
        (VCodec::H264, Engine::Nvenc) => Some("h264_nvenc"),
        (VCodec::H265, Engine::Nvenc) => Some("hevc_nvenc"),
        (VCodec::Av1, Engine::Nvenc) => Some("av1_nvenc"),
        (VCodec::H264, Engine::Amf) => Some("h264_amf"),
        (VCodec::H265, Engine::Amf) => Some("hevc_amf"),
        (VCodec::Av1, Engine::Amf) => Some("av1_amf"),
        (VCodec::H264, Engine::Qsv) => Some("h264_qsv"),
        (VCodec::H265, Engine::Qsv) => Some("hevc_qsv"),
        (VCodec::Av1, Engine::Qsv) => Some("av1_qsv"),
        _ => None,
    }
}

/// Convierte "Automático" en un motor concreto según lo que soporte el equipo.
pub fn resolve_engine(codec: VCodec, engine: Engine, caps: &Caps) -> Engine {
    match engine {
        Engine::Auto => {
            for e in [Engine::Nvenc, Engine::Amf, Engine::Qsv] {
                if let Some(n) = gpu_encoder(codec, e) {
                    if caps.has(n) {
                        return e;
                    }
                }
            }
            Engine::Cpu
        }
        Engine::Cpu => Engine::Cpu,
        e => {
            if gpu_encoder(codec, e).is_some() {
                e
            } else {
                Engine::Cpu
            }
        }
    }
}

pub fn uses_video_encoder(s: &Settings) -> bool {
    !s.container.audio_only()
        && !matches!(s.container, Container::Gif | Container::Dvd)
        && s.vcodec != VCodec::Copy
}

// ───────────────────────── plan de FFmpeg ─────────────────────────

pub struct Plan {
    pub pre: Vec<String>,
    pub post: Vec<String>,
    pub dur_out: Option<f64>,
    pub gpu: bool,
}

fn add(v: &mut Vec<String>, items: &[&str]) {
    v.extend(items.iter().map(|x| x.to_string()));
}

fn fmt_secs(x: f64) -> String {
    format!("{:.3}", x)
}

fn target_vb(s: &Settings, dur: Option<f64>, audio_kbps: u32) -> Result<u32, String> {
    let d = dur
        .filter(|d| *d > 0.0)
        .ok_or("Tamaño objetivo: no se pudo leer la duración del archivo")?;
    let total = s.target_mb as f64 * 8000.0 * 0.96 / d;
    Ok((total - audio_kbps as f64).max(80.0) as u32)
}

/// mode: 0 normal, 1 GIF, 2 DVD (la escala la gestiona el modo DVD)
fn video_filters(s: &Settings, mode: u8) -> Vec<String> {
    let mut f: Vec<String> = vec![];
    let [cl, ct, cr, cb] = s.crop;
    if cl + ct + cr + cb > 0 {
        f.push(format!("crop=iw-{}:ih-{}:{}:{}", cl + cr, ct + cb, cl, ct));
    }
    if s.deinterlace {
        f.push("yadif".into());
    }
    match s.denoise {
        1 => f.push("hqdn3d=2:1.5:3:2.25".into()),
        2 => f.push("hqdn3d=4:3:6:4.5".into()),
        3 => f.push("hqdn3d=8:6:9:6.75".into()),
        _ => {}
    }
    if mode == 0 {
        let flags = s.algo.flag();
        match s.scale {
            ScaleMode::Original => {}
            ScaleMode::Height => {
                let h = s.scale_h.max(16);
                if s.no_upscale {
                    f.push(format!("scale=-2:'min(ih,{h})':flags={flags}"));
                } else {
                    f.push(format!("scale=-2:{h}:flags={flags}"));
                }
            }
            ScaleMode::Custom => {
                let w = if s.scale_w == 0 { -2 } else { s.scale_w as i64 };
                let h = if s.scale_h == 0 { -2 } else { s.scale_h as i64 };
                f.push(format!("scale={w}:{h}:flags={flags}"));
            }
        }
    }
    match s.rotate {
        Rotate::Cw90 => f.push("transpose=1".into()),
        Rotate::Ccw90 => f.push("transpose=2".into()),
        Rotate::R180 => f.push("hflip,vflip".into()),
        Rotate::None => {}
    }
    if s.flip_h {
        f.push("hflip".into());
    }
    if s.flip_v {
        f.push("vflip".into());
    }
    if s.brightness.abs() > 0.005 || (s.contrast - 1.0).abs() > 0.005 || (s.saturation - 1.0).abs() > 0.005 {
        f.push(format!(
            "eq=brightness={:.3}:contrast={:.3}:saturation={:.3}",
            s.brightness, s.contrast, s.saturation
        ));
    }
    match s.sharpen {
        1 => f.push("unsharp=5:5:0.5:5:5:0.0".into()),
        2 => f.push("unsharp=5:5:1.0:5:5:0.0".into()),
        3 => f.push("unsharp=5:5:1.5:5:5:0.0".into()),
        _ => {}
    }
    if mode == 1 {
        let fps = if s.fps_mode == FpsMode::Fixed { s.fps } else { 12.0 };
        f.push(format!("fps={fps}"));
        f.push(match s.scale {
            ScaleMode::Height => format!("scale=-2:{}:flags=lanczos", s.scale_h.max(16)),
            ScaleMode::Custom => format!(
                "scale={}:{}:flags=lanczos",
                if s.scale_w == 0 { -2 } else { s.scale_w as i64 },
                if s.scale_h == 0 { -2 } else { s.scale_h as i64 }
            ),
            ScaleMode::Original => "scale=480:-1:flags=lanczos".into(),
        });
    } else if s.fps_mode == FpsMode::Fixed && mode == 0 {
        f.push(format!("fps={}", s.fps));
    }
    if (s.speed_factor - 1.0).abs() > 0.01 {
        f.push(format!("setpts=PTS/{:.3}", s.speed_factor));
    }
    if s.sub_mode == SubMode::Burn && !s.sub_file.trim().is_empty() {
        let p = s.sub_file.trim().replace('\\', "/").replace(':', "\\:").replace('\'', "");
        f.push(format!("subtitles='{p}'"));
    }
    f
}

fn audio_filters(s: &Settings) -> Vec<String> {
    let mut f = vec![];
    if s.volume_db.abs() > 0.05 {
        f.push(format!("volume={:.1}dB", s.volume_db));
    }
    if s.normalize {
        f.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
    }
    if (s.speed_factor - 1.0).abs() > 0.01 {
        f.push(format!("atempo={:.3}", s.speed_factor.clamp(0.5, 2.0)));
    }
    f
}

fn audio_args(p: &mut Vec<String>, s: &Settings, ac: ACodec) {
    let br = format!("{}k", s.abitrate.max(16));
    match ac {
        ACodec::None => {
            add(p, &["-an"]);
            return;
        }
        ACodec::Copy => {
            add(p, &["-c:a", "copy"]);
            return;
        }
        ACodec::Aac => add(p, &["-c:a", "aac", "-b:a", &br]),
        ACodec::Ac3 => add(p, &["-c:a", "ac3", "-b:a", &br]),
        ACodec::Mp3 => add(p, &["-c:a", "libmp3lame", "-b:a", &br]),
        ACodec::Opus => add(p, &["-c:a", "libopus", "-b:a", &br]),
        ACodec::Vorbis => add(p, &["-c:a", "libvorbis", "-b:a", &br]),
        ACodec::Flac => add(p, &["-c:a", "flac"]),
        ACodec::Pcm => add(p, &["-c:a", "pcm_s16le"]),
    }
    match s.channels {
        Channels::Mono => add(p, &["-ac", "1"]),
        Channels::Stereo => add(p, &["-ac", "2"]),
        Channels::Surround51 => add(p, &["-ac", "6"]),
        Channels::Original => {}
    }
    match s.sample {
        SampleRate::S44 => add(p, &["-ar", "44100"]),
        SampleRate::S48 => add(p, &["-ar", "48000"]),
        SampleRate::Original => {}
    }
    let af = audio_filters(s);
    if !af.is_empty() {
        add(p, &["-af", &af.join(",")]);
    }
}

fn threads() -> String {
    thread::available_parallelism().map(|n| n.get()).unwrap_or(8).to_string()
}

/// Devuelve true si se usa codificación por GPU.
fn video_args(
    p: &mut Vec<String>,
    s: &Settings,
    eng: Engine,
    caps: &Caps,
    vb: u32,
) -> Result<bool, String> {
    let codec = s.vcodec;
    let q = s.quality.to_string();
    let sp = (s.speed as usize).min(8);
    let x264 = X264_PRESETS[sp];
    let bitrate_mode = s.rate != RateMode::Quality;
    let vbk = format!("{vb}k");
    let maxk = format!("{}k", vb * 3 / 2);
    let bufk = format!("{}k", vb * 2);
    let gpu_name = gpu_encoder(codec, eng);
    let use_gpu = gpu_name.is_some() && eng != Engine::Cpu;
    let ten = s.ten_bit && !matches!(codec, VCodec::Mpeg4 | VCodec::Mpeg2 | VCodec::ProRes);

    if use_gpu {
        let enc = gpu_name.unwrap();
        let pix = if ten && codec != VCodec::H264 { "p010le" } else { "yuv420p" };
        match eng {
            Engine::Nvenc => {
                let preset = format!("p{}", (1 + sp * 6 / 8).clamp(1, 7));
                add(p, &["-c:v", enc, "-preset", &preset, "-tune", "hq", "-rc", "vbr"]);
                if bitrate_mode {
                    add(p, &["-b:v", &vbk, "-maxrate", &maxk, "-bufsize", &bufk]);
                } else {
                    add(p, &["-cq", &q, "-b:v", "0"]);
                }
                add(p, &["-spatial-aq", "1", "-temporal-aq", "1", "-rc-lookahead", "20"]);
                if codec != VCodec::Av1 {
                    add(p, &["-bf", "3"]);
                }
                match codec {
                    VCodec::H264 => add(p, &["-profile:v", "high"]),
                    VCodec::H265 => add(
                        p,
                        &["-profile:v", if pix == "p010le" { "main10" } else { "main" }],
                    ),
                    _ => {}
                }
            }
            Engine::Amf => {
                let quality = if sp < 3 { "speed" } else if sp < 6 { "balanced" } else { "quality" };
                add(p, &["-c:v", enc, "-quality", quality]);
                if bitrate_mode {
                    add(p, &["-rc", "vbr_peak", "-b:v", &vbk]);
                } else {
                    add(p, &["-rc", "cqp", "-qp_i", &q, "-qp_p", &q]);
                }
            }
            _ => {
                // Intel QuickSync
                let preset = X264_PRESETS[sp.clamp(2, 8)];
                add(p, &["-c:v", enc, "-preset", preset]);
                if bitrate_mode {
                    add(p, &["-b:v", &vbk]);
                } else {
                    add(p, &["-global_quality", &q]);
                }
            }
        }
        add(p, &["-pix_fmt", pix]);
        return Ok(true);
    }

    let pix = if ten { "yuv420p10le" } else { "yuv420p" };
    match codec {
        VCodec::H264 | VCodec::H265 => {
            let enc = if codec == VCodec::H264 { "libx264" } else { "libx265" };
            add(p, &["-c:v", enc, "-preset", x264]);
            if bitrate_mode {
                add(p, &["-b:v", &vbk]);
            } else {
                add(p, &["-crf", &q]);
            }
            if codec == VCodec::H265 {
                add(p, &["-x265-params", "log-level=error"]);
            }
            add(p, &["-pix_fmt", pix]);
        }
        VCodec::Av1 => {
            let preset = (12 - sp as i32).clamp(0, 13).to_string();
            add(p, &["-c:v", "libsvtav1", "-preset", &preset]);
            if bitrate_mode {
                add(p, &["-b:v", &vbk]);
            } else {
                add(p, &["-crf", &q]);
            }
            add(p, &["-pix_fmt", pix]);
        }
        VCodec::Vp9 => {
            let cpu_used = (5 - sp * 5 / 8).to_string();
            add(
                p,
                &[
                    "-c:v", "libvpx-vp9", "-deadline", "good", "-cpu-used", &cpu_used, "-row-mt",
                    "1", "-tile-columns", "2", "-threads", &threads(),
                ],
            );
            if bitrate_mode {
                add(p, &["-b:v", &vbk]);
            } else {
                add(p, &["-crf", &q, "-b:v", "0"]);
            }
            add(p, &["-pix_fmt", pix]);
        }
        VCodec::Mpeg4 | VCodec::Mpeg2 => {
            let enc = if codec == VCodec::Mpeg4 { "mpeg4" } else { "mpeg2video" };
            add(p, &["-c:v", enc]);
            if bitrate_mode {
                add(p, &["-b:v", &vbk]);
            } else {
                let qv = (s.quality / 4).clamp(1, 31).to_string();
                add(p, &["-q:v", &qv]);
            }
            add(p, &["-pix_fmt", "yuv420p"]);
        }
        VCodec::ProRes => {
            add(p, &["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"]);
        }
        VCodec::Copy => add(p, &["-c:v", "copy"]),
    }
    let _ = caps;
    Ok(false)
}

fn dvd_args(
    post: &mut Vec<String>,
    s: &Settings,
    info: Option<&MediaInfo>,
    dur_out: Option<f64>,
) -> Result<(), String> {
    let alto: u32 = if s.dvd_pal { 576 } else { 480 };
    let es43 = match s.dvd_aspect {
        Aspect::A43 => true,
        Aspect::A169 => false,
        Aspect::Auto => info
            .and_then(|i| i.dims)
            .map(|(w, h)| (w as f64 / h as f64) < 1.5)
            .unwrap_or(false),
    };
    let (dar, razon, sar) = match (es43, s.dvd_pal) {
        (false, false) => ("16:9", 16.0 / 9.0, "32/27"),
        (false, true) => ("16:9", 16.0 / 9.0, "64/45"),
        (true, false) => ("4:3", 4.0 / 3.0, "8/9"),
        (true, true) => ("4:3", 4.0 / 3.0, "16/15"),
    };
    let mut aw = (alto as f64 * razon).round() as u32;
    if aw % 2 == 1 {
        aw += 1;
    }
    let mut f = video_filters(s, 2);
    f.push(format!(
        "scale={aw}:{alto}:force_original_aspect_ratio=decrease:force_divisible_by=2"
    ));
    f.push(format!("pad={aw}:{alto}:(ow-iw)/2:(oh-ih)/2:black"));
    f.push(format!("scale=720:{alto}:flags=lanczos"));
    f.push(format!("setsar={sar}"));

    let ab = s.abitrate.clamp(128, 448);
    let vb = match s.rate {
        RateMode::TargetSize => target_vb(s, dur_out, ab)?.clamp(1500, 8000),
        RateMode::Bitrate => s.bitrate.clamp(1000, 9000),
        RateMode::Quality => {
            if s.quality <= 18 {
                7000
            } else if s.quality <= 24 {
                5000
            } else {
                3500
            }
        }
    };
    add(
        post,
        &[
            "-target", if s.dvd_pal { "pal-dvd" } else { "ntsc-dvd" },
            "-vf", &f.join(","), "-aspect", dar,
            "-b:v", &format!("{vb}k"), "-maxrate", "9000k", "-bf", "2",
            "-c:a", "ac3", "-b:a", &format!("{ab}k"), "-ac", "2", "-ar", "48000",
        ],
    );
    if s.speed >= 4 {
        add(post, &["-mbd", "rd", "-trellis", "2", "-cmp", "2", "-subcmp", "2"]);
    }
    Ok(())
}

pub fn build_plan(
    s: &Settings,
    info: Option<&MediaInfo>,
    eng: Engine,
    caps: &Caps,
) -> Result<Plan, String> {
    let mut pre: Vec<String> = vec![];
    let mut post: Vec<String> = vec![];

    let t0 = parse_time(&s.trim_start).unwrap_or(0.0).max(0.0);
    let t1 = parse_time(&s.trim_end).filter(|e| *e > t0);
    let total = info.and_then(|i| i.duration);
    let seg = match (t1, total) {
        (Some(e), _) => Some(e - t0),
        (None, Some(t)) => Some((t - t0).max(0.0)),
        _ => None,
    };
    let reencoding_video = uses_video_encoder(s) || matches!(s.container, Container::Dvd | Container::Gif);
    let spd = if reencoding_video { s.speed_factor.clamp(0.25, 4.0) as f64 } else { 1.0 };
    let dur_out = seg.map(|d| d / spd);

    if t0 > 0.0 {
        add(&mut pre, &["-ss", &fmt_secs(t0)]);
    }
    pre.extend(split_args(&s.extra_in));
    if let Some(e) = t1 {
        add(&mut post, &["-t", &fmt_secs(e - t0)]);
    }

    let audio_only = s.container.audio_only();
    let dvd = s.container == Container::Dvd;
    let gif = s.container == Container::Gif;
    let acodec = s.container.forced_audio().unwrap_or(s.acodec);
    let mut gpu = false;

    // selección de pistas
    if audio_only {
        add(&mut post, &["-vn", "-map", "0:a:0?"]);
    } else if gif {
        add(&mut post, &["-map", "0:v:0?", "-an", "-sn"]);
    } else {
        add(&mut post, &["-map", "0:v:0?"]);
        if acodec != ACodec::None {
            if s.all_audio && !dvd {
                add(&mut post, &["-map", "0:a?"]);
            } else {
                add(&mut post, &["-map", "0:a:0?"]);
            }
        }
        let sub_codec = match s.container {
            Container::Mp4 | Container::Mov => Some("mov_text"),
            Container::Mkv => Some("copy"),
            Container::Webm => Some("webvtt"),
            _ => None,
        };
        match (s.sub_mode, sub_codec) {
            (SubMode::Copy, Some(c)) => add(&mut post, &["-map", "0:s?", "-c:s", c]),
            _ => add(&mut post, &["-sn"]),
        }
        add(&mut post, &["-dn"]);
    }

    // vídeo
    if dvd {
        dvd_args(&mut post, s, info, dur_out)?;
    } else if gif {
        let mut f = video_filters(s, 1);
        f.push("split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5".into());
        // el último elemento sigue a un "," así que se une con coma
        add(&mut post, &["-vf", &f.join(","), "-loop", "0"]);
    } else if !audio_only {
        if s.vcodec == VCodec::Copy {
            add(&mut post, &["-c:v", "copy"]);
        } else {
            let f = video_filters(s, 0);
            if !f.is_empty() {
                add(&mut post, &["-vf", &f.join(",")]);
            }
            let ab = match acodec {
                ACodec::None => 0,
                ACodec::Copy => 160,
                _ => s.abitrate,
            };
            let vb = match s.rate {
                RateMode::Bitrate => s.bitrate,
                RateMode::TargetSize => target_vb(s, dur_out, ab)?,
                RateMode::Quality => 0,
            };
            gpu = video_args(&mut post, s, eng, caps, vb)?;
            if s.vcodec == VCodec::H265 && matches!(s.container, Container::Mp4 | Container::Mov) {
                add(&mut post, &["-tag:v", "hvc1"]);
            }
        }
        if matches!(s.container, Container::Mp4 | Container::Mov) {
            add(&mut post, &["-movflags", "+faststart"]);
        }
    }

    // audio (en DVD ya está incluido)
    if !dvd && !gif {
        audio_args(&mut post, s, acodec);
    }

    if s.strip_meta {
        add(&mut post, &["-map_metadata", "-1"]);
    }
    post.extend(split_args(&s.extra_out));

    if gpu && eng == Engine::Nvenc && s.hwdec {
        pre.splice(0..0, ["-hwaccel".to_string(), "cuda".to_string()]);
    }
    Ok(Plan { pre, post, dur_out, gpu })
}

pub fn full_args(plan: &Plan, input: &Path, output: &Path, overwrite: bool, for_run: bool) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    if for_run {
        add(&mut a, &["-hide_banner", "-loglevel", "error", "-nostdin"]);
    }
    if overwrite {
        add(&mut a, &["-y"]);
    }
    a.extend(plan.pre.iter().cloned());
    a.push("-i".into());
    a.push(input.to_string_lossy().to_string());
    a.extend(plan.post.iter().cloned());
    if for_run {
        add(&mut a, &["-progress", "pipe:1", "-nostats"]);
    }
    a.push(output.to_string_lossy().to_string());
    a
}

pub fn preview_cmd(plan: &Plan, input: &Path, output: &Path) -> String {
    let q = |s: &String| -> String {
        if s.is_empty() || s.chars().any(|c| " \"'[]();&|<>$,".contains(c)) {
            format!("\"{}\"", s.replace('"', "\\\""))
        } else {
            s.clone()
        }
    };
    let args = full_args(plan, input, output, false, false);
    format!("ffmpeg {}", args.iter().map(q).collect::<Vec<_>>().join(" "))
}

pub fn output_path(
    input: &Path,
    out_dir: Option<&str>,
    template: &str,
    s: &Settings,
    ow: Overwrite,
) -> Option<PathBuf> {
    let stem = input
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|| "salida".into());
    let dir: PathBuf = match out_dir {
        Some(d) if !d.trim().is_empty() => PathBuf::from(d.trim()),
        _ => input.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let res = if s.scale == ScaleMode::Height { format!("{}p", s.scale_h) } else { "orig".into() };
    let mut base = template
        .replace("{name}", &stem)
        .replace("{codec}", s.vcodec.tag())
        .replace("{res}", &res);
    base = base
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect::<String>()
        .trim()
        .to_string();
    if base.is_empty() {
        base = stem;
    }
    let ext = s.container.ext();
    let mut n = 0u32;
    loop {
        let name = match n {
            0 => format!("{base}.{ext}"),
            1 => format!("{base}_convertido.{ext}"),
            _ => format!("{base}_convertido_{n}.{ext}"),
        };
        let p = dir.join(name);
        if p == input {
            n += 1;
            continue;
        }
        if !p.exists() {
            return Some(p);
        }
        match ow {
            Overwrite::Replace => return Some(p),
            Overwrite::Skip => return None,
            Overwrite::Rename => n += 1,
        }
    }
}

// ───────────────────────── ejecución ─────────────────────────

#[allow(dead_code)]
pub enum Msg {
    Progress { pct: f32, speed: String, out_secs: f64 },
    Note(String),
    Done(Result<u64, String>),
}

pub type Repaint = Arc<dyn Fn() + Send + Sync>;

fn run_once(
    ffmpeg: &Path,
    args: &[String],
    output: &Path,
    dur_out: Option<f64>,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    repaint: &Repaint,
) -> Result<u64, String> {
    let mut child = command(ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar FFmpeg: {e}"))?;
    let stdout = child.stdout.take().ok_or("sin stdout")?;
    let mut stderr = child.stderr.take().ok_or("sin stderr")?;
    let (ltx, lrx) = mpsc::channel::<String>();
    thread::spawn(move || {
        for l in BufReader::new(stdout).lines().map_while(Result::ok) {
            if ltx.send(l).is_err() {
                break;
            }
        }
    });
    let err_h = thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let mut last = Instant::now() - Duration::from_secs(1);
    let (mut out_secs, mut speed) = (0.0f64, String::new());
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(output);
            return Err(CANCELLED.into());
        }
        match lrx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if let Some(v) = line.strip_prefix("out_time_us=") {
                    if let Ok(us) = v.trim().parse::<f64>() {
                        out_secs = us / 1e6;
                    }
                } else if let Some(v) = line.strip_prefix("speed=") {
                    speed = v.trim().to_string();
                }
                if line.starts_with("progress=") && last.elapsed() > Duration::from_millis(120) {
                    last = Instant::now();
                    let pct = match dur_out {
                        Some(d) if d > 0.0 => (out_secs / d).clamp(0.0, 1.0) as f32,
                        _ => 0.0,
                    };
                    let _ = tx.send(Msg::Progress { pct, speed: speed.clone(), out_secs });
                    repaint();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errs = err_h.join().unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(output);
        let e = errs.trim();
        return Err(if e.is_empty() { "FFmpeg terminó con error".into() } else { e.to_string() });
    }
    Ok(std::fs::metadata(output).map(|m| m.len()).unwrap_or(0))
}

/// Ejecuta un trabajo probando cada plan en orden (p. ej. GPU y luego CPU).
pub fn run_job(
    ffmpeg: PathBuf,
    input: PathBuf,
    output: PathBuf,
    plans: Vec<(String, Plan)>,
    overwrite: bool,
    tx: Sender<Msg>,
    cancel: Arc<AtomicBool>,
    repaint: Repaint,
) {
    let mut last_err = String::new();
    for (i, (label, plan)) in plans.iter().enumerate() {
        if i > 0 {
            let _ = tx.send(Msg::Note(format!("La GPU falló; reintentando con {label}…")));
            repaint();
        }
        let args = full_args(plan, &input, &output, overwrite, true);
        match run_once(&ffmpeg, &args, &output, plan.dur_out, &tx, &cancel, &repaint) {
            Ok(size) => {
                let _ = tx.send(Msg::Done(Ok(size)));
                repaint();
                return;
            }
            Err(e) if e == CANCELLED => {
                let _ = tx.send(Msg::Done(Err(e)));
                repaint();
                return;
            }
            Err(e) => last_err = e,
        }
    }
    let _ = tx.send(Msg::Done(Err(last_err)));
    repaint();
}
