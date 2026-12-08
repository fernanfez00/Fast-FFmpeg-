//! Modelo de datos: ajustes de conversión, presets y configuración de la app.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub trait Opt: Sized + Copy + PartialEq + 'static {
    fn all() -> &'static [Self];
    fn label(&self) -> &'static str;
}

macro_rules! opt_enum {
    ($name:ident { $($var:ident => $label:expr),+ $(,)? }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
        pub enum $name { $($var),+ }
        impl Opt for $name {
            fn all() -> &'static [Self] { &[$($name::$var),+] }
            fn label(&self) -> &'static str { match self { $($name::$var => $label),+ } }
        }
    };
}

opt_enum!(Container {
    Mp4 => "MP4 (.mp4)",
    Mkv => "MKV (.mkv)",
    Webm => "WebM (.webm)",
    Mov => "MOV (.mov)",
    Avi => "AVI (.avi)",
    Ts => "MPEG-TS (.ts)",
    Dvd => "DVD-Video (.mpg)",
    Gif => "GIF animado (.gif)",
    Mp3 => "Solo audio · MP3",
    M4a => "Solo audio · M4A (AAC)",
    Flac => "Solo audio · FLAC",
    Wav => "Solo audio · WAV",
    Ogg => "Solo audio · OGG Vorbis",
    Opus => "Solo audio · Opus",
});

opt_enum!(VCodec {
    Copy => "Copiar (sin recodificar)",
    H264 => "H.264 / AVC",
    H265 => "H.265 / HEVC",
    Av1 => "AV1",
    Vp9 => "VP9",
    Mpeg4 => "MPEG-4 (DivX/Xvid)",
    Mpeg2 => "MPEG-2",
    ProRes => "Apple ProRes",
});

opt_enum!(Engine {
    Auto => "Automático (GPU si es posible)",
    Cpu => "CPU (software)",
    Nvenc => "NVIDIA NVENC",
    Amf => "AMD AMF",
    Qsv => "Intel QuickSync",
});

opt_enum!(RateMode {
    Quality => "Calidad constante",
    Bitrate => "Bitrate medio",
    TargetSize => "Tamaño objetivo",
});

opt_enum!(ScaleMode {
    Original => "Original",
    Height => "Alto fijo (mantiene proporción)",
    Custom => "Personalizado (ancho × alto)",
});

opt_enum!(Algo {
    Lanczos => "Lanczos (nítido)",
    Bicubic => "Bicúbico",
    Bilinear => "Bilineal",
    Neighbor => "Vecino más cercano",
});

opt_enum!(FpsMode {
    Original => "Original",
    Fixed => "Fijo",
});

opt_enum!(Rotate {
    None => "Sin rotar",
    Cw90 => "90° horario",
    Ccw90 => "90° antihorario",
    R180 => "180°",
});

opt_enum!(ACodec {
    Copy => "Copiar (sin recodificar)",
    Aac => "AAC",
    Ac3 => "AC-3 (Dolby Digital)",
    Mp3 => "MP3",
    Opus => "Opus",
    Vorbis => "Vorbis",
    Flac => "FLAC (sin pérdida)",
    Pcm => "PCM (sin comprimir)",
    None => "Sin audio",
});

opt_enum!(Channels {
    Original => "Original",
    Mono => "Mono",
    Stereo => "Estéreo",
    Surround51 => "5.1",
});

opt_enum!(SampleRate {
    Original => "Original",
    S44 => "44100 Hz",
    S48 => "48000 Hz",
});

opt_enum!(SubMode {
    Drop => "No incluir subtítulos",
    Copy => "Copiar pistas existentes",
    Burn => "Incrustar desde archivo (.srt / .ass)",
});

opt_enum!(Aspect {
    Auto => "Automático",
    A169 => "16:9",
    A43 => "4:3",
});

opt_enum!(Overwrite {
    Rename => "Renombrar si ya existe",
    Replace => "Sobrescribir",
    Skip => "Omitir el archivo",
});

opt_enum!(After {
    Nothing => "No hacer nada",
    OpenFolder => "Abrir la carpeta de salida",
    Shutdown => "Apagar el equipo (en 60 s)",
});

