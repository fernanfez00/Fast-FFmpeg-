//! Paneles de ajustes (vídeo, audio, imagen, subtítulos, avanzado, salida).

use crate::engine::*;
use crate::model::*;
use crate::theme::*;
use eframe::egui::{self, Margin, RichText, Ui};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Video,
    Audio,
    Image,
    Subs,
    Advanced,
    Output,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Video, Tab::Audio, Tab::Image, Tab::Subs, Tab::Advanced, Tab::Output];
    pub fn label(&self) -> &'static str {
        match self {
            Tab::Video => "🎞 Vídeo",
            Tab::Audio => "🔊 Audio",
            Tab::Image => "🖼 Imagen",
            Tab::Subs => "💬 Subtítulos",
            Tab::Advanced => "🛠 Avanzado",
            Tab::Output => "💾 Salida",
        }
    }
}

pub struct Env<'a> {
    pub caps: &'a Caps,
    pub info: Option<&'a MediaInfo>,
    pub input: Option<&'a Path>,
}

fn combo<T: Opt>(ui: &mut Ui, id: &str, v: &mut T) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_source(id)
        .selected_text(v.label())
        .width(230.0)
        .show_ui(ui, |ui| {
            for o in T::all() {
                if ui.selectable_value(v, *o, o.label()).clicked() {
                    changed = true;
                }
            }
        });
    changed
}

fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::none()
        .fill(CARD)
        .rounding(10.0)
        .stroke(egui::Stroke::new(1.0, STROKE))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title.to_uppercase()).small().strong().color(ACCENT));
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(6.0);
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([16.0, 10.0]).show(ui, add);
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(DIM));
}

fn drag_u32(ui: &mut Ui, v: &mut u32, range: std::ops::RangeInclusive<u32>, suffix: &str) {
    ui.add(egui::DragValue::new(v).clamp_range(range).suffix(suffix));
}

pub fn show_tab(ui: &mut Ui, tab: Tab, s: &mut Settings, env: &Env) {
    match tab {
        Tab::Video => video_tab(ui, s, env),
        Tab::Audio => audio_tab(ui, s),
        Tab::Image => image_tab(ui, s, env),
        Tab::Subs => subs_tab(ui, s),
        Tab::Advanced => advanced_tab(ui, s, env),
        Tab::Output => {}
    }
}

