# Convertidor de video (Rust)

Convertidor de video y audio por línea de comandos escrito en Rust. Usa FFmpeg como motor.

## Formatos de salida
`mp4`, `mkv`, `webm`, `avi`, `mov`, `mpg` (DVD), `gif`, `mp3`, `m4a`, `wav`, `flac`, `ogg`

## Uso
```
convertidor video.mkv                          # a mp4, calidad media
convertidor -f webm -q alta -r 720 clip.mp4    # a webm, alta calidad, 720p
convertidor -f mp3 pelicula.mp4 -o C:\Musica   # extraer audio
convertidor                                    # modo interactivo (doble clic en Windows)
```

Opciones: `-f` formato, `-q` calidad (baja/media/alta), `-c` códec (h264/h265),
`-r` alto en píxeles, `-o` carpeta de salida, `--cpu` fuerza CPU, `--ffmpeg` ruta a ffmpeg.

## DVD (`-f mpg`)
Genera MPEG-2 + AC-3 estéreo 48 kHz, compatible con DVD-Video (listo para autorizar con DVDStyler, etc.).
- `--norma ntsc|pal`: 720x480 a 29.97 fps (por defecto) o 720x576 a 25 fps.
- `--aspecto auto|16:9|4:3`: el modo auto elige según el video; nunca deforma la imagen (añade barras negras).
- `--tamano <GB>`: calcula el bitrate para que el video llene ese tamaño (4.4 para DVD-5, 7.9 para DVD-9).
  Pensado para una película por disco. Sin esta opción usa la calidad (baja 3500, media 5000, alta 7000 kbps).
- Solo usa la primera pista de audio y no incluye subtítulos.

Ejemplo: `convertidor -f mpg --tamano 4.4 pelicula.mkv`

## Optimización de hardware (Ryzen 5 1600 + GTX 1650 Super)
- **mp4 / mkv / mov**: usa la GPU (NVENC + decodificación NVDEC). Es varias veces más rápido
  que la CPU y deja libre el Ryzen. Si la GPU falla con un archivo, reintenta solo con CPU.
- **H.265**: `-c h265` da archivos más chicos (la 1650 Super lo soporta). H.264 es más compatible.
- **webm (VP9)**: va por CPU con `row-mt`, tiles y todos los hilos disponibles. Es lento en un
  Ryzen 5 1600; para rapidez usa mp4 o calidad `baja`.
- **gif / audio**: CPU. El GIF usa paleta optimizada para mejor calidad.
- La 1650 Super no tiene codificador AV1, por eso no se incluye.

El programa busca `ffmpeg` junto al ejecutable y luego en el PATH.
El .zip de Windows ya incluye `ffmpeg.exe`.

## Compilar en GitHub
1. Sube este proyecto a un repositorio.
2. En la pestaña **Actions** se compila solo (Windows, Linux y macOS).
3. Descarga el resultado en **Artifacts** al terminar el workflow.
4. Para crear un Release: `git tag v0.1.0 && git push --tags`.

## Compilar en local
```
cargo build --release
```