impl Container {
    pub fn ext(&self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Webm => "webm",
            Container::Mov => "mov",
            Container::Avi => "avi",
            Container::Ts => "ts",
            Container::Dvd => "mpg",
            Container::Gif => "gif",
            Container::Mp3 => "mp3",
            Container::M4a => "m4a",
            Container::Flac => "flac",
            Container::Wav => "wav",
            Container::Ogg => "ogg",
            Container::Opus => "opus",
        }
    }
    pub fn audio_only(&self) -> bool {
        matches!(
            self,
            Container::Mp3
                | Container::M4a
                | Container::Flac
                | Container::Wav
                | Container::Ogg
                | Container::Opus
        )
    }
    pub fn forced_audio(&self) -> Option<ACodec> {
        match self {
            Container::Mp3 => Some(ACodec::Mp3),
            Container::M4a => Some(ACodec::Aac),
            Container::Flac => Some(ACodec::Flac),
            Container::Wav => Some(ACodec::Pcm),
            Container::Ogg => Some(ACodec::Vorbis),
            Container::Opus => Some(ACodec::Opus),
            Container::Dvd => Some(ACodec::Ac3),
            _ => None,
        }
    }
}

impl Algo {
    pub fn flag(&self) -> &'static str {
        match self {
            Algo::Lanczos => "lanczos",
            Algo::Bicubic => "bicubic",
            Algo::Bilinear => "bilinear",
            Algo::Neighbor => "neighbor",
        }
    }
}

impl VCodec {
    pub fn tag(&self) -> &'static str {
        match self {
            VCodec::Copy => "copy",
            VCodec::H264 => "h264",
            VCodec::H265 => "h265",
            VCodec::Av1 => "av1",
            VCodec::Vp9 => "vp9",
            VCodec::Mpeg4 => "mpeg4",
            VCodec::Mpeg2 => "mpeg2",
            VCodec::ProRes => "prores",
        }
    }
}

/// Calidad (CRF/CQ) recomendada para cada códec
pub fn rec_quality(c: VCodec) -> u32 {
    match c {
        VCodec::H264 => 23,
        VCodec::H265 => 26,
        VCodec::Av1 => 32,
        VCodec::Vp9 => 32,
        VCodec::Mpeg4 | VCodec::Mpeg2 => 24,
        _ => 23,
    }
}

pub const X264_PRESETS: [&str; 9] = [
    "ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow",
];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // contenedor y vídeo
    pub container: Container,
    pub vcodec: VCodec,
    pub engine: Engine,
    pub hwdec: bool,
    pub rate: RateMode,
    pub quality: u32,
    pub bitrate: u32,
    pub target_mb: f32,
    pub speed: u8,
    pub ten_bit: bool,
    // imagen
    pub scale: ScaleMode,
    pub scale_h: u32,
    pub scale_w: u32,
    pub no_upscale: bool,
    pub algo: Algo,
    pub fps_mode: FpsMode,
    pub fps: f32,
    pub crop: [u32; 4],
    pub rotate: Rotate,
    pub flip_h: bool,
    pub flip_v: bool,
    pub deinterlace: bool,
    pub denoise: u8,
    pub sharpen: u8,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub speed_factor: f32,
    pub trim_start: String,
    pub trim_end: String,
    // audio
    pub acodec: ACodec,
    pub abitrate: u32,
    pub channels: Channels,
    pub sample: SampleRate,
    pub volume_db: f32,
    pub normalize: bool,
    pub all_audio: bool,
    // subtítulos y metadatos
    pub sub_mode: SubMode,
    pub sub_file: String,
    pub strip_meta: bool,
    // DVD
    pub dvd_pal: bool,
    pub dvd_aspect: Aspect,
    // avanzado
    pub extra_in: String,
    pub extra_out: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            container: Container::Mp4,
            vcodec: VCodec::H264,
            engine: Engine::Auto,
            hwdec: true,
            rate: RateMode::Quality,
            quality: 23,
            bitrate: 4000,
            target_mb: 100.0,
            speed: 5,
            ten_bit: false,
            scale: ScaleMode::Original,
            scale_h: 1080,
            scale_w: 0,
            no_upscale: true,
            algo: Algo::Lanczos,
            fps_mode: FpsMode::Original,
            fps: 30.0,
            crop: [0; 4],
            rotate: Rotate::None,
            flip_h: false,
            flip_v: false,
            deinterlace: false,
            denoise: 0,
            sharpen: 0,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            speed_factor: 1.0,
            trim_start: String::new(),
            trim_end: String::new(),
            acodec: ACodec::Aac,
            abitrate: 160,
            channels: Channels::Original,
            sample: SampleRate::Original,
            volume_db: 0.0,
            normalize: false,
            all_audio: true,
            sub_mode: SubMode::Drop,
            sub_file: String::new(),
            strip_meta: false,
            dvd_pal: false,
            dvd_aspect: Aspect::Auto,
            extra_in: String::new(),
            extra_out: String::new(),
        }
    }
}

