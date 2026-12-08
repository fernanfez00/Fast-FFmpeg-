# Convertidor Studio

Conversor de video y audio con interfaz gráfica moderna, escrito en Rust (egui) y con **FFmpeg** como motor.
Inspirado en HandBrake, Shutter Encoder y FFmpeg Batch AV Converter.

## Qué incluye
- **Cola de trabajos** con arrastrar y soltar (archivos o carpetas completas), progreso, velocidad, tiempo restante y reintento.
- **Ajustes por archivo**: pulsa ⚙ en un archivo de la cola para cambiar solo sus ajustes; sin selección editas los "ajustes por defecto" de los archivos nuevos. «Aplicar a todos los pendientes» copia los ajustes a toda la cola.
- **Presets**: 15 predefinidos (Universal 1080p, H.265 compacto, WhatsApp, 10 MB, WebM, AV1, remux, MP3, FLAC, DVD NTSC/PAL, GIF…) y guarda los tuyos.
- **Vídeo**: contenedor (MP4, MKV, WebM, MOV, AVI, TS, DVD, GIF), códec (H.264, H.265, AV1, VP9, MPEG-4, MPEG-2, ProRes o copiar), calidad constante / bitrate / **tamaño objetivo**, velocidad↔compresión, 10 bits.
- **Aceleración por GPU** automática: NVIDIA NVENC (+ decodificación NVDEC), AMD AMF e Intel QuickSync. Si la GPU falla con un archivo, reintenta solo con CPU.
- **Imagen**: resolución (alto fijo sin ampliar o ancho×alto), algoritmo de escala, FPS, velocidad, recorte de bordes, rotación/volteo, desentrelazar, reducir ruido, nitidez, brillo/contraste/saturación, **cortar fragmento** (inicio/fin).
- **Audio**: códec (AAC, AC-3, MP3, Opus, Vorbis, FLAC, PCM, copiar, sin audio), bitrate, canales, frecuencia, ganancia, normalización EBU R128, todas las pistas.
- **Subtítulos**: copiar pistas o incrustar un .srt/.ass; eliminar metadatos.
- **DVD-Video (.mpg)**: NTSC/PAL, 16:9 / 4:3 / automático (con barras, sin deformar) y tamaño para DVD-5 / DVD-9.
- **Avanzado**: argumentos extra de FFmpeg (antes y después de la entrada) y vista previa del comando generado.
- **Salida**: carpeta, plantilla de nombre (`{name}`, `{codec}`, `{res}`), qué hacer si existe, trabajos en paralelo, acción al terminar (abrir carpeta / apagar), tamaño de la interfaz.

Los ajustes se guardan solos en `%APPDATA%\ConvertidorStudio\config.json`.

## Compilar en GitHub
1. Sube este proyecto a un repositorio.
2. En **Actions** se compila solo (Windows, y opcionalmente Linux y macOS).
3. Descarga en **Artifacts** una de las dos versiones de Windows:
   - `convertidor-studio-windows.zip`: trae `convertidor-studio.exe`, el programa de consola `convertidor.exe` y `ffmpeg.exe` (lista para usar).
   - `convertidor-studio-windows-sin-ffmpeg.zip`: solo los programas, sin FFmpeg. Elige tu propio FFmpeg en la pestaña **Salida → FFmpeg → Examinar…** (o déjalo junto al .exe, o en el PATH).
4. Para publicar un Release: `git tag v0.2.0 && git push --tags`.

## Compilar en local
```
cargo build --release
```
Necesitas FFmpeg junto al programa o en el PATH (el zip de Windows ya lo incluye). En Linux hacen falta `libgtk-3-dev` y `pkg-config`.

## Consejos de rendimiento (Ryzen 5 1600 + GTX 1650 Super)
- H.264 / H.265 en MP4, MKV o MOV usan la GPU (varias veces más rápido que la CPU).
- AV1 y VP9 van por CPU y son lentos en un Ryzen 5 1600; para rapidez prefiere H.264/H.265.
- La 1650 Super no tiene codificador AV1 por hardware.
- Con GPU conviene 1–2 trabajos a la vez; con CPU, 1.

## Línea de comandos
`convertidor.exe` es una versión sin ventana: `convertidor -f mp4 -q alta video.mkv` (usa `--ayuda`).
`convertidor-studio --selftest archivo.mp4` ejecuta una batería de pruebas de todos los presets.
