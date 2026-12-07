use std::env;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Instant;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const FORMATOS: &[&str] = &[
    "mp4", "mkv", "webm", "avi", "mov", "mpg", "gif", "mp3", "m4a", "wav", "flac", "ogg",
];

#[derive(Clone, Copy)]
enum Calidad {
    Baja,
    Media,
    Alta,
}

fn pick<T>(q: Calidad, baja: T, media: T, alta: T) -> T {
    match q {
        Calidad::Baja => baja,
        Calidad::Media => media,
        Calidad::Alta => alta,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Codec {
    H264,
    H265,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Aspecto {
    #[default]
    Auto,
    A169,
    A43,
}

/// Parámetros de DVD (solo para formato mpg)
#[derive(Clone, Default)]
struct Dvd {
    pal: bool,
    aspecto: Aspecto,
    dims: Option<(u32, u32)>,
    dur: Option<f64>,
    tamano_gb: Option<f64>,
}

struct Opciones {
    entradas: Vec<PathBuf>,
    formato: String,
    calidad: Calidad,
    codec: Codec,
    forzar_cpu: bool,
    pal: bool,
    aspecto: Aspecto,
    tamano_gb: Option<f64>,
    salida: Option<PathBuf>,
    resolucion: Option<u32>,
    ffmpeg: Option<String>,
}

fn s(list: &[&str]) -> Vec<String> {
    list.iter().map(|x| x.to_string()).collect()
}

/// Argumentos de FFmpeg: (antes de -i, después de -i)
type Plan = (Vec<String>, Vec<String>);

fn hilos() -> String {
    thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(12)
        .to_string()
}

fn es_h26x(fmt: &str) -> bool {
    matches!(fmt, "mp4" | "mov" | "mkv")
}

/// Construye el plan de FFmpeg. Con `gpu = true` usa NVENC (GTX 1650 Super)
/// para mp4/mov/mkv; en el resto de formatos usa CPU (optimizado para Ryzen 5 1600).
fn plan(
    fmt: &str,
    q: Calidad,
    res: Option<u32>,
    codec: Codec,
    gpu: bool,
    dvd: &Dvd,
) -> Result<Plan, String> {
    let mut antes: Vec<String> = vec![];
    let mut v: Vec<String> = match fmt {
        "mp4" | "mov" | "mkv" => {
            let mut v = s(&["-map", "0:v:0?", "-map", "0:a?", "-sn", "-dn"]);
            if gpu {
                // Decodificación por NVDEC; los frames vuelven a RAM para poder filtrar (escala)
                antes = s(&["-hwaccel", "cuda"]);
                match codec {
                    Codec::H264 => v.extend(s(&[
                        "-c:v", "h264_nvenc", "-preset", pick(q, "p4", "p5", "p6"),
                        "-tune", "hq", "-rc", "vbr", "-cq", pick(q, "30", "25", "20"),
                        "-b:v", "0", "-spatial-aq", "1", "-temporal-aq", "1",
                        "-rc-lookahead", "20", "-bf", "3", "-profile:v", "high",
                        "-pix_fmt", "yuv420p",
                    ])),
                    Codec::H265 => v.extend(s(&[
                        "-c:v", "hevc_nvenc", "-preset", pick(q, "p4", "p5", "p6"),
                        "-tune", "hq", "-rc", "vbr", "-cq", pick(q, "32", "27", "22"),
                        "-b:v", "0", "-spatial-aq", "1", "-temporal-aq", "1",
                        "-rc-lookahead", "20", "-bf", "3", "-profile:v", "main",
                        "-pix_fmt", "yuv420p", "-tag:v", "hvc1",
                    ])),
                }
            } else {
                match codec {
                    Codec::H264 => v.extend(s(&[
                        "-c:v", "libx264", "-preset", pick(q, "veryfast", "fast", "medium"),
                        "-crf", pick(q, "28", "23", "18"), "-pix_fmt", "yuv420p",
                    ])),
                    Codec::H265 => v.extend(s(&[
                        "-c:v", "libx265", "-preset", pick(q, "veryfast", "fast", "medium"),
                        "-crf", pick(q, "30", "26", "21"), "-pix_fmt", "yuv420p",
                        "-tag:v", "hvc1", "-x265-params", "log-level=error",
                    ])),
                }
            }
            v.extend(s(&["-c:a", "aac", "-b:a", pick(q, "96k", "128k", "192k")]));
            if fmt != "mkv" {
                v.extend(s(&["-movflags", "+faststart"]));
            }
            v
        }
        "webm" => {
            let mut v = s(&["-map", "0:v:0?", "-map", "0:a?", "-sn", "-dn"]);
            // VP9 en CPU es lento: row-mt + tiles aprovechan los 12 hilos del Ryzen
            v.extend(s(&[
                "-c:v", "libvpx-vp9", "-crf", pick(q, "36", "32", "26"), "-b:v", "0",
                "-deadline", "good", "-cpu-used", pick(q, "4", "3", "2"),
                "-row-mt", "1", "-tile-columns", "2", "-threads", &hilos(),
                "-c:a", "libopus", "-b:a", "128k",
            ]));
            v
        }
        "avi" => {
            let mut v = s(&["-map", "0:v:0?", "-map", "0:a?", "-sn", "-dn"]);
            v.extend(s(&[
                "-c:v", "mpeg4", "-q:v", pick(q, "8", "5", "2"),
                "-c:a", "libmp3lame", "-q:a", "4",
            ]));
            v
        }
        "gif" => {
            let base = match res {
                Some(h) => format!("fps=12,scale=-2:{h}:flags=lanczos"),
                None => "fps=12,scale=480:-1:flags=lanczos".to_string(),
            };
            let vf = format!("{base},split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5");
            return Ok((antes, vec!["-an".into(), "-vf".into(), vf, "-loop".into(), "0".into()]));
        }
        "mpg" | "mpeg" => {
            // DVD-Video: MPEG-2 + AC-3, 720x480 (NTSC) o 720x576 (PAL), con barras si hace falta
            let alto: u32 = if dvd.pal { 576 } else { 480 };
            let es43 = match dvd.aspecto {
                Aspecto::A43 => true,
                Aspecto::A169 => false,
                Aspecto::Auto => dvd
                    .dims
                    .map(|(w, h)| (w as f64 / h as f64) < 1.5)
                    .unwrap_or(false),
            };
            let (dar, razon, sar) = match (es43, dvd.pal) {
                (false, false) => ("16:9", 16.0 / 9.0, "32/27"),
                (false, true) => ("16:9", 16.0 / 9.0, "64/45"),
                (true, false) => ("4:3", 4.0 / 3.0, "8/9"),
                (true, true) => ("4:3", 4.0 / 3.0, "16/15"),
            };
            let mut aw = (alto as f64 * razon).round() as u32;
            if aw % 2 == 1 {
                aw += 1;
            }
            let vf = format!(
                "scale={aw}:{alto}:force_original_aspect_ratio=decrease:force_divisible_by=2,\
                 pad={aw}:{alto}:(ow-iw)/2:(oh-ih)/2:black,scale=720:{alto}:flags=lanczos,setsar={sar}"
            );
            let br = format!("{}k", bitrate_dvd(q, dvd));
            let mut v = s(&[
                "-map", "0:v:0?", "-map", "0:a:0?", "-sn", "-dn",
                "-target", if dvd.pal { "pal-dvd" } else { "ntsc-dvd" },
                "-vf", &vf, "-aspect", dar, "-b:v", &br, "-maxrate", "9000k",
                "-bf", "2", "-c:a", "ac3", "-b:a", "192k", "-ac", "2", "-ar", "48000",
            ]);
            if !matches!(q, Calidad::Baja) {
                v.extend(s(&["-mbd", "rd", "-trellis", "2", "-cmp", "2", "-subcmp", "2"]));
            }
            return Ok((antes, v));
        }
        "mp3" => s(&["-vn", "-c:a", "libmp3lame", "-q:a", pick(q, "6", "4", "2")]),
        "m4a" | "aac" => s(&["-vn", "-c:a", "aac", "-b:a", pick(q, "96k", "160k", "256k")]),
        "wav" => s(&["-vn", "-c:a", "pcm_s16le"]),
        "flac" => s(&["-vn", "-c:a", "flac"]),
        "ogg" => s(&["-vn", "-c:a", "libvorbis", "-q:a", pick(q, "3", "5", "7")]),
        otro => {
            return Err(format!(
                "Formato '{otro}' no soportado. Usa: {}",
                FORMATOS.join(", ")
            ))
        }
    };
    let es_video = matches!(fmt, "mp4" | "mov" | "mkv" | "webm" | "avi");
    if let (true, Some(h)) = (es_video, res) {
        v.push("-vf".into());
        v.push(format!("scale=-2:{h}"));
    }
    Ok((antes, v))
}

fn extension(fmt: &str) -> &str {
    match fmt {
        "aac" => "m4a",
        "mpeg" => "mpg",
        otro => otro,
    }
}

/// Bitrate de video (kbps) para DVD: calculado para llenar el tamaño pedido, o según calidad.
fn bitrate_dvd(q: Calidad, dvd: &Dvd) -> u32 {
    if let (Some(gb), Some(d)) = (dvd.tamano_gb, dvd.dur) {
        if d > 0.0 {
            let kbps = (gb * 1e9 * 8.0 * 0.97 / d - 192_000.0) / 1000.0;
            return kbps.clamp(1500.0, 8000.0) as u32;
        }
    }
    pick(q, 3500, 5000, 7000)
}

/// Comprueba que NVENC funcione de verdad (driver NVIDIA + FFmpeg con soporte).
fn nvenc_disponible(ffmpeg: &Path) -> bool {
    Command::new(ffmpeg)
        .args([
            "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
            "color=c=black:s=256x256:d=0.2", "-c:v", "h264_nvenc", "-f", "null", "-",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|st| st.success())
        .unwrap_or(false)
}

fn buscar_ffmpeg(manual: Option<String>) -> Option<PathBuf> {
    let mut candidatos: Vec<PathBuf> = Vec::new();
    if let Some(m) = manual {
        candidatos.push(PathBuf::from(m));
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let nombre = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
            candidatos.push(dir.join(nombre));
        }
    }
    candidatos.push(PathBuf::from("ffmpeg"));
    candidatos.into_iter().find(|p| {
        Command::new(p)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|st| st.success())
            .unwrap_or(false)
    })
}

fn sonda(ffmpeg: &Path, archivo: &Path) -> String {
    Command::new(ffmpeg)
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(archivo)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).to_string())
        .unwrap_or_default()
}