fn video_tab(ui: &mut Ui, s: &mut Settings, env: &Env) {
    card(ui, "Formato", |ui| {
        grid(ui, "fmt", |ui| {
            ui.label("Contenedor");
            if combo(ui, "container", &mut s.container) {
                s.fix_for_container();
            }
            ui.end_row();
        });
        if s.container.audio_only() {
            hint(ui, "Contenedor de solo audio: los ajustes de vídeo no se aplican. Configura el audio en su pestaña.");
        }
    });
    if s.container.audio_only() {
        return;
    }

    let locked = matches!(s.container, Container::Dvd | Container::Gif);
    if s.container == Container::Dvd {
        card(ui, "DVD-Video", |ui| {
            grid(ui, "dvd", |ui| {
                ui.label("Norma");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut s.dvd_pal, false, "NTSC 720×480");
                    ui.selectable_value(&mut s.dvd_pal, true, "PAL 720×576");
                });
                ui.end_row();
                ui.label("Proporción");
                combo(ui, "dvd_aspect", &mut s.dvd_aspect);
                ui.end_row();
            });
            hint(ui, "Vídeo MPEG-2 + audio AC-3, con barras negras si hace falta (nunca deforma la imagen).");
        });
    }

    if !locked {
        card(ui, "Códec y motor", |ui| {
            grid(ui, "codec", |ui| {
                ui.label("Códec de vídeo");
                if combo(ui, "vcodec", &mut s.vcodec) {
                    s.quality = rec_quality(s.vcodec);
                    s.fix_for_container();
                }
                ui.end_row();
                if s.vcodec != VCodec::Copy && gpu_encoder(s.vcodec, Engine::Nvenc).is_some() {
                    ui.label("Motor");
                    combo(ui, "engine", &mut s.engine);
                    ui.end_row();
                    ui.label("");
                    let eff = resolve_engine(s.vcodec, s.engine, env.caps);
                    ui.label(
                        RichText::new(format!(
                            "Se usará: {}{}",
                            eff.label(),
                            if env.caps.ready { "" } else { " (detectando…)" }
                        ))
                        .small()
                        .color(if eff == Engine::Cpu { DIM } else { OK }),
                    );
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut s.hwdec, "Decodificar también con la GPU (NVDEC)");
                    ui.end_row();
                }
            });
            if s.vcodec == VCodec::Copy {
                hint(ui, "Copia el vídeo tal cual: instantáneo y sin pérdida. Los filtros de imagen no se aplican.");
            }
        });
    }

    if s.vcodec != VCodec::Copy || locked {
        card(ui, "Calidad", |ui| {
            ui.horizontal(|ui| {
                for m in RateMode::all() {
                    ui.selectable_value(&mut s.rate, *m, m.label());
                }
            });
            ui.add_space(4.0);
            grid(ui, "rate", |ui| match s.rate {
                RateMode::Quality => {
                    ui.label("Calidad");
                    ui.add(egui::Slider::new(&mut s.quality, 0..=63));
                    ui.end_row();
                    ui.label("");
                    hint(ui, "Menor número = mejor calidad y archivo más grande. Típico: 18–24 (H.264), 22–28 (H.265).");
                    ui.end_row();
                }
                RateMode::Bitrate => {
                    ui.label("Bitrate de vídeo");
                    drag_u32(ui, &mut s.bitrate, 100..=100_000, " kbps");
                    ui.end_row();
                }
                RateMode::TargetSize => {
                    ui.label("Tamaño final");
                    ui.add(egui::DragValue::new(&mut s.target_mb).clamp_range(1.0..=100_000.0).speed(1.0).suffix(" MB"));
                    ui.end_row();
                    ui.label("Atajos");
                    ui.horizontal_wrapped(|ui| {
                        for (t, v) in [("10 MB", 9.5), ("50 MB", 49.0), ("CD 700", 690.0), ("DVD-5", 4400.0), ("DVD-9", 7900.0)] {
                            if ui.small_button(t).clicked() {
                                s.target_mb = v;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    hint(ui, "Calcula el bitrate según la duración para llegar a ese tamaño (incluye el audio).");
                    ui.end_row();
                }
            });
        });
        if !locked || s.container == Container::Dvd {
            card(ui, "Codificación", |ui| {
                grid(ui, "enc", |ui| {
                    ui.label("Velocidad ↔ compresión");
                    ui.add(
                        egui::Slider::new(&mut s.speed, 0..=8)
                            .custom_formatter(|v, _| X264_PRESETS[(v as usize).min(8)].to_string())
                            .custom_parser(|t| X264_PRESETS.iter().position(|p| *p == t.trim()).map(|i| i as f64)),
                    );
                    ui.end_row();
                    if !locked {
                        ui.label("Profundidad de color");
                        ui.checkbox(&mut s.ten_bit, "10 bits (menos bandas de color; no todos los reproductores lo soportan)");
                        ui.end_row();
                    }
                });
            });
        }
    }
}

fn audio_tab(ui: &mut Ui, s: &mut Settings) {
    let forced = s.container.forced_audio();
    card(ui, "Códec de audio", |ui| {
        grid(ui, "ac", |ui| {
            ui.label("Códec");
            if let Some(f) = forced {
                ui.label(RichText::new(f.label()).strong());
                ui.end_row();
                ui.label("");
                hint(ui, "Fijado por el contenedor elegido.");
            } else {
                combo(ui, "acodec", &mut s.acodec);
            }
            ui.end_row();
            if !matches!(s.acodec, ACodec::Copy | ACodec::None | ACodec::Flac | ACodec::Pcm) {
                ui.label("Bitrate");
                drag_u32(ui, &mut s.abitrate, 32..=640, " kbps");
                ui.end_row();
            }
        });
    });
    if matches!(s.acodec, ACodec::Copy | ACodec::None) && forced.is_none() {
        return;
    }
    card(ui, "Canales y frecuencia", |ui| {
        grid(ui, "ach", |ui| {
            ui.label("Canales");
            combo(ui, "channels", &mut s.channels);
            ui.end_row();
            ui.label("Frecuencia");
            combo(ui, "sample", &mut s.sample);
            ui.end_row();
            if forced.is_none() {
                ui.label("Pistas");
                ui.checkbox(&mut s.all_audio, "Conservar todas las pistas de audio");
                ui.end_row();
            }
        });
    });
    card(ui, "Volumen", |ui| {
        grid(ui, "avol", |ui| {
            ui.label("Ganancia");
            ui.add(egui::Slider::new(&mut s.volume_db, -20.0..=20.0).suffix(" dB"));
            ui.end_row();
            ui.label("Normalizar");
            ui.checkbox(&mut s.normalize, "Nivelar sonoridad (EBU R128, −16 LUFS)");
            ui.end_row();
        });
    });
}

fn image_tab(ui: &mut Ui, s: &mut Settings, env: &Env) {
    if s.container.audio_only() {
        hint(ui, "Este formato es solo audio.");
        return;
    }
    if s.vcodec == VCodec::Copy && !matches!(s.container, Container::Dvd | Container::Gif) {
        hint(ui, "Con «Copiar» el vídeo no se recodifica, así que los filtros no se aplican. Cambia el códec en la pestaña Vídeo.");
    }
    let dvd = s.container == Container::Dvd;
    card(ui, "Tamaño", |ui| {
        if dvd {
            hint(ui, "En DVD la resolución la fija la norma (720×480 / 720×576).");
            return;
        }
        grid(ui, "scale", |ui| {
            ui.label("Resolución");
            combo(ui, "scale_mode", &mut s.scale);
            ui.end_row();
            match s.scale {
                ScaleMode::Original => {}
                ScaleMode::Height => {
                    ui.label("Alto");
                    ui.horizontal_wrapped(|ui| {
                        for h in [2160u32, 1440, 1080, 720, 480, 360] {
                            if ui.selectable_label(s.scale_h == h, format!("{h}p")).clicked() {
                                s.scale_h = h;
                            }
                        }
                        drag_u32(ui, &mut s.scale_h, 16..=8640, " px");
                    });
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut s.no_upscale, "No ampliar si el original es más pequeño");
                    ui.end_row();
                }
                ScaleMode::Custom => {
                    ui.label("Ancho × Alto");
                    ui.horizontal(|ui| {
                        drag_u32(ui, &mut s.scale_w, 0..=16384, "");
                        ui.label("×");
                        drag_u32(ui, &mut s.scale_h, 0..=8640, "");
                        hint(ui, "0 = automático");
                    });
                    ui.end_row();
                }
            }
            if s.scale != ScaleMode::Original {
                ui.label("Algoritmo");
                combo(ui, "algo", &mut s.algo);
                ui.end_row();
            }
        });
        if let Some((w, h)) = env.info.and_then(|i| i.dims) {
            hint(ui, &format!("Original: {w}×{h}"));
        }
    });

    card(ui, "Fotogramas", |ui| {
        grid(ui, "fps", |ui| {
            ui.label("Fotogramas/s");
            ui.horizontal(|ui| {
                combo(ui, "fps_mode", &mut s.fps_mode);
                if s.fps_mode == FpsMode::Fixed {
                    for v in [24.0f32, 25.0, 30.0, 50.0, 60.0] {
                        if ui.selectable_label((s.fps - v).abs() < 0.01, format!("{v}")).clicked() {
                            s.fps = v;
                        }
                    }
                    ui.add(egui::DragValue::new(&mut s.fps).clamp_range(1.0..=240.0));
                }
            });
            ui.end_row();
            ui.label("Velocidad");
            ui.add(egui::Slider::new(&mut s.speed_factor, 0.5..=2.0).suffix("×"));
            ui.end_row();
        });
    });

    card(ui, "Recorte y rotación", |ui| {
        grid(ui, "crop", |ui| {
            ui.label("Recortar bordes");
            ui.horizontal_wrapped(|ui| {
                for (i, name) in ["Izq", "Arr", "Der", "Aba"].iter().enumerate() {
                    ui.label(RichText::new(*name).small().color(DIM));
                    ui.add(egui::DragValue::new(&mut s.crop[i]).clamp_range(0..=4000));
                }
            });
            ui.end_row();
            ui.label("Rotación");
            combo(ui, "rotate", &mut s.rotate);
            ui.end_row();
            ui.label("Voltear");
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.flip_h, "Horizontal");
                ui.checkbox(&mut s.flip_v, "Vertical");
            });
            ui.end_row();
        });
    });

    card(ui, "Filtros", |ui| {
        let levels = ["Desactivado", "Suave", "Medio", "Fuerte"];
        grid(ui, "filters", |ui| {
            ui.label("Desentrelazar");
            ui.checkbox(&mut s.deinterlace, "yadif (para vídeo entrelazado: TV, DVD antiguos)");
            ui.end_row();
            ui.label("Reducir ruido");
            ui.add(egui::Slider::new(&mut s.denoise, 0..=3).custom_formatter(|v, _| levels[v as usize % 4].to_string()));
            ui.end_row();
            ui.label("Nitidez");
            ui.add(egui::Slider::new(&mut s.sharpen, 0..=3).custom_formatter(|v, _| levels[v as usize % 4].to_string()));
            ui.end_row();
            ui.label("Brillo");
            ui.add(egui::Slider::new(&mut s.brightness, -0.5..=0.5));
            ui.end_row();
            ui.label("Contraste");
            ui.add(egui::Slider::new(&mut s.contrast, 0.5..=1.8));
            ui.end_row();
            ui.label("Saturación");
            ui.add(egui::Slider::new(&mut s.saturation, 0.0..=2.5));
            ui.end_row();
        });
        if ui.small_button("Restablecer filtros").clicked() {
            let d = Settings::default();
            s.deinterlace = false;
            s.denoise = 0;
            s.sharpen = 0;
            s.brightness = d.brightness;
            s.contrast = d.contrast;
            s.saturation = d.saturation;
        }
    });

    card(ui, "Cortar fragmento", |ui| {
        grid(ui, "trim", |ui| {
            ui.label("Inicio");
            ui.add(egui::TextEdit::singleline(&mut s.trim_start).hint_text("00:01:30 o 90").desired_width(140.0));
            ui.end_row();
            ui.label("Fin");
            ui.add(egui::TextEdit::singleline(&mut s.trim_end).hint_text("00:05:00 (vacío = hasta el final)").desired_width(220.0));
            ui.end_row();
        });
        if let Some(d) = env.info.and_then(|i| i.duration) {
            hint(ui, &format!("Duración total: {}", human_time(d)));
        }
    });
}