impl Settings {
    /// Ajusta códecs incompatibles cuando se cambia de contenedor.
    pub fn fix_for_container(&mut self) {
        let c = self.container;
        if let Some(a) = c.forced_audio() {
            self.acodec = a;
            if c == Container::Mp3 {
                self.abitrate = self.abitrate.clamp(96, 320);
            }
        }
        match c {
            Container::Webm => {
                if !matches!(self.vcodec, VCodec::Vp9 | VCodec::Av1 | VCodec::Copy) {
                    self.vcodec = VCodec::Vp9;
                    self.quality = rec_quality(VCodec::Vp9);
                }
                if !matches!(
                    self.acodec,
                    ACodec::Opus | ACodec::Vorbis | ACodec::None | ACodec::Copy
                ) {
                    self.acodec = ACodec::Opus;
                }
            }
            Container::Avi => {
                if !matches!(self.vcodec, VCodec::Mpeg4 | VCodec::H264 | VCodec::Copy) {
                    self.vcodec = VCodec::Mpeg4;
                    self.quality = rec_quality(VCodec::Mpeg4);
                }
                if !matches!(self.acodec, ACodec::Mp3 | ACodec::Ac3 | ACodec::Copy | ACodec::None) {
                    self.acodec = ACodec::Mp3;
                }
            }
            Container::Dvd => {
                self.vcodec = VCodec::Mpeg2;
                self.abitrate = 192;
                if self.rate == RateMode::Quality {
                    self.rate = RateMode::TargetSize;
                    self.target_mb = 4400.0;
                }
            }
            Container::Mp4 | Container::Mov | Container::Mkv | Container::Ts => {
                if matches!(self.vcodec, VCodec::Mpeg2) && !matches!(c, Container::Mkv | Container::Ts) {
                    self.vcodec = VCodec::H264;
                    self.quality = rec_quality(VCodec::H264);
                }
                if matches!(self.vcodec, VCodec::Vp9) && matches!(c, Container::Mp4 | Container::Mov) {
                    self.vcodec = VCodec::H264;
                    self.quality = rec_quality(VCodec::H264);
                }
                if matches!(self.acodec, ACodec::Vorbis | ACodec::Flac)
                    && matches!(c, Container::Mp4 | Container::Mov)
                {
                    self.acodec = ACodec::Aac;
                }
                if matches!(self.acodec, ACodec::Mp3 | ACodec::Pcm) && matches!(c, Container::Ts) {
                    self.acodec = ACodec::Aac;
                }
            }
            _ => {}
        }
    }