fn parse_duracion(txt: &str) -> Option<f64> {
    let pos = txt.find("Duration: ")?;
    let t = txt[pos + 10..].split(',').next()?.trim().to_string();
    let p: Vec<&str> = t.split(':').collect();
    if p.len() != 3 {
        return None;
    }
    Some(
        p[0].parse::<f64>().ok()? * 3600.0
            + p[1].parse::<f64>().ok()? * 60.0
            + p[2].parse::<f64>().ok()?,
    )
}

fn parse_dims(txt: &str) -> Option<(u32, u32)> {
    let linea = txt.lines().find(|l| l.contains("Video:"))?;
    for tok in linea.split(|c| c == ' ' || c == ',' || c == '[') {
        if let Some((a, b)) = tok.split_once('x') {
            if let (Ok(w), Ok(h)) = (a.parse::<u32>(), b.parse::<u32>()) {
                if w >= 64 && h >= 64 {
                    return Some((w, h));
                }
            }
        }
    }
    None
}

fn duracion(ffmpeg: &Path, archivo: &Path) -> Option<f64> {
    parse_duracion(&sonda(ffmpeg, archivo))
}

fn salida_unica(entrada: &Path, dir: Option<&Path>, ext: &str) -> PathBuf {
    let stem = entrada
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|| "salida".into());
    let dir: PathBuf = match dir {
        Some(d) => d.to_path_buf(),
        None => entrada.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let mut n = 0u32;
    loop {
        let nombre = match n {
            0 => format!("{stem}.{ext}"),
            1 => format!("{stem}_convertido.{ext}"),
            _ => format!("{stem}_convertido_{n}.{ext}"),
        };
        let p = dir.join(nombre);
        if !p.exists() && p != entrada {
            return p;
        }
        n += 1;
    }
}