fn subs_tab(ui: &mut Ui, s: &mut Settings) {
    card(ui, "Subtítulos", |ui| {
        grid(ui, "subs", |ui| {
            ui.label("Modo");
            combo(ui, "sub_mode", &mut s.sub_mode);
            ui.end_row();
            if s.sub_mode == SubMode::Burn {
                ui.label("Archivo");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut s.sub_file).desired_width(210.0).hint_text("C:\\ruta\\subtitulos.srt"));
                    if ui.button("Examinar…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Subtítulos", &["srt", "ass", "ssa", "vtt"]).pick_file() {
                            s.sub_file = p.to_string_lossy().to_string();
                        }
                    }
                });
                ui.end_row();
            }
        });
        match s.sub_mode {
            SubMode::Copy => hint(ui, "Conserva las pistas de subtítulos del original (MP4/MOV/MKV/WebM). En otros formatos se omiten."),
            SubMode::Burn => hint(ui, "El texto se dibuja sobre la imagen. Si cortas con «Inicio», los tiempos pueden desfasarse."),
            SubMode::Drop => {}
        }
    });
    card(ui, "Metadatos", |ui| {
        ui.checkbox(&mut s.strip_meta, "Eliminar metadatos (título, autor, ubicación…)");
    });
}

fn advanced_tab(ui: &mut Ui, s: &mut Settings, env: &Env) {
    card(ui, "Parámetros personalizados de FFmpeg", |ui| {
        ui.label("Antes de la entrada (-i)");
        ui.add(egui::TextEdit::singleline(&mut s.extra_in).desired_width(f32::INFINITY).hint_text("ej. -hwaccel auto"));
        ui.add_space(4.0);
        ui.label("Después de la entrada (salida)");
        ui.add(egui::TextEdit::singleline(&mut s.extra_out).desired_width(f32::INFINITY).hint_text("ej. -x264-params ref=4 -metadata title=\"Mi video\""));
        hint(ui, "Se añaden tal cual y tienen prioridad sobre los ajustes de arriba. Admite comillas.");
    });

    card(ui, "Comando generado", |ui| {
        let input = env.input.map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("entrada.mp4"));
        let out = PathBuf::from(format!("salida.{}", s.container.ext()));
        let eng = if uses_video_encoder(s) { resolve_engine(s.vcodec, s.engine, env.caps) } else { Engine::Cpu };
        match build_plan(s, env.info, eng, env.caps) {
            Ok(plan) => {
                let cmd = preview_cmd(&plan, &input, &out);
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(12, 13, 18))
                    .rounding(8.0)
                    .inner_margin(Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(&cmd).monospace().size(12.0).color(egui::Color32::from_rgb(170, 220, 190))).wrap(true));
                    });
                if ui.button("Copiar comando").clicked() {
                    ui.ctx().copy_text(cmd);
                }
            }
            Err(e) => {
                ui.colored_label(WARN, e);
            }
        }
    });
}

