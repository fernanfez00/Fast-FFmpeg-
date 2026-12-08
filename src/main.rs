#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod engine;
mod model;
mod settings_ui;
mod theme;

use eframe::egui;
use std::path::PathBuf;

/// Diagnóstico oculto: `convertidor-studio --selftest <archivo>` prueba todos los presets y varias combinaciones.
fn selftest(input: &std::path::Path) {
    use model::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::{mpsc, Arc};
    let Some(ff) = engine::find_ffmpeg("") else {
        println!("FFmpeg no encontrado");
        return;
    };
    let caps = engine::detect_caps(&ff);
    let info = engine::probe(&ff, input);
    let dir = std::env::temp_dir().join("convertidor_selftest");
    let _ = std::fs::create_dir_all(&dir);
    let mut cases: Vec<(String, Settings)> = builtin_presets().into_iter().map(|p| (p.name, p.settings)).collect();
    let mut add = |name: &str, f: &dyn Fn(&mut Settings)| {
        let mut s = Settings::default();
        f(&mut s);
        cases.push((name.to_string(), s));
    };
    add("filtros+recorte+rotar", &|s| {
        s.trim_start = "2".into();
        s.trim_end = "00:00:08".into();
        s.crop = [10, 10, 10, 10];
        s.rotate = Rotate::Cw90;
        s.flip_h = true;
        s.deinterlace = true;
        s.denoise = 2;
        s.sharpen = 1;
        s.brightness = 0.1;
        s.contrast = 1.1;
        s.speed_factor = 1.5;
        s.fps_mode = FpsMode::Fixed;
        s.fps = 24.0;
        s.scale = ScaleMode::Height;
        s.scale_h = 360;
        s.volume_db = 3.0;
        s.normalize = true;
    });
    add("tamaño objetivo 1.5 MB", &|s| {
        s.rate = RateMode::TargetSize;
        s.target_mb = 1.5;
    });
    add("bitrate 800k", &|s| {
        s.rate = RateMode::Bitrate;
        s.bitrate = 800;
    });
    add("escala personalizada 640x0", &|s| {
        s.scale = ScaleMode::Custom;
        s.scale_w = 640;
        s.scale_h = 0;
    });
    add("H.265 10 bit CPU", &|s| {
        s.vcodec = VCodec::H265;
        s.ten_bit = true;
        s.speed = 1;
    });
    add("AV1 bitrate", &|s| {
        s.vcodec = VCodec::Av1;
        s.rate = RateMode::Bitrate;
        s.engine = Engine::Cpu;
        s.speed = 0;
    });
    add("ProRes", &|s| {
        s.container = Container::Mov;
        s.vcodec = VCodec::ProRes;
        s.acodec = ACodec::Pcm;
    });
    add("AVI mpeg4+mp3", &|s| {
        s.container = Container::Avi;
        s.fix_for_container();
    });
    add("TS h264", &|s| s.container = Container::Ts);
    add("Opus", &|s| {
        s.container = Container::Opus;
        s.fix_for_container();
    });
    add("OGG", &|s| {
        s.container = Container::Ogg;
        s.fix_for_container();
    });
    add("WAV", &|s| {
        s.container = Container::Wav;
        s.fix_for_container();
    });
    add("M4A 5.1->estéreo 48k", &|s| {
        s.container = Container::M4a;
        s.fix_for_container();
        s.channels = Channels::Stereo;
        s.sample = SampleRate::S48;
    });
    add("args extra + sin metadatos", &|s| {
        s.extra_out = "-metadata title=\"Hola mundo\"".into();
        s.strip_meta = true;
    });
    add("DVD PAL 4:3 recorte", &|s| {
        s.container = Container::Dvd;
        s.fix_for_container();
        s.dvd_pal = true;
        s.dvd_aspect = Aspect::A43;
        s.trim_end = "6".into();
    });
    add("GIF fps 10 alto 240", &|s| {
        s.container = Container::Gif;
        s.fps_mode = FpsMode::Fixed;
        s.fps = 10.0;
        s.scale = ScaleMode::Height;
        s.scale_h = 240;
        s.trim_end = "4".into();
    });
    add("remux MKV copiando subs", &|s| {
        s.container = Container::Mkv;
        s.vcodec = VCodec::Copy;
        s.acodec = ACodec::Copy;
        s.sub_mode = SubMode::Copy;
    });
    let (mut ok, mut bad) = (0, 0);
    for (i, (name, s)) in cases.iter().enumerate() {
        let out = dir.join(format!("caso{i:02}.{}", s.container.ext()));
        let plan = match engine::build_plan(s, Some(&info), Engine::Cpu, &caps) {
            Ok(p) => p,
            Err(e) => {
                println!("[PLAN-ERROR] {name}: {e}");
                bad += 1;
                continue;
            }
        };
        let (tx, rx) = mpsc::channel();
        engine::run_job(
            ff.clone(),
            input.to_path_buf(),
            out.clone(),
            vec![("CPU".into(), plan)],
            true,
            tx,
            Arc::new(AtomicBool::new(false)),
            Arc::new(|| {}),
        );
        let mut res = None;
        for m in rx.try_iter() {
            if let engine::Msg::Done(r) = m {
                res = Some(r);
            }
        }
        match res {
            Some(Ok(sz)) => {
                ok += 1;
                println!("[ OK ] {name}  ({} bytes)", sz);
            }
            Some(Err(e)) => {
                bad += 1;
                println!("[FALLO] {name}: {}", e.lines().next().unwrap_or(""));
            }
            None => {
                bad += 1;
                println!("[FALLO] {name}: sin resultado");
            }
        }
    }
    println!("\nResultado: {ok} correctos, {bad} con error");
}

fn main() -> Result<(), eframe::Error> {
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(|s| s == "--selftest").unwrap_or(false) {
        if let Some(f) = argv.get(2) {
            selftest(std::path::Path::new(f));
        }
        return Ok(());
    }
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Convertidor Studio")
            .with_inner_size([1340.0, 840.0])
            .with_min_inner_size([1040.0, 640.0])
            .with_icon(theme::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Convertidor Studio",
        options,
        Box::new(move |cc| Box::new(app::App::new(cc, files))),
    )
}