fn barra(pct: f64) {
    let total = 30usize;
    let llenos = ((pct / 100.0) * total as f64) as usize;
    let llenos = llenos.min(total);
    print!(
        "\r  [{}{}] {:5.1}%",
        "#".repeat(llenos),
        "-".repeat(total - llenos),
        pct
    );
    io::stdout().flush().ok();
}

fn convertir(
    ffmpeg: &Path,
    entrada: &Path,
    salida: &Path,
    plan: &Plan,
) -> Result<(), String> {
    let dur = duracion(ffmpeg, entrada);
    let inicio = Instant::now();

    let mut child = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(&plan.0)
        .arg("-i")
        .arg(entrada)
        .args(&plan.1)
        .args(["-progress", "pipe:1", "-nostats"])
        .arg(salida)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar FFmpeg: {e}"))?;

    let mut stderr = child.stderr.take().ok_or("sin stderr")?;
    let hilo_err = thread::spawn(move || {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf);
        buf
    });

    let stdout = child.stdout.take().ok_or("sin stdout")?;
    for linea in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(v) = linea.strip_prefix("out_time_us=") {
            if let Ok(us) = v.trim().parse::<f64>() {
                match dur {
                    Some(d) if d > 0.0 => barra((us / 1e6 / d * 100.0).clamp(0.0, 100.0)),
                    _ => {
                        print!("\r  Procesado: {:.0} s de video", us / 1e6);
                        io::stdout().flush().ok();
                    }
                }
            }
        }
    }

    let estado = child.wait().map_err(|e| e.to_string())?;
    let errores = hilo_err.join().unwrap_or_default();

    if !estado.success() {
        let _ = std::fs::remove_file(salida);
        println!();
        return Err(format!("FFmpeg falló:\n{}", errores.trim()));
    }
    barra(100.0);
    println!("\n  Listo en {:.1} s", inicio.elapsed().as_secs_f32());
    Ok(())
}

