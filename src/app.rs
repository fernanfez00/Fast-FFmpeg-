//! Aplicación: cola de trabajos, paneles y planificador.

use crate::engine::*;
use crate::model::*;
use crate::settings_ui::{self, Env, Tab};
use crate::theme::*;
use eframe::egui::{self, Align, Layout, Margin, RichText, Sense, Stroke, vec2};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const MEDIA_EXTS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts", "m2ts", "mts",
    "3gp", "ogv", "vob", "mxf", "mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma",
];

#[derive(Clone, Copy, PartialEq)]
pub enum Status {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
    Skipped,
}

pub struct Job {
    pub id: u64,
    pub path: PathBuf,
    pub settings: Settings,
    pub info: Option<MediaInfo>,
    pub status: Status,
    pub progress: f32,
    pub speed: String,
    pub eta: Option<f64>,
    pub out_path: Option<PathBuf>,
    pub out_size: Option<u64>,
    pub error: Option<String>,
    pub note: String,
    pub rx: Option<Receiver<Msg>>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub started: Option<Instant>,
    pub engine_label: String,
}

enum CardAction {
    None,
    Select,
    Remove,
    Cancel,
    Requeue,
    Reveal,
}

pub struct App {
    cfg: AppConfig,
    defaults: Settings,
    builtins: Vec<Preset>,
    jobs: Vec<Job>,
    next_id: u64,
    selected: Option<u64>,
    tab: Tab,
    ffmpeg: Option<PathBuf>,
    caps: Caps,
    caps_tx: Sender<Caps>,
    caps_rx: Receiver<Caps>,
    probe_tx: Sender<(u64, MediaInfo)>,
    probe_rx: Receiver<(u64, MediaInfo)>,
    repaint: Repaint,
    active: bool,
    run_done: usize,
    preset_name: String,
    toast: Option<(String, Instant)>,
    changed_ffmpeg: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        apply(&cc.egui_ctx);
        let cfg = AppConfig::load();
        let ctx = cc.egui_ctx.clone();
        let repaint: Repaint = Arc::new(move || ctx.request_repaint());
        let (caps_tx, caps_rx) = mpsc::channel();
        let (probe_tx, probe_rx) = mpsc::channel();
        let ffmpeg = find_ffmpeg(&cfg.ffmpeg_path);
        let mut app = App {
            defaults: cfg.defaults.clone(),
            cfg,
            builtins: builtin_presets(),
            jobs: vec![],
            next_id: 1,
            selected: None,
            tab: Tab::Video,
            ffmpeg,
            caps: Caps::default(),
            caps_tx,
            caps_rx,
            probe_tx,
            probe_rx,
            repaint,
            active: false,
            run_done: 0,
            preset_name: String::new(),
            toast: None,
            changed_ffmpeg: false,
        };
        app.start_caps();
        app.add_files(files);
        app
    }

    fn start_caps(&mut self) {
        self.caps = Caps::default();
        if let Some(p) = self.ffmpeg.clone() {
            let tx = self.caps_tx.clone();
            let rp = self.repaint.clone();
            thread::spawn(move || {
                let _ = tx.send(detect_caps(&p));
                rp();
            });
        }
    }

    fn say(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    // ───────────── cola ─────────────

    fn collect(path: &Path, out: &mut Vec<PathBuf>, explicit: bool) {
        if path.is_dir() {
            if let Ok(rd) = std::fs::read_dir(path) {
                let mut items: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
                items.sort();
                for p in items {
                    Self::collect(&p, out, false);
                }
            }
        } else if path.is_file() {
            let ok = explicit
                || path
                    .extension()
                    .map(|e| MEDIA_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
                    .unwrap_or(false);
            if ok {
                out.push(path.to_path_buf());
            }
        }
    }

    pub fn add_files(&mut self, paths: Vec<PathBuf>) {
        let mut all = vec![];
        for p in &paths {
            Self::collect(p, &mut all, true);
        }
        for p in all {
            let id = self.next_id;
            self.next_id += 1;
            self.jobs.push(Job {
                id,
                path: p.clone(),
                settings: self.defaults.clone(),
                info: None,
                status: Status::Pending,
                progress: 0.0,
                speed: String::new(),
                eta: None,
                out_path: None,
                out_size: None,
                error: None,
                note: String::new(),
                rx: None,
                cancel: None,
                started: None,
                engine_label: String::new(),
            });
            if let Some(ff) = self.ffmpeg.clone() {
                let tx = self.probe_tx.clone();
                let rp = self.repaint.clone();
                thread::spawn(move || {
                    let _ = tx.send((id, probe(&ff, &p)));
                    rp();
                });
            }
        }
    }

    fn pick_files(&mut self) {
        if let Some(v) = rfd::FileDialog::new().set_title("Añadir archivos").pick_files() {
            self.add_files(v);
        }
    }

    fn pick_folder(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_title("Añadir carpeta").pick_folder() {
            self.add_files(vec![p]);
        }
    }

    fn fail(&mut self, idx: usize, msg: &str) {
        let j = &mut self.jobs[idx];
        j.status = Status::Failed;
        j.error = Some(msg.to_string());
    }

    fn start_job(&mut self, idx: usize) {
        let (path, s, info) = {
            let j = &self.jobs[idx];
            (j.path.clone(), j.settings.clone(), j.info.clone())
        };
        let Some(ffmpeg) = self.ffmpeg.clone() else {
            self.fail(idx, "FFmpeg no está disponible. Configúralo en la pestaña Salida.");
            return;
        };
        let out_dir = if self.cfg.same_dir { None } else { Some(self.cfg.out_dir.clone()) };
        let Some(out) = output_path(&path, out_dir.as_deref(), &self.cfg.template, &s, self.cfg.overwrite) else {
            let j = &mut self.jobs[idx];
            j.status = Status::Skipped;
            j.note = "Ya existe un archivo de salida".into();
            return;
        };
        if let Some(parent) = out.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let encoder = uses_video_encoder(&s);
        let eng = if encoder { resolve_engine(s.vcodec, s.engine, &self.caps) } else { Engine::Cpu };
        let primary = match build_plan(&s, info.as_ref(), eng, &self.caps) {
            Ok(p) => p,
            Err(e) => {
                self.fail(idx, &e);
                return;
            }
        };
        let mut plans: Vec<(String, Plan)> = vec![];
        let label;
        if primary.gpu {
            label = eng.label().to_string();
            let cpu = build_plan(&s, info.as_ref(), Engine::Cpu, &self.caps);
            plans.push((label.clone(), primary));
            if let Ok(c) = cpu {
                plans.push(("CPU".into(), c));
            }
        } else {
            label = if encoder { "CPU".into() } else { String::new() };
            plans.push(("CPU".into(), primary));
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let (c2, rp, out2) = (cancel.clone(), self.repaint.clone(), out.clone());
            let replace = self.cfg.overwrite == Overwrite::Replace;
            thread::spawn(move || run_job(ffmpeg, path, out2, plans, replace, tx, c2, rp));
        }
        let j = &mut self.jobs[idx];
        j.status = Status::Running;
        j.progress = 0.0;
        j.speed.clear();
        j.eta = None;
        j.error = None;
        j.note.clear();
        j.out_path = Some(out);
        j.out_size = None;
        j.rx = Some(rx);
        j.cancel = Some(cancel);
        j.started = Some(Instant::now());
        j.engine_label = label;
    }

    fn stop_all(&mut self) {
        self.active = false;
        for j in &self.jobs {
            if let Some(c) = &j.cancel {
                c.store(true, Ordering::Relaxed);
            }
        }
    }

    fn poll(&mut self) {
        while let Ok(c) = self.caps_rx.try_recv() {
            self.caps = c;
        }
        while let Ok((id, info)) = self.probe_rx.try_recv() {
            if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                j.info = Some(info);
            }
        }
        let mut finished_now = 0;
        for j in &mut self.jobs {
            let mut done = None;
            if let Some(rx) = &j.rx {
                for m in rx.try_iter() {
                    match m {
                        Msg::Progress { pct, speed, .. } => {
                            j.progress = pct;
                            j.speed = speed;
                            if let Some(st) = j.started {
                                if pct > 0.02 {
                                    j.eta = Some(st.elapsed().as_secs_f64() * (1.0 - pct as f64) / pct as f64);
                                }
                            }
                        }
                        Msg::Note(n) => {
                            j.note = n;
                            j.engine_label = "CPU".into();
                        }
                        Msg::Done(r) => done = Some(r),
                    }
                }
            }
            if let Some(r) = done {
                j.rx = None;
                j.cancel = None;
                j.eta = None;
                match r {
                    Ok(size) => {
                        j.status = Status::Done;
                        j.progress = 1.0;
                        j.out_size = Some(size);
                        finished_now += 1;
                    }
                    Err(e) if e == CANCELLED => {
                        j.status = Status::Cancelled;
                    }
                    Err(e) => {
                        j.status = Status::Failed;
                        j.error = Some(e);
                    }
                }
            }
        }
        self.run_done += finished_now;
    }

    fn schedule(&mut self) {
        if !self.active {
            return;
        }
        let limit = self.cfg.parallel.clamp(1, 4) as usize;
        loop {
            let running = self.jobs.iter().filter(|j| j.status == Status::Running).count();
            if running >= limit {
                break;
            }
            match self.jobs.iter().position(|j| j.status == Status::Pending) {
                Some(i) => self.start_job(i),
                None => break,
            }
        }
        let busy = self.jobs.iter().any(|j| j.status == Status::Running || j.status == Status::Pending);
        if !busy {
            self.active = false;
            self.on_finished();
        }
    }

    fn on_finished(&mut self) {
        let n = std::mem::take(&mut self.run_done);
        if n == 0 {
            return;
        }
        self.say(format!("Cola terminada: {n} archivo(s) convertido(s)"));
        match self.cfg.after {
            After::Nothing => {}
            After::OpenFolder => {
                if let Some(p) = self.jobs.iter().rev().find_map(|j| (j.status == Status::Done).then(|| j.out_path.clone()).flatten()) {
                    reveal(&p);
                }
            }
            After::Shutdown => {
                #[cfg(windows)]
                {
                    let _ = command(Path::new("shutdown")).args(["/s", "/t", "60"]).spawn();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new("shutdown").args(["-h", "+1"]).spawn();
                }
                self.say("El equipo se apagará en 60 s. Para cancelar: ejecuta «shutdown /a»");
            }
        }
    }

    // ───────────── interfaz ─────────────

    fn ui_top(&mut self, ctx: &egui::Context) {
        let pending = self.jobs.iter().filter(|j| j.status == Status::Pending).count();
        let running = self.jobs.iter().filter(|j| j.status == Status::Running).count();
        egui::TopBottomPanel::top("top")
            .frame(
                egui::Frame::none()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(16.0, 10.0))
                    .stroke(Stroke::new(1.0, STROKE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    logo(ui, 28.0);
                    ui.label(RichText::new("Convertidor Studio").size(20.0).strong());
                    ui.add_space(18.0);
                    if ui.add(egui::Button::new(RichText::new("➕  Añadir archivos").strong()).min_size(vec2(0.0, 32.0))).clicked() {
                        self.pick_files();
                    }
                    if ui.add(egui::Button::new("➕  Añadir carpeta").min_size(vec2(0.0, 32.0))).clicked() {
                        self.pick_folder();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.active || running > 0 {
                            let b = egui::Button::new(RichText::new("✖  Detener").strong().color(egui::Color32::WHITE))
                                .fill(ERR)
                                .min_size(vec2(130.0, 34.0));
                            if ui.add(b).clicked() {
                                self.stop_all();
                            }
                        } else {
                            let b = egui::Button::new(RichText::new("▶  Iniciar cola").strong().color(egui::Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(vec2(150.0, 34.0));
                            if ui.add_enabled(pending > 0, b).clicked() {
                                self.active = true;
                                self.run_done = 0;
                            }
                        }
                    });
                });
            });
    }

    fn ui_bottom(&mut self, ctx: &egui::Context) {
        let total = self.jobs.len();
        let done = self.jobs.iter().filter(|j| matches!(j.status, Status::Done | Status::Skipped)).count();
        let sum: f32 = self
            .jobs
            .iter()
            .map(|j| match j.status {
                Status::Done | Status::Skipped | Status::Failed | Status::Cancelled => 1.0,
                _ => j.progress,
            })
            .sum();
        egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::none().fill(PANEL).inner_margin(Margin::symmetric(16.0, 7.0)).stroke(Stroke::new(1.0, STROKE)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    match &self.ffmpeg {
                        Some(_) => ui.label(RichText::new("FFmpeg: listo").small().color(OK)),
                        None => ui.label(RichText::new("FFmpeg: no encontrado").small().color(ERR)),
                    };
                    ui.label(RichText::new(format!("GPU: {}", self.caps.summary())).small().color(DIM));
                    if let Some((m, t)) = &self.toast {
                        if t.elapsed() < Duration::from_secs(12) {
                            ui.label(RichText::new(m).small().color(WARN));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if total > 0 {
                            ui.label(RichText::new(format!("{done}/{total}")).small().color(DIM));
                            ui.add(egui::ProgressBar::new(sum / total as f32).desired_width(200.0).desired_height(8.0).rounding(4.0).fill(ACCENT));
                        }
                    });
                });
            });
    }

    fn ui_right(&mut self, ctx: &egui::Context) {
        let (mut apply_all, mut use_default, mut requeue, mut deselect, mut save_now) = (false, false, false, false, false);
        egui::SidePanel::right("settings")
            .resizable(true)
            .default_width(460.0)
            .width_range(410.0..=720.0)
            .frame(egui::Frame::none().fill(PANEL).inner_margin(Margin::same(14.0)).stroke(Stroke::new(1.0, STROKE)))
            .show(ctx, |ui| {
                let App { cfg, jobs, selected, tab, caps, ffmpeg, defaults, builtins, preset_name, changed_ffmpeg, .. } = &mut *self;
                let sel_id: Option<u64> = *selected;
                let idx = sel_id.and_then(|id| jobs.iter().position(|j| j.id == id));
                let (title, settings, info, input, status): (String, &mut Settings, Option<&MediaInfo>, Option<&Path>, Option<Status>) =
                    match idx {
                        Some(i) => {
                            let j = &mut jobs[i];
                            let name = j.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            (name, &mut j.settings, j.info.as_ref(), Some(j.path.as_path()), Some(j.status))
                        }
                        None => ("Ajustes por defecto · archivos nuevos".to_string(), &mut *defaults, None, None, None),
                    };

                ui.horizontal(|ui| {
                    ui.label(RichText::new(if idx.is_some() { "AJUSTES DEL ARCHIVO" } else { "AJUSTES" }).small().color(DIM));
                    if idx.is_some() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("✖ Volver a los ajustes por defecto").clicked() {
                                deselect = true;
                            }
                        });
                    }
                });
                ui.add(egui::Label::new(RichText::new(title).strong().size(16.0)).truncate(true));
                if status == Some(Status::Running) {
                    ui.label(RichText::new("Este archivo ya se está procesando; los cambios no le afectan.").small().color(WARN));
                }
                ui.add_space(4.0);

                // presets
                let mut chosen: Option<Settings> = None;
                let mut del: Option<usize> = None;
                ui.horizontal(|ui| {
                    ui.label("Preset");
                    egui::ComboBox::from_id_source("presets")
                        .selected_text("Elegir preset…")
                        .width(250.0)
                        .show_ui(ui, |ui| {
                            ui.label(RichText::new("PREDEFINIDOS").small().color(DIM));
                            for p in builtins.iter() {
                                if ui.selectable_label(false, &p.name).clicked() {
                                    chosen = Some(p.settings.clone());
                                }
                            }
                            if !cfg.presets.is_empty() {
                                ui.separator();
                                ui.label(RichText::new("MIS PRESETS").small().color(DIM));
                                for (i, p) in cfg.presets.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        if ui.selectable_label(false, &p.name).clicked() {
                                            chosen = Some(p.settings.clone());
                                        }
                                        if ui.small_button("✖").on_hover_text("Borrar preset").clicked() {
                                            del = Some(i);
                                        }
                                    });
                                }
                            }
                        });
                });
                if let Some(c) = chosen {
                    *settings = c;
                }
                if let Some(i) = del {
                    cfg.presets.remove(i);
                    save_now = true;
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(preset_name).hint_text("Nombre para guardar como preset").desired_width(250.0));
                    if ui.button("💾 Guardar").clicked() && !preset_name.trim().is_empty() {
                        let name = preset_name.trim().to_string();
                        cfg.presets.retain(|p| p.name != name);
                        cfg.presets.push(Preset { name, settings: settings.clone() });
                        preset_name.clear();
                        save_now = true;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Aplicar a todos los pendientes").clicked() {
                        apply_all = true;
                    }
                    if idx.is_some() {
                        if ui.small_button("Usar como predeterminado").clicked() {
                            use_default = true;
                        }
                        if matches!(status, Some(Status::Done | Status::Failed | Status::Cancelled | Status::Skipped))
                            && ui.small_button("Volver a encolar").clicked()
                        {
                            requeue = true;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for t in Tab::ALL {
                        ui.selectable_value(tab, t, t.label());
                    }
                });
                ui.add_space(2.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if *tab == Tab::Output {
                        settings_ui::output_tab(ui, cfg, ffmpeg, changed_ffmpeg);
                    } else {
                        let env = Env { caps: &*caps, info, input };
                        settings_ui::show_tab(ui, *tab, settings, &env);
                    }
                });
            });

        if deselect {
            self.selected = None;
        }
        if apply_all || use_default || requeue {
            let src: Option<Settings> = match self.selected.and_then(|id| self.jobs.iter().find(|j| j.id == id)) {
                Some(j) => Some(j.settings.clone()),
                None => None,
            };
            let s = src.clone().unwrap_or_else(|| self.defaults.clone());
            if apply_all {
                let mut n = 0;
                for j in self.jobs.iter_mut().filter(|j| j.status == Status::Pending) {
                    j.settings = s.clone();
                    n += 1;
                }
                self.say(format!("Ajustes aplicados a {n} archivo(s) pendientes"));
            }
            if use_default {
                self.defaults = s;
                save_now = true;
                self.say("Guardado como ajustes por defecto");
            }
            if requeue {
                if let Some(id) = self.selected {
                    if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                        j.status = Status::Pending;
                        j.progress = 0.0;
                        j.error = None;
                        j.note.clear();
                    }
                }
            }
        }
        if save_now {
            self.cfg.defaults = self.defaults.clone();
            self.cfg.save();
        }
        if self.changed_ffmpeg {
            self.changed_ffmpeg = false;
            self.ffmpeg = find_ffmpeg(&self.cfg.ffmpeg_path);
            self.start_caps();
            let ids: Vec<(u64, PathBuf)> = self.jobs.iter().filter(|j| j.info.is_none()).map(|j| (j.id, j.path.clone())).collect();
            if let Some(ff) = self.ffmpeg.clone() {
                for (id, p) in ids {
                    let (tx, rp, ff) = (self.probe_tx.clone(), self.repaint.clone(), ff.clone());
                    thread::spawn(move || {
                        let _ = tx.send((id, probe(&ff, &p)));
                        rp();
                    });
                }
            }
        }
    }

    fn ui_center(&mut self, ctx: &egui::Context) {
        let mut action: Option<(usize, CardAction)> = None;
        let mut clear_done = false;
        let mut clear_all = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::same(18.0)))
            .show(ctx, |ui| {
                if self.ffmpeg.is_none() {
                    egui::Frame::none()
                        .fill(egui::Color32::from_rgb(60, 44, 20))
                        .rounding(10.0)
                        .inner_margin(Margin::same(12.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Atención: no se encontró FFmpeg. Colócalo junto al programa, instálalo en el PATH o indica su ruta.").color(WARN));
                                if ui.button("Configurar").clicked() {
                                    self.tab = Tab::Output;
                                    self.selected = None;
                                }
                            });
                        });
                    ui.add_space(8.0);
                }
                if self.jobs.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.22).max(20.0));
                        logo(ui, 72.0);
                        ui.label(RichText::new("Arrastra aquí tus vídeos o audios").size(24.0).strong());
                        ui.label(RichText::new("Elige un preset a la derecha, ajusta lo que quieras y pulsa «Iniciar cola».").color(DIM));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add_space((ui.available_width() / 2.0 - 140.0).max(0.0));
                            if ui.add(egui::Button::new(RichText::new("➕  Añadir archivos").strong()).min_size(vec2(160.0, 36.0))).clicked() {
                                self.pick_files();
                            }
                            if ui.add(egui::Button::new("➕  Añadir carpeta").min_size(vec2(140.0, 36.0))).clicked() {
                                self.pick_folder();
                            }
                        });
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Cola · {} archivo(s)", self.jobs.len())).strong().size(16.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Vaciar").clicked() {
                            clear_all = true;
                        }
                        if ui.small_button("Quitar terminados").clicked() {
                            clear_done = true;
                        }
                    });
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (i, j) in self.jobs.iter().enumerate() {
                        let a = job_card(ui, j, self.selected == Some(j.id));
                        if !matches!(a, CardAction::None) {
                            action = Some((i, a));
                        }
                        ui.add_space(6.0);
                    }
                });
            });

        if clear_all {
            self.stop_all();
            self.jobs.clear();
            self.selected = None;
        }
        if clear_done {
            self.jobs.retain(|j| !matches!(j.status, Status::Done | Status::Skipped | Status::Failed | Status::Cancelled));
        }
        if let Some((i, a)) = action {
            if i < self.jobs.len() {
                match a {
                    CardAction::Select => {
                        let id = self.jobs[i].id;
                        self.selected = if self.selected == Some(id) { None } else { Some(id) };
                        if self.tab == Tab::Output {
                            self.tab = Tab::Video;
                        }
                    }
                    CardAction::Remove => {
                        if self.selected == Some(self.jobs[i].id) {
                            self.selected = None;
                        }
                        self.jobs.remove(i);
                    }
                    CardAction::Cancel => {
                        if let Some(c) = &self.jobs[i].cancel {
                            c.store(true, Ordering::Relaxed);
                        }
                    }
                    CardAction::Requeue => {
                        let j = &mut self.jobs[i];
                        j.status = Status::Pending;
                        j.progress = 0.0;
                        j.error = None;
                        j.note.clear();
                    }
                    CardAction::Reveal => {
                        if let Some(p) = self.jobs[i].out_path.clone() {
                            reveal(&p);
                        }
                    }
                    CardAction::None => {}
                }
            }
        }
    }
}