/// Pestaña "Salida": opciones globales (no dependen del archivo).
pub fn output_tab(ui: &mut Ui, cfg: &mut AppConfig, ffmpeg: &mut Option<PathBuf>, changed_ffmpeg: &mut bool) {
    card(ui, "Destino", |ui| {
        ui.checkbox(&mut cfg.same_dir, "Guardar junto al archivo original");
        if !cfg.same_dir {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut cfg.out_dir).desired_width(250.0).hint_text("Carpeta de salida"));
                if ui.button("Examinar…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        cfg.out_dir = p.to_string_lossy().to_string();
                    }
                }
            });
        }
        ui.add_space(4.0);
        grid(ui, "names", |ui| {
            ui.label("Nombre");
            ui.add(egui::TextEdit::singleline(&mut cfg.template).desired_width(220.0));
            ui.end_row();
            ui.label("");
            hint(ui, "Variables: {name} original · {codec} · {res}");
            ui.end_row();
            ui.label("Si ya existe");
            combo(ui, "overwrite", &mut cfg.overwrite);
            ui.end_row();
        });
    });
    card(ui, "Cola", |ui| {
        grid(ui, "queue", |ui| {
            ui.label("Trabajos a la vez");
            drag_u32(ui, &mut cfg.parallel, 1..=4, "");
            ui.end_row();
            ui.label("Al terminar");
            combo(ui, "after", &mut cfg.after);
            ui.end_row();
        });
        hint(ui, "Con la GPU conviene 1–2 trabajos a la vez; con CPU, 1 (FFmpeg ya usa todos los núcleos).");
    });
    card(ui, "Interfaz", |ui| {
        grid(ui, "ui", |ui| {
            ui.label("Tamaño de la interfaz");
            ui.add(egui::Slider::new(&mut cfg.zoom, 0.8..=1.6).step_by(0.05));
            ui.end_row();
        });
    });
    card(ui, "FFmpeg", |ui| {
        match ffmpeg {
            Some(p) => {
                ui.label(RichText::new(format!("Listo: {}", p.display())).color(OK).small());
            }
            None => {
                ui.label(RichText::new("No se encontró FFmpeg").color(ERR));
            }
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut cfg.ffmpeg_path).desired_width(250.0).hint_text("Ruta a ffmpeg (opcional)"));
            if ui.button("Examinar…").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    cfg.ffmpeg_path = p.to_string_lossy().to_string();
                    *changed_ffmpeg = true;
                }
            }
            if ui.button("Comprobar").clicked() {
                *changed_ffmpeg = true;
            }
        });
        hint(ui, "Si ffmpeg está junto al programa o en el PATH, se detecta solo.");
    });
}
