<p align="center">
  <img src="assets/rusty-snip-banner.png" alt="RustySnip" width="100%">
</p>

# RustySnip

Capturas de pantalla locales para Windows 10/11 (x86_64), en Rust. Un clon
**funcional** de la Herramienta Recortes —con identidad visual propia— que vive
en la bandeja del sistema: congela la pantalla, recortas, y el resultado se
copia al portapapeles (y se guarda en disco si quieres).

Sin cuentas, sin telemetría y sin subir nada a internet. Todo se procesa en tu PC.

> **Estado: Hito 2 (editor) implementado.** La especificación completa está en
> [`docs/especificacion.md`](docs/especificacion.md). El OCR (Hito 3) y el
> vídeo/GIF (Hito 4) están reservados en la arquitectura, pero **todavía no
> están construidos**.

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

### Controles durante la selección

| Acción | Tecla / gesto |
|---|---|
| Cambiar de modo | `R` rectángulo · `L` forma libre · `V` ventana · `P` pantalla completa (o la barra flotante) |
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
6. Doble clic en el icono de la bandeja → Ajustes: cambia el atajo, el retraso
   (0–5 s), los interruptores de copiar/guardar, el modo por defecto y la carpeta.
   *Guardar ajustes* escribe `%APPDATA%\RustySnip\config.toml`.
7. Abrir RustySnip por segunda vez muestra un aviso de instancia ya en ejecución.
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
record_video  = "Ctrl+Shift+R"   # Hito 4: reservado, aún no se registra
ocr_region    = "Ctrl+Shift+T"   # Hito 3: reservado, aún no se registra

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

[video]                          # Hito 4
fps = 30
microphone = false
system_audio = false

[ui]
language = "es"                  # "es" | "en"
```

Si otro programa ya usa tu atajo, RustySnip conserva el anterior y te avisa en
Ajustes. Los registros (sin capturas ni textos) quedan en
`%APPDATA%\RustySnip\logs\` con rotación diaria.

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

Pendiente de decisión (sin licencia por ahora: repo de trabajo local).