fn leer(prompt: &str) -> String {
    print!("{prompt}");
    io::stdout().flush().ok();
    let mut s = String::new();
    io::stdin().read_line(&mut s).ok();
    s.trim().to_string()
}

fn limpiar_ruta(s: &str) -> String {
    s.trim().trim_matches('"').trim_matches('\'').trim().to_string()
}

fn pausa() {
    let _ = leer("\nPresiona Enter para salir...");
}

fn ayuda() {
    println!(
        "Convertidor de video v{VERSION} (motor: FFmpeg)

USO:
  convertidor [OPCIONES] <archivo> [archivo2 ...]
  convertidor                (sin argumentos: modo interactivo)

OPCIONES:
  -f, --formato <fmt>       {}
                            (por defecto: mp4)
  -q, --calidad <nivel>     baja | media | alta   (por defecto: media)
  -c, --codec <h264|h265>   Códec de video para mp4/mkv/mov (por defecto: h264)
      --cpu                 Fuerza CPU (por defecto usa la GPU NVIDIA si está disponible)
      --norma <ntsc|pal>    Solo mpg (DVD): ntsc = 720x480 (por defecto), pal = 720x576
      --aspecto <a>         Solo mpg (DVD): auto (por defecto) | 16:9 | 4:3
      --tamano <GB>         Solo mpg (DVD): ajusta el bitrate para que quepa en ese tamaño
                            (ej. 4.4 para DVD-5, 7.9 para DVD-9; para una película por disco)
  -r, --resolucion <alto>   Alto en píxeles, ej. 720, 1080 (solo video/gif)
  -o, --salida <carpeta>    Carpeta de destino (por defecto: junto al original)
      --ffmpeg <ruta>       Ruta a ffmpeg si no está en el PATH
  -h, --ayuda               Muestra esta ayuda
  -V, --version             Muestra la versión

EJEMPLOS:
  convertidor video.mkv
  convertidor -f webm -q alta -r 720 clip.mp4
  convertidor -f mp3 pelicula.mp4 -o C:\\Musica
  convertidor -f mpg --tamano 4.4 pelicula.mkv    (DVD NTSC que cabe en un DVD-5)",
        FORMATOS.join(" | ")
    );
}

fn parsear_calidad(t: &str) -> Result<Calidad, String> {
    match t.to_lowercase().as_str() {
        "baja" | "low" | "1" => Ok(Calidad::Baja),
        "media" | "medium" | "2" => Ok(Calidad::Media),
        "alta" | "high" | "3" => Ok(Calidad::Alta),
        _ => Err(format!("Calidad '{t}' no válida (baja, media, alta)")),
    }
}