fn reveal(p: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(p).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = p.parent().unwrap_or(p);
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

fn job_card(ui: &mut egui::Ui, j: &Job, selected: bool) -> CardAction {
    let mut act = CardAction::None;
    let (fill, stroke) = if selected {
        (CARD_HI, Stroke::new(1.5, ACCENT))
    } else {
        (CARD, Stroke::new(1.0, STROKE))
    };
    let dot_col = match j.status {
        Status::Pending => DIM,
        Status::Running => ACCENT,
        Status::Done => OK,
        Status::Failed => ERR,
        Status::Cancelled | Status::Skipped => WARN,
    };
    egui::Frame::none()
        .fill(fill)
        .rounding(12.0)
        .stroke(stroke)
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let w = ui.available_width();
                ui.allocate_ui_with_layout(vec2((w - 112.0).max(60.0), 24.0), Layout::left_to_right(Align::Center), |ui| {
                    dot(ui, dot_col);
                    let name = j.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let r = ui.add(egui::Label::new(RichText::new(name).strong().size(15.5)).truncate(true).sense(Sense::click()));
                    if r.clicked() {
                        act = CardAction::Select;
                    }
                    r.on_hover_text(j.path.display().to_string());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if j.status == Status::Running {
                        if ui.small_button("✖").on_hover_text("Detener este archivo").clicked() {
                            act = CardAction::Cancel;
                        }
                    } else if ui.small_button("✖").on_hover_text("Quitar de la cola").clicked() {
                        act = CardAction::Remove;
                    }
                    if ui.small_button("⚙").on_hover_text("Ajustes de este archivo").clicked() {
                        act = CardAction::Select;
                    }
                    if j.status == Status::Done && ui.small_button("Mostrar").on_hover_text("Mostrar en la carpeta").clicked() {
                        act = CardAction::Reveal;
                    }
                    if matches!(j.status, Status::Failed | Status::Cancelled | Status::Skipped)
                        && ui.small_button("Reencolar").on_hover_text("Volver a encolar").clicked()
                    {
                        act = CardAction::Requeue;
                    }
                });
            });
            let info = j.info.as_ref().map(|i| i.describe()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Leyendo información…".into());
            ui.label(RichText::new(info).small().color(DIM));
            let mut line = format!("»  {}", j.settings.summary());
            if !j.engine_label.is_empty() && j.status != Status::Pending {
                line.push_str(&format!("  ·  {}", j.engine_label));
            }
            ui.label(RichText::new(line).small().color(egui::Color32::from_rgb(160, 140, 255)));

            match j.status {
                Status::Running | Status::Done => {
                    let p = if j.status == Status::Done { 1.0 } else { j.progress };
                    let col = if j.status == Status::Done { OK } else { ACCENT };
                    ui.add(egui::ProgressBar::new(p).desired_height(10.0).rounding(5.0).fill(col));
                    let mut t = if j.status == Status::Done {
                        let mut s = String::from("Completado");
                        if let Some(sz) = j.out_size {
                            s.push_str(&format!("  ·  {}", human_size(sz)));
                            if let Some(orig) = j.info.as_ref().map(|i| i.size).filter(|s| *s > 0) {
                                s.push_str(&format!("  ({:+.0}% vs original)", (sz as f64 / orig as f64 - 1.0) * 100.0));
                            }
                        }
                        if let Some(st) = j.started {
                            let _ = st;
                        }
                        s
                    } else {
                        let mut s = format!("{:.0}%", p * 100.0);
                        if !j.speed.is_empty() && j.speed != "N/A" {
                            s.push_str(&format!("  ·  {}", j.speed));
                        }
                        if let Some(e) = j.eta {
                            s.push_str(&format!("  ·  quedan {}", human_time(e)));
                        }
                        s
                    };
                    if !j.note.is_empty() {
                        t.push_str(&format!("  ·  {}", j.note));
                    }
                    ui.label(RichText::new(t).small().color(if j.status == Status::Done { OK } else { DIM }));
                }
                Status::Failed => {
                    let e = j.error.clone().unwrap_or_default();
                    let first: String = e.lines().take(2).collect::<Vec<_>>().join(" ");
                    let r = ui.add(egui::Label::new(RichText::new(format!("✖ {first}")).small().color(ERR)).truncate(true));
                    r.on_hover_text(e);
                }
                Status::Cancelled => {
                    ui.label(RichText::new("Cancelado").small().color(WARN));
                }
                Status::Skipped => {
                    ui.label(RichText::new(format!("Omitido · {}", j.note)).small().color(WARN));
                }
                Status::Pending => {}
            }
        });
    act
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();

        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.add_files(dropped);
        }
        self.schedule();

        if (ctx.zoom_factor() - self.cfg.zoom).abs() > 0.001 {
            ctx.set_zoom_factor(self.cfg.zoom);
        }

        self.ui_top(ctx);
        self.ui_bottom(ctx);
        self.ui_right(ctx);
        self.ui_center(ctx);

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            let rect = ctx.screen_rect();
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgba_unmultiplied(15, 16, 22, 215));
            painter.rect_stroke(rect.shrink(18.0), 16.0, Stroke::new(2.0, ACCENT));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Suelta los archivos para añadirlos",
                egui::FontId::proportional(28.0),
                TEXT,
            );
        }

        if self.active || self.jobs.iter().any(|j| j.status == Status::Running || j.info.is_none()) {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let mut any = false;
        for j in &self.jobs {
            if let Some(c) = &j.cancel {
                c.store(true, Ordering::Relaxed);
                any = true;
            }
        }
        self.cfg.defaults = self.defaults.clone();
        self.cfg.save();
        if any {
            thread::sleep(Duration::from_millis(500));
        }
    }
}