    pub fn summary(&self) -> String {
        if self.container.audio_only() {
            return format!("{} · {} kbps", self.container.label().replace("Solo audio · ", ""), self.abitrate);
        }
        let mut parts = vec![self.container.ext().to_uppercase()];
        if self.container != Container::Dvd && self.container != Container::Gif {
            parts.push(self.vcodec.label().split(' ').next().unwrap_or("").to_string());
        }
        match self.rate {
            RateMode::Quality if self.vcodec != VCodec::Copy && !matches!(self.container, Container::Dvd | Container::Gif) => {
                parts.push(format!("Q{}", self.quality))
            }
            RateMode::Bitrate if self.vcodec != VCodec::Copy => parts.push(format!("{} kbps", self.bitrate)),
            RateMode::TargetSize if self.vcodec != VCodec::Copy => parts.push(format!("{:.0} MB", self.target_mb)),
            _ => {}
        }
        if self.scale == ScaleMode::Height {
            parts.push(format!("{}p", self.scale_h));
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub settings: Settings,
}

fn p(name: &str, f: impl FnOnce(&mut Settings)) -> Preset {
    let mut s = Settings::default();
    f(&mut s);
    Preset { name: name.to_string(), settings: s }
}

pub fn builtin_presets() -> Vec<Preset> {
    vec![
        p("Universal 1080p · H.264", |s| {
            s.scale = ScaleMode::Height;
            s.scale_h = 1080;
        }),
        p("Archivo compacto · H.265", |s| {
            s.vcodec = VCodec::H265;
            s.quality = 26;
            s.scale = ScaleMode::Height;
            s.scale_h = 1080;
            s.speed = 6;
        }),
        p("Máxima calidad · H.264", |s| {
            s.quality = 17;
            s.speed = 6;
            s.abitrate = 256;
        }),
        p("Rápido 720p · móviles", |s| {
            s.quality = 26;
            s.scale = ScaleMode::Height;
            s.scale_h = 720;
            s.abitrate = 128;
            s.speed = 3;
        }),
        p("WhatsApp / Telegram (ligero)", |s| {
            s.quality = 30;
            s.scale = ScaleMode::Height;
            s.scale_h = 480;
            s.abitrate = 96;
            s.channels = Channels::Stereo;
        }),
        p("Tamaño objetivo · 10 MB", |s| {
            s.rate = RateMode::TargetSize;
            s.target_mb = 9.5;
            s.scale = ScaleMode::Height;
            s.scale_h = 720;
            s.abitrate = 96;
        }),
        p("WebM VP9 (web)", |s| {
            s.container = Container::Webm;
            s.vcodec = VCodec::Vp9;
            s.quality = 32;
            s.acodec = ACodec::Opus;
            s.abitrate = 128;
        }),
        p("MKV H.265 10 bits (archivo)", |s| {
            s.container = Container::Mkv;
            s.vcodec = VCodec::H265;
            s.ten_bit = true;
            s.quality = 20;
            s.speed = 6;
            s.acodec = ACodec::Copy;
            s.sub_mode = SubMode::Copy;
        }),
        p("AV1 (CPU, muy eficiente)", |s| {
            s.container = Container::Mkv;
            s.vcodec = VCodec::Av1;
            s.quality = 32;
            s.engine = Engine::Cpu;
            s.speed = 4;
            s.acodec = ACodec::Opus;
            s.abitrate = 128;
        }),
        p("Remux rápido a MP4 (sin recodificar)", |s| {
            s.vcodec = VCodec::Copy;
            s.acodec = ACodec::Copy;
        }),
        p("Solo audio · MP3 320 kbps", |s| {
            s.container = Container::Mp3;
            s.acodec = ACodec::Mp3;
            s.abitrate = 320;
        }),
        p("Solo audio · FLAC sin pérdida", |s| {
            s.container = Container::Flac;
            s.acodec = ACodec::Flac;
        }),
        p("DVD NTSC (cabe en DVD-5)", |s| {
            s.container = Container::Dvd;
            s.fix_for_container();
            s.dvd_pal = false;
        }),
        p("DVD PAL (cabe en DVD-5)", |s| {
            s.container = Container::Dvd;
            s.fix_for_container();
            s.dvd_pal = true;
        }),
        p("GIF animado 480 px", |s| {
            s.container = Container::Gif;
            s.acodec = ACodec::None;
        }),
    ]
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub defaults: Settings,
    pub presets: Vec<Preset>,
    pub out_dir: String,
    pub same_dir: bool,
    pub template: String,
    pub overwrite: Overwrite,
    pub parallel: u32,
    pub after: After,
    pub ffmpeg_path: String,
    pub zoom: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            defaults: Settings::default(),
            presets: vec![],
            out_dir: String::new(),
            same_dir: true,
            template: "{name}".into(),
            overwrite: Overwrite::Rename,
            parallel: 1,
            after: After::Nothing,
            ffmpeg_path: String::new(),
            zoom: 1.0,
        }
    }
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("ConvertidorStudio")
}

impl AppConfig {
    pub fn load() -> Self {
        std::fs::read_to_string(config_dir().join("config.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let dir = config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("config.json"), t);
        }
    }
}