fn parsear_args(args: Vec<String>) -> Result<Option<Opciones>, String> {
    let mut o = Opciones {
        entradas: vec![],
        formato: "mp4".into(),
        calidad: Calidad::Media,
        codec: Codec::H264,
        forzar_cpu: false,
        pal: false,
        aspecto: Aspecto::Auto,
        tamano_gb: None,
        salida: None,
        resolucion: None,
        ffmpeg: None,
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut valor = |nombre: &str| it.next().ok_or(format!("Falta el valor de {nombre}"));
        match a.as_str() {
            "-h" | "--ayuda" | "--help" => {
                ayuda();
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("convertidor {VERSION}");
                return Ok(None);
            }
            "-f" | "--formato" => o.formato = valor("--formato")?.to_lowercase(),
            "-q" | "--calidad" => o.calidad = parsear_calidad(&valor("--calidad")?)?,
            "-c" | "--codec" => {
                o.codec = match valor("--codec")?.to_lowercase().as_str() {
                    "h264" | "x264" | "avc" => Codec::H264,
                    "h265" | "x265" | "hevc" => Codec::H265,
                    t => return Err(format!("Códec '{t}' no válido (h264, h265)")),
                }
            }
            "--cpu" => o.forzar_cpu = true,
            "--norma" => {
                o.pal = match valor("--norma")?.to_lowercase().as_str() {
                    "pal" => true,
                    "ntsc" => false,
                    t => return Err(format!("Norma '{t}' no válida (ntsc, pal)")),
                }
            }
            "--aspecto" => {
                o.aspecto = match valor("--aspecto")?.as_str() {
                    "auto" => Aspecto::Auto,
                    "16:9" => Aspecto::A169,
                    "4:3" => Aspecto::A43,
                    t => return Err(format!("Aspecto '{t}' no válido (auto, 16:9, 4:3)")),
                }
            }
            "--tamano" => {
                let t = valor("--tamano")?;
                o.tamano_gb = Some(
                    t.replace(',', ".")
                        .parse::<f64>()
                        .map_err(|_| format!("Tamaño inválido: {t}"))?,
                );
            }
            "-r" | "--resolucion" => {
                let t = valor("--resolucion")?;
                o.resolucion = Some(t.parse().map_err(|_| format!("Resolución inválida: {t}"))?);
            }
            "-o" | "--salida" => o.salida = Some(PathBuf::from(valor("--salida")?)),
            "--ffmpeg" => o.ffmpeg = Some(valor("--ffmpeg")?),
            x if x.starts_with('-') && x.len() > 1 => {
                return Err(format!("Opción desconocida: {x}"))
            }
            _ => o.entradas.push(PathBuf::from(limpiar_ruta(&a))),
        }
    }
    if o.entradas.is_empty() {
        return Err("No indicaste ningún archivo. Usa --ayuda.".into());
    }
    Ok(Some(o))
}

fn modo_interactivo() -> Opciones {
    println!("=== Convertidor de video v{VERSION} ===\n");
    let ruta = loop {
        let r = limpiar_ruta(&leer("Arrastra aquí el archivo (o escribe la ruta): "));
        if Path::new(&r).is_file() {
            break r;
        }
        println!("  No encontré ese archivo, intenta de nuevo.");
    };
    println!("\nFormatos de salida:");
    for (i, f) in FORMATOS.iter().enumerate() {
        println!("  {:>2}) {}", i + 1, f);
    }
    let formato = loop {
        let r = leer("Elige formato (número o nombre) [1 = mp4]: ");
        if r.is_empty() {
            break FORMATOS[0].to_string();
        }
        if let Ok(n) = r.parse::<usize>() {
            if n >= 1 && n <= FORMATOS.len() {
                break FORMATOS[n - 1].to_string();
            }
        } else if FORMATOS.contains(&r.to_lowercase().as_str()) {
            break r.to_lowercase();
        }
        println!("  Opción no válida.");
    };
    let calidad = loop {
        let r = leer("Calidad: 1) baja  2) media  3) alta [2]: ");
        if r.is_empty() {
            break Calidad::Media;
        }
        if let Ok(c) = parsear_calidad(&r) {
            break c;
        }
    };
    let codec = if es_h26x(&formato) {
        match leer("Códec: 1) H.264 (compatible)  2) H.265 (archivos más chicos) [1]: ").as_str() {
            "2" => Codec::H265,
            _ => Codec::H264,
        }
    } else {
        Codec::H264
    };
    let (mut pal, mut aspecto, mut tamano_gb) = (false, Aspecto::Auto, None);
    let mut resolucion = None;
    if formato == "mpg" {
        pal = leer("Norma DVD: 1) NTSC (720x480)  2) PAL (720x576) [1]: ") == "2";
        aspecto = match leer("Aspecto: 1) automático  2) 16:9  3) 4:3 [1]: ").as_str() {
            "2" => Aspecto::A169,
            "3" => Aspecto::A43,
            _ => Aspecto::Auto,
        };
        tamano_gb = leer("Tamaño objetivo en GB (ej. 4.4 para DVD-5) o Enter para usar la calidad: ")
            .replace(',', ".")
            .parse::<f64>()
            .ok();
    } else {
        resolucion = leer("Alto en píxeles (ej. 720) o Enter para mantener original: ")
            .parse::<u32>()
            .ok();
    }
    Opciones {
        entradas: vec![PathBuf::from(ruta)],
        formato,
        calidad,
        codec,
        forzar_cpu: false,
        pal,
        aspecto,
        tamano_gb,
        salida: None,
        resolucion,
        ffmpeg: None,
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let interactivo = args.is_empty();

    let opciones = if interactivo {
        modo_interactivo()
    } else {
        match parsear_args(args) {
            Ok(Some(o)) => o,
            Ok(None) => return,
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(2);
            }
        }
    };

    let codigo = ejecutar(opciones);
    if interactivo {
        pausa();
    }
    std::process::exit(codigo);
}

