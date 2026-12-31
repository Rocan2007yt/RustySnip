<p align="center">
  <img src="assets/rusty-snip-banner.png" alt="RustySnip" width="100%">
</p>

# RustySnip

Capturas de pantalla locales para Windows 10/11, macOS y Linux (x86_64), en Rust. Un clon
**funcional** de la Herramienta Recortes —con identidad visual propia— que vive
en la bandeja del sistema: congela la pantalla, recortas, y el resultado se
copia al portapapeles (y se guarda en disco si quieres).

Sin cuentas, sin telemetría y sin subir nada a internet. Todo se procesa en tu PC.

> **Versión: 0.3.1** (captura, editor, OCR/extras, vídeo/GIF y
> distribución local en Windows, macOS y Linux).
> La publicación oficial y sus fuentes se identifican en
> [GitHub Releases](https://github.com/Rocan2007yt/RustySnip/releases).
> Los artefactos de validación de CI no son releases oficiales por sí mismos.
> La especificación completa está en [`docs/especificacion.md`](docs/especificacion.md).
> La compilación utiliza exclusivamente **Validate installers**. La publicación
> oficial requiere pruebas completas, auditoría de licencias/fuentes y aprobación.
> Consulta [el proceso de release](docs/RELEASE_WORKFLOW.md).

## Qué hace esta versión

- **Bandeja del sistema** con menú *Nueva captura / Ajustes / Salir* e instancia única.
- **Atajo global `Ctrl+Shift+S`** configurable desde Ajustes.
  (`Win+Shift+S` lo reserva Windows; no se intenta sustituir.)
- **Overlay con la pantalla congelada**: la foto se toma *antes* de mostrar la
  selección, así el overlay nunca sale en la imagen y puedes capturar menús
  desplegables (con el retraso tienes tiempo de abrirlos).
- **4 modos**: rectángulo, forma libre (PNG con transparencia fuera del
  contorno), ventana y pantalla completa (monitor actual o escritorio virtual).
- **Multimonitor** con coordenadas negativas y DPI distinto por monitor.
- **Cancelar con `Esc` o clic derecho**: no crea archivo ni toca el portapapeles.
- **Copiado automático** al portapapeles y **guardado automático opcional** en
  `Imágenes\Capturas de pantalla`, sin sobrescribir nunca (sufijos `_2`, `_3`…).
- **Retraso de captura** de 0 a 5 segundos.
- **Ajustes persistentes** en `%APPDATA%\RustySnip\config.toml`.
- Interfaz en español, preparada para inglés (`ui.language = "en"`).
- Icono propio oscuro glossy con rayo naranja (pack de `assets/`); el icono de
  bandeja cambia a blanco sobre tema oscuro de Windows.
- **Editor tras cada captura** (desactivable en Ajustes): la captura ya va
  copiada y guardada; el editor añade anotaciones **no destructivas** —
  lápiz, resaltador semitransparente, línea, flecha, rectángulo, elipse,
  texto, emojis, pixelar y tachar zonas sensibles — con deshacer/rehacer,
  borrador por anotación, recorte posterior y zoom (`Ctrl`+rueda), más
  desplazamiento con la herramienta *Mover vista* o `Espacio`+arrastre.
  Al copiar o guardar se queman las anotaciones a resolución nativa:
  lo que ves es lo que exportas. Cerrar el editor no borra el archivo
  automático ya creado.
- **OCR local** (`Windows.Media.Ocr`, sin internet): botón *Acciones de
  texto* en el editor, atajo `Ctrl+Shift+T` o menú de bandeja *OCR de una
  zona*. Muestra líneas/palabras sobre la imagen; puedes seleccionar
  palabras con clic y copiar la selección, copiar todo el texto o copiar
  como tabla (tabulaciones). *Tachar correos y teléfonos* añade rectángulos
  opacos sobre los emails/teléfonos detectados (se pueden deshacer).
- **Pipeta de color** en el overlay (tecla `C` o botón *Color*): al pasar el
  cursor muestra HEX/RGB/HSL del píxel congelado; al clicar copia el HEX.
- **Marcado rápido** (tecla `M` o botón *Marcar rápido*, solo rectángulo):
  tras arrastrar el rectángulo puedes dibujar trazos sobre él y confirmar
  con `Enter` (o el botón *Confirmar marcado*); `Esc` sale del marcado.
- **Historial de recientes opcional** (Ajustes): guarda las últimas 50
  capturas en `%APPDATA%\RustySnip\` y las lista con miniaturas en Ajustes
  para reabrirlas en el editor.
- **Grabación de vídeo** (`Ctrl+Shift+R` o menú *Grabar vídeo…*): elige una
  región (rectángulo/ventana/pantalla) y se graba en MP4 H.264 + AAC con
  Windows Graphics Capture. Barra de control flotante —excluida de la propia
  grabación— con pausar/reanudar (el reloj excluye las pausas), detener,
  descartar, temporizador, micrófono y audio del sistema (WASAPI, mezclados
  a 48 kHz). Tras detener se abre una **vista previa** (miniatura, reproducir,
  guardar como, copiar ruta, abrir carpeta, descartar) desde la que puedes
  **exportar un GIF de los primeros 30 segundos** (12 fps, máx. 640 px).
- **Inicio con Windows opcional** (Ajustes; clave `HKCU\...\Run`, sin admin).

## Capturas

![Editor de RustySnip con una anotación](docs/capturas/editor.png)

*Editor tras una captura: herramientas (lápiz, formas, texto, pixelar…),
trazo naranja sobre la imagen congelada y estado de copiado/guardado.
Captura real de la app en Windows 11.*

### Controles durante la selección

| Acción | Tecla / gesto |
|---|---|
| Cambiar de modo | `R` rectángulo · `L` forma libre · `V` ventana · `P` pantalla completa · `C` pipeta de color (o la barra flotante) |
| Marcar rápido | `M` activa/desactiva; tras el rectángulo dibuja trazos y `Enter` confirma (`Esc` sale del marcado) |
| Selección cuadrada | `Mayús` mientras arrastras |
| Mover/ajustar con teclado | Flechas mueven · `Mayús`+flechas cambian el tamaño · `Enter` confirma |
| Cancelar | `Esc` o clic derecho |
| Confirmar | Soltar el clic (rectángulo/forma libre) o clic (ventana/pantalla) |

### Controles del editor

| Acción | Gesto |
|---|---|
| Dibujar / colocar | Arrastrar (formas, pixelar, tachar, recortar) o clic (texto, emoji) |
| Copiar con anotaciones | Botón *Copiar* o `Ctrl+C` |
| Guardar (`Ctrl+S`) | Sobrescribe el archivo automático de esta captura, ya anotado |
| Guardar como | Diálogo PNG/JPG/BMP (el JPG compone el fondo sobre blanco) |
| Deshacer / Rehacer | `Ctrl+Z` · `Ctrl+Shift+Z` o `Ctrl+Y` |
| Zoom | `Ctrl`+rueda del ratón (sobre el cursor) o botón *Encajar* |
| Desplazar vista | Herramienta *Mover vista* o `Espacio`+arrastre |
| Cerrar editor | Botón *Cerrar editor*, `Esc` o la `X` (vuelve a la bandeja) |
| OCR | Botón *Acciones de texto*: reconocer, clicar palabras para seleccionar y copiar todo/selección/tabla o tachar correos/teléfonos |

## Cómo probarlo

Requisitos: Windows 10/11 x64 y Rust estable con toolchain MSVC.

```powershell
cargo run --release
```

Qué deberías ver:

1. No aparece ninguna ventana: RustySnip se queda en la bandeja (icono de
   tijeras junto al reloj; si no lo ves, pulsa `^` para mostrar los iconos ocultos).
2. Pulsa `Ctrl+Shift+S` (o clic izquierdo en el icono de la bandeja): la pantalla
   se oscurece unos instantes y aparece la barra de modos arriba en el monitor principal.
3. Arrastra un rectángulo: verás el marco naranja y la etiqueta con el tamaño en
   píxeles (p. ej. `1280 × 720`). Al soltar, la captura se copia al portapapeles,
   se guarda en `Imágenes\Capturas de pantalla` como
   `RustySnip_2026-12-15_13-51-07.png` y se abre el editor encima.
4. En el editor añade anotaciones (flecha, texto, pixelado…) y pulsa *Copiar*
   o *Guardar* para aplicarlas; cierra el editor con `Esc` y pega con
   `Ctrl+V` en Paint, Word, Discord o el navegador. (Si no quieres el editor,
   desmarca *Abrir el editor después de capturar* en Ajustes.)
5. Repite probando `L` (forma libre), `V` (ventana) y `P` (pantalla completa).
   Con `Esc` no debe pasar nada: ni archivo nuevo ni cambio en el portapapeles.
6. **OCR:** captura un párrafo (o una tabla) y pulsa *Acciones de texto* en el
   editor: verás las palabras recuadradas y el texto reconocido. Clica alguna
   palabra y pulsa *Copiar selección*, o *Copiar todo*/*Copiar como tabla* y
   pega con `Ctrl+V` en el Bloc de notas. Prueba también *Tachar correos y
   teléfonos* sobre un texto con un email. Atajo directo: `Ctrl+Shift+T`.
7. **Pipeta y marcado rápido:** con el overlay abierto pulsa `C` y pasa el
   cursor sobre algo de color (verás HEX/RGB/HSL; clic copia el HEX). Pulsa
   `M`, arrastra un rectángulo y dibuja encima; `Enter` confirma la captura
   ya marcada.
8. **Vídeo:** `Ctrl+Shift+R` (o *Grabar vídeo…* en la bandeja) → arrastra la
   región → la barra de control muestra el tiempo y los frames. Pausa unos
   segundos y reanuda si quieres probar que el reloj no avanza en pausa;
   activa *Audio del sistema* (y *Micrófono* si quieres) antes o durante.
   *Detener* abre la vista previa: *Reproducir* comprueba el MP4 en tu
   reproductor, y *Exportar GIF (30 s)* genera el GIF junto al vídeo.
   `Esc` durante la grabación detiene y descarta.
9. Doble clic en el icono de la bandeja → Ajustes: cambia los atajos (captura,
   OCR y grabación), el retraso (0–5 s), los interruptores de
   copiar/guardar/abrir editor/historial, los fps y el audio por defecto, el
   modo y las carpetas. Si activas el historial, verás las *Recientes* con
   miniaturas al final de Ajustes. *Guardar ajustes* escribe
   `%APPDATA%\RustySnip\config.toml`.
10. Abrir RustySnip por segunda vez muestra un aviso de instancia ya en ejecución.
   Para salir, usa *Salir* en el menú de la bandeja.

Comprobaciones de desarrollo:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

## Configuración (`config.toml`)

```toml
[hotkeys]
capture_image = "Ctrl+Shift+S"
record_video  = "Ctrl+Shift+R"   # grabación de vídeo
ocr_region    = "Ctrl+Shift+T"   # OCR directo de una zona

[capture]
delay_seconds = 0
copy_to_clipboard = true
auto_save = true
open_editor = true               # abrir el editor tras capturar
include_cursor = false
default_mode = "rectangle"
fullscreen_scope = "current_monitor"

[storage]
image_format = "png"
# image_dir = "D:\\Capturas"

[video]
fps = 30                       # 15 | 30 | 60
microphone = false
system_audio = false

[ui]
language = "es"                  # "es" | "en"
```

Si otro programa ya usa tu atajo, RustySnip conserva el anterior y te avisa en
Ajustes. Los registros (sin capturas ni textos) quedan en
`%APPDATA%\RustySnip\logs\` con rotación diaria.

## Distribución

Generar los paquetes de Windows (ZIP portable + Setup.exe con NSIS + checksums):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

Salida en `dist\` (no versionada):

- `RustySnip-<versión>-portable.zip` — `rustysnip.exe` y avisos de licencia, sin instalar.
- `RustySnip-<versión>-windows-x64-Setup.exe` — instalador NSIS por usuario
  (sin administrador): doble clic, accesos directos y entrada en
  *Aplicaciones*; inicio con Windows opcional. GitHub Actions usa
  NSIS 3.13 fijado y verificado por SHA-256, compresión zlib.
- `SHA256SUMS.txt` — hashes SHA-256 de los artefactos.

**Actualización desde v0.3.0:** el instalador anterior usaba Inno Setup.
  El nuevo detecta esa instalación y no la sobrescribe ni ejecuta su
  desinstalador automáticamente. Cierra RustySnip, guarda una copia de
  cualquier archivo personal que hayas puesto en la carpeta de instalación,
  y desinstala tú la versión anterior desde *Aplicaciones instaladas* de
  Windows. Después ejecuta el Setup.exe nuevo. Los ajustes guardados en
  `%APPDATA%\RustySnip` y las capturas/grabaciones fuera de la carpeta de
  instalación se conservan; el nuevo desinstalador no borra esos datos.
  El ZIP portable no requiere desinstalar nada ni toca el registro.
  Los scripts PowerShell históricos no son el instalador oficial.

**macOS y Linux:** GitHub Actions (`Validate installers`) produce:

- `RustySnip-<versión>-macos-x64.dmg` y `RustySnip-<versión>-macos-arm64.dmg`
  — imágenes nativas Intel y Apple Silicon (firma ad-hoc, sin notarizar:
  puede requerir *Abrir* desde Finder). Arrastra la app a *Aplicaciones* y
  concede el permiso de **grabación de pantalla** en
  *Ajustes del Sistema → Privacidad y seguridad*.
- `RustySnip-<versión>-linux-x64.deb` — paquete nativo Debian/Ubuntu,
  con dependencias de teclado, bandeja, GL/EGL, OCR y captura declaradas.
- `RustySnip-<versión>-linux-x64.AppImage` — fichero autoportable para distros
  compatibles (glibc ≥ 2.39, p. ej. Ubuntu 24.04+; necesita FUSE o
  `--appimage-extract-and-run` y una pila gráfica compatible).

Los nombres de los artefactos temporales de CI pueden llevar el sufijo
`validation`; sus ficheros internos usan los nombres versionados indicados
arriba. Solo se publican los seis formatos verificados y sus correspondientes
fuentes tras completar la auditoría de licencias.

En macOS/Linux el alcance es captura + editor + OCR + vídeo/GIF + audio
(micrófono; el audio del sistema en macOS no está disponible por API
pública): el vídeo usa otro encoder (ffmpeg), el OCR Tesseract del sistema
o empaquetado (si falta, la app avisa y sigue).

**Publicación oficial:** sigue [el proceso de release](docs/RELEASE_WORKFLOW.md).
La firma de macOS es ad-hoc y el binario de Windows no está firmado;
los sistemas pueden mostrar avisos antes de abrirlos. No se contratan
certificados ni se cambia la licencia del código.

## Limitaciones conocidas

- **Escritorio seguro de UAC y pantalla de bloqueo**: no se pueden capturar.
- **Juegos a pantalla completa exclusiva**: pueden salir en negro o impedir el
  overlay; el modo ventana sin bordes funciona mejor.
- **Contenido con DRM** (vídeo protegido): puede aparecer en negro.
- **HDR activado**: los colores pueden verse lavados según el backend de captura.
- **Ventanas de procesos elevados** (ejecutados como administrador si RustySnip
  no lo está): la captura puede fallar o salir en negro. No se pide administrador.
- **Arrastre entre monitores**: la selección rectangular se dibuja dentro de un
  monitor (un viewport por monitor). El recorte en sí sí cruza monitores sin
  problema (p. ej. con pantalla completa en modo escritorio virtual), pero un
  arrastre a mano no continúa al monitor vecino; usa el teclado o cambia de monitor.
- **Borde de selección**: el código lo dibuja en cada frame, pero en capturas
  DXGI sintéticas no siempre se aprecia; si al arrastrar con el ratón real no
  lo ves, dímelo (la captura en sí es correcta: el oscurecimiento y el
  resultado al soltar funcionan).
- **macOS**: sin notarizar (Gatekeeper avisará la primera vez) y requiere el
  permiso de grabación de pantalla de macOS. El audio del sistema no está
  disponible por API pública en macOS (el micrófono sí).
- **Linux**: la captura en Wayland depende del compositor/portal (en algunos
  entornos con `xcap`/PipeWire puede fallar con aviso claro; en X11/XWayland
  funciona). La bandeja en GNOME puede requerir la extensión AppIndicator.
  En Linux los ajustes se muestran al iniciar y ofrecen botones para captura,
  OCR, vídeo y salir; cuando no hay bandeja o se detecta Wayland se vuelven
  a mostrar al acabar cada captura.
  Los binarios Linux están compilados contra glibc ≥ 2.39 (Ubuntu 24.04+).
- **Barra de modos**: se muestra en el monitor principal; en el resto de monitores
  puedes cambiar de modo con las teclas `R`/`L`/`V`/`P`.
- **Forma libre (visual)**: durante el dibujo la zona interior se ve oscurecida
  como el resto; el PNG final sí es correcto (transparente fuera del contorno).
- **Portapapeles**: se usa el formato estándar de Windows (`CF_DIB`). Si alguna
  aplicación concreta no aceptara el pegado, dímelo y se añade el formato PNG.
- **Firma de código**: el binario no está firmado; SmartScreen puede avisar la
  primera vez. Es lo habitual en herramientas locales sin certificado.
- **Editor — emojis a color**: la vista previa puede mostrar el emoji a color,
  pero al exportar se dibuja la silueta monocroma de la fuente de emoji de
  Windows (la ruta de rasterizado no compone glifos de color).
- **Editor — texto**: se dibuja con la fuente del sistema (Segoe UI/Arial de
  `C:\Windows\Fonts`); si no existiera ninguna, el texto no se quema al exportar.
- **Editor — recortar**: al recortar después de anotar, las anotaciones se
  desplazan con la imagen pero el historial de deshacer se limpia.
- **Editor — difuminado**: hay pixelado y tachado opaco; el difuminado suave
  (blur) queda para una iteración posterior.
- **OCR**: depende del paquete de idioma OCR de Windows para tu idioma; si no
  está instalado, la app avisa y sigue funcionando sin OCR (instálalo en
  Configuración → Hora e idioma → Idiomas). La detección de tablas es simple
  (palabras por línea unidas con tabulaciones).
- **Marcado rápido**: solo está disponible en modo rectángulo.
- **Historial**: desactivado por defecto; si lo activas guarda copias locales
  en `%APPDATA%\RustySnip\history\` (máx. 50 referencias en `history.toml`).
- **Vídeo — región**: la grabación se recorta al monitor elegido (una región
  que cruce varios monitores se limita al que tenga mayor solape) y a
  dimensiones pares (H.264).
- **Vídeo — barra de control**: se excluye de la captura con
  `WDA_EXCLUDEFROMCAPTURE` (Windows 10 2004+); en sistemas anteriores o si
  Windows lo rechaza, la barra podría salir en el vídeo cuando se solape.
- **Vídeo/GIF**: con las fuentes apagadas se conserva silencio para poder activarlas durante la grabación; el GIF es de los primeros
  30 s, a 12 fps y máximo 640 px de ancho. Los juegos a pantalla completa
  exclusiva pueden grabarse en negro (misma limitación que en captura fija).

## Arquitectura en una frase

`eframe` (viewports por monitor, siempre encima y transparentes) + `xcap` para
congelar la foto + `global-hotkey` + `tray-icon` + `arboard`, con toda la
geometría en píxeles físicos separada de los puntos lógicos de egui
(`src/geometry.rs`, con tests de monitores negativos y DPI mixto). El editor
guarda anotaciones vectoriales (`src/annotations.rs`) rasterizadas por el
mismo código que pinta la vista previa —salvo el texto, con `ab_glyph`—, así
que exportar es repetir el dibujo a resolución nativa.
El detalle técnico y los hitos restantes están en
[`docs/especificacion.md`](docs/especificacion.md).

## Nota para el repositorio en GitHub

La *social preview* no se puede subir por commit: hay que hacerlo a mano en
**Settings → General → Social preview** del repo, con el fichero
`rusty-snip-github-social.png` (1280×640) de la raíz de este proyecto.

## Licencia

El código fuente original de RustySnip conserva la [licencia MIT](LICENSE).
Los binarios combinados de Linux y macOS enlazan FFmpeg con x264.
La distribución combinada de Linux es GPLv3 (solo versión 3, por la
biblioteca de bandeja libayatana-indicator); la de macOS es GPLv3 o posterior.
Se conservan las licencias individuales de terceros. Windows usa las API multimedia/OCR del sistema y no enlaza
esta compilación Unix de FFmpeg. Consulta
[el aviso de distribución](docs/DISTRIBUTION_NOTICE.md) y las fuentes de la
[release v0.3.1](https://github.com/Rocan2007yt/RustySnip/releases/tag/v0.3.1).