fn ejecutar(o: Opciones) -> i32 {
    // Valida el formato antes de hacer nada más
    if let Err(e) = plan(&o.formato, o.calidad, o.resolucion, o.codec, false, &Dvd::default()) {
        eprintln!("Error: {e}");
        return 2;
    }
    let ffmpeg = match buscar_ffmpeg(o.ffmpeg.clone()) {
        Some(f) => f,
        None => {
            eprintln!(
                "Error: no se encontró FFmpeg.\n\
                 Coloca ffmpeg junto al programa, instálalo en el PATH o usa --ffmpeg <ruta>."
            );
            return 3;
        }
    };

    let es_dvd = matches!(o.formato.as_str(), "mpg" | "mpeg");
    let usar_gpu = es_h26x(&o.formato) && !o.forzar_cpu && nvenc_disponible(&ffmpeg);
    if es_h26x(&o.formato) {
        println!(
            "Aceleración: {}",
            if usar_gpu { "GPU NVIDIA (NVENC)" } else { "CPU" }
        );
    } else {
        println!("Aceleración: CPU (este formato no usa la GPU)");
    }

    if let Some(dir) = &o.salida {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("No se pudo crear la carpeta de salida: {e}");
            return 4;
        }
    }

    let ext = extension(&o.formato).to_string();
    let (mut ok, mut fallos) = (0, 0);
    for entrada in &o.entradas {
        if !entrada.is_file() {
            eprintln!("Saltando (no es un archivo): {}", entrada.display());
            fallos += 1;
            continue;
        }
        let salida = salida_unica(entrada, o.salida.as_deref(), &ext);
        println!("\n{}  ->  {}", entrada.display(), salida.display());

        let dvd = if es_dvd {
            let txt = sonda(&ffmpeg, entrada);
            Dvd {
                pal: o.pal,
                aspecto: o.aspecto,
                dims: parse_dims(&txt),
                dur: parse_duracion(&txt),
                tamano_gb: o.tamano_gb,
            }
        } else {
            Dvd::default()
        };
        if es_dvd {
            println!(
                "  DVD {} · video a {} kbps",
                if dvd.pal { "PAL 720x576" } else { "NTSC 720x480" },
                bitrate_dvd(o.calidad, &dvd)
            );
        }

        let plan_cpu = match plan(&o.formato, o.calidad, o.resolucion, o.codec, false, &dvd) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("  Error: {e}");
                fallos += 1;
                continue;
            }
        };
        let plan_gpu = if usar_gpu {
            plan(&o.formato, o.calidad, o.resolucion, o.codec, true, &dvd).ok()
        } else {
            None
        };

        let mut resultado = match &plan_gpu {
            Some(pg) => convertir(&ffmpeg, entrada, &salida, pg),
            None => convertir(&ffmpeg, entrada, &salida, &plan_cpu),
        };
        if resultado.is_err() && plan_gpu.is_some() {
            println!("  La GPU no pudo con este archivo, reintentando con CPU...");
            resultado = convertir(&ffmpeg, entrada, &salida, &plan_cpu);
        }
        match resultado {
            Ok(()) => ok += 1,
            Err(e) => {
                eprintln!("  Error: {e}");
                fallos += 1;
            }
        }
    }
    println!("\nResumen: {ok} convertido(s), {fallos} con error.");
    if fallos > 0 {
        1
    } else {
        0
    }
}
