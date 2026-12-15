# Especificación: clon funcional de Herramienta Recortes en Rust

**Nombre provisional:** RustySnip  
**Plataforma inicial:** Windows 10/11 x86_64  
**Lenguaje:** Rust estable, toolchain MSVC  
**Objetivo:** crear una aplicación nativa, rápida y local que reproduzca el funcionamiento principal de la Herramienta Recortes de Windows, con identidad visual propia.

> Es un clon **funcional**, no una copia de marca: no se usarán el nombre, icono, textos ni recursos gráficos de Microsoft.

---

## 1. Resumen del producto

RustySnip vivirá en la bandeja del sistema. Al pulsar un atajo global:

1. Congelará una imagen del escritorio.
2. Mostrará un overlay a pantalla completa ligeramente oscurecido.
3. Permitirá elegir rectángulo, forma libre, ventana o pantalla completa.
4. Copiará el resultado al portapapeles.
5. Lo guardará automáticamente si esa opción está activada.
6. Abrirá un editor para anotar, recortar, extraer texto, copiar, guardar o compartir.

También podrá grabar una región de la pantalla en MP4, con micrófono y audio del sistema opcionales, y exportar los primeros 30 segundos como GIF.

Todo el procesamiento será local. Sin cuentas, sin telemetría y sin subir capturas a internet.

---

## 2. Alcance

### 2.1 MVP obligatorio

- Aplicación residente en la bandeja del sistema.
- Instancia única: abrirla otra vez activa la instancia existente.
- Atajos globales configurables.
- Captura rectangular.
- Captura de forma libre con transparencia fuera del contorno.
- Captura de una ventana concreta.
- Captura de pantalla completa / monitor actual.
- Soporte multimonitor, incluidos monitores con coordenadas negativas.
- Soporte correcto de escalado DPI distinto por monitor.
- Overlay con la pantalla congelada y zona seleccionada sin oscurecer.
- Cancelar con `Esc` o clic derecho.
- Copiar automáticamente al portapapeles.
- Guardado automático opcional en PNG.
- Editor básico:
  - lápiz;
  - resaltador;
  - borrador de anotaciones;
  - formas;
  - deshacer / rehacer;
  - recorte posterior;
  - copiar;
  - guardar como PNG/JPG/BMP.
- Retraso de captura de 0 a 5 segundos.
- Ajustes persistentes.
- Interfaz en español, preparada para inglés.

### 2.2 Versión completa

- Grabación de vídeo de una región en MP4.
- Pausa y reanudación de la grabación.
- Micrófono y audio del sistema independientes.
- Exportación a GIF de hasta 30 segundos.
- OCR local con `Windows.Media.Ocr`.
- Copiar texto seleccionado, todo el texto o datos como tabla.
- Redacción rápida de correos y teléfonos detectados.
- Marcado rápido antes de confirmar la captura.
- Selector de color HEX/RGB/HSL desde la pantalla congelada.
- Texto y emojis/stickers en el editor.
- Difuminado/pixelado de zonas sensibles.
- Historial local opcional de capturas recientes.
- Inicio con Windows opcional.
- Instalador y versión portable.

### 2.3 Fuera de alcance inicial

- Funciones exclusivas de Copilot+ PC basadas en IA.
- Búsqueda visual en Bing o cualquier subida automática a internet.
- Edición avanzada de vídeo.
- Sincronización en la nube.
- macOS y Linux. La arquitectura dejará una capa de plataforma, pero la primera versión será Windows-only.
- Sustituir por la fuerza `Win + Mayús + S`: es un atajo reservado por Windows. Se intentará registrar solo si el usuario lo elige y, si Windows lo rechaza, se mostrará el conflicto. No se usará un hook global de teclado de bajo nivel en la v1.

---

## 3. Experiencia de usuario

### 3.1 Atajos por defecto

| Acción | Atajo propuesto |
|---|---|
| Nueva captura de imagen | `Ctrl + Mayús + S` |
| Nueva grabación | `Ctrl + Mayús + R` |
| OCR directo de una zona | `Ctrl + Mayús + T` |
| Cancelar selección/grabación | `Esc` |
| Confirmar selección con teclado | `Enter` |
| Copiar en el editor | `Ctrl + C` |
| Guardar en el editor | `Ctrl + S` |
| Deshacer | `Ctrl + Z` |
| Rehacer | `Ctrl + Y` o `Ctrl + Mayús + Z` |

Los atajos se podrán cambiar desde Ajustes con un grabador de combinaciones. Si otro programa ya usa la combinación, la app lo indicará y conservará el atajo anterior.

### 3.2 Flujo de captura de imagen

```text
Bandeja / atajo global
        │
        ▼
¿Hay retraso? ── sí ──► cuenta atrás discreta ──► capturar escritorio
        │ no                                      │
        └─────────────────────────────────────────┘
                                                  ▼
                                  congelar todos los monitores
                                                  ▼
                                  mostrar overlay de selección
                                                  ▼
                    rectángulo / forma libre / ventana / pantalla
                                                  ▼
                                  recortar la imagen congelada
                                                  ▼
                         portapapeles + guardado automático
                                                  ▼
                                           abrir editor
```

La captura se tomará **antes** de mostrar el overlay. Así:

- el overlay nunca aparecerá en la imagen;
- los menús y tooltips seguirán visibles en la imagen congelada aunque se cierren al pulsar el atajo;
- la selección será instantánea y no dependerá de volver a capturar al soltar el ratón.

### 3.3 Overlay de selección

- Una ventana sin bordes, siempre encima, cubriendo el escritorio virtual completo o una ventana por monitor si el spike técnico demuestra que es más fiable.
- Fondo: imagen congelada oscurecida aproximadamente un 35 %.
- La zona seleccionada se mostrará con brillo normal.
- Borde de selección de 1-2 px con el color de acento de RustySnip.
- Barra flotante superior centrada con:
  - Rectángulo;
  - Forma libre;
  - Ventana;
  - Pantalla completa;
  - Marcado rápido, en la versión completa;
  - Cancelar.
- Etiqueta junto a la selección con el tamaño en píxeles físicos, por ejemplo `1280 × 720`.
- Cursor en cruz durante la selección.
- `Esc` o clic derecho cancela sin tocar portapapeles ni crear archivos.
- Selección mínima de 2 × 2 px; un clic accidental no genera captura.
- Con `Mayús` durante el arrastre rectangular, la selección será cuadrada.
- Las flechas moverán el cursor/selección y `Mayús + flechas` ajustarán el tamaño cuando se use el teclado.

### 3.4 Modos

#### Rectángulo

Arrastrar desde una esquina hasta la opuesta. Debe funcionar arrastrando en cualquier dirección y cruzando de un monitor a otro.

#### Forma libre

Dibujar un polígono cerrado alrededor del objeto. El resultado será el rectángulo envolvente del polígono, con píxeles transparentes fuera del contorno. Al guardar como JPG, la transparencia se compondrá sobre blanco o el color configurado.

#### Ventana

Al pasar el ratón, se resaltará la ventana superior visible bajo el cursor usando sus límites reales de DWM, no solo el rectángulo Win32. Se excluirán:

- ventanas propias de RustySnip;
- ventanas minimizadas;
- ventanas ocultas o *cloaked*;
- ventanas sin título que sean overlays del sistema, salvo que sean capturables y útiles;
- el escritorio, que se tratará como pantalla completa.

Un clic captura esa ventana desde la imagen congelada. Si la ventana se mueve entre la congelación y el clic, se usará la imagen congelada para mantener coherencia visual.

#### Pantalla completa

Captura el monitor donde está el cursor. En Ajustes se podrá elegir entre monitor actual o escritorio virtual completo.

### 3.5 Editor

Ventana normal redimensionable, con la captura centrada y zoom ajustado a la ventana. Debe permitir zoom con `Ctrl + rueda` y desplazamiento cuando la imagen no quepa.

Barra de herramientas:

- Nuevo recorte.
- Lápiz: color y grosor.
- Resaltador semitransparente: color y grosor.
- Formas: línea, flecha, rectángulo y elipse.
- Texto.
- Emoji/sticker.
- Borrador de anotaciones.
- Difuminar/pixelar zona.
- Recortar imagen.
- Acciones de texto (OCR).
- Deshacer / rehacer.
- Copiar.
- Guardar / Guardar como.
- Abrir carpeta.
- Compartir, en una fase posterior.

Las anotaciones serán **no destructivas**: se guardarán como objetos vectoriales sobre la imagen original y solo se rasterizarán al copiar/exportar. Cerrar el editor sin guardar no debe borrar el archivo automático ya creado.

### 3.6 Grabación de vídeo

1. `Ctrl + Mayús + R` o menú de bandeja → Grabar.
2. Overlay rectangular para elegir la región.
3. Barra flotante con:
   - iniciar/pausar/reanudar;
   - detener;
   - descartar;
   - temporizador;
   - micrófono sí/no;
   - audio del sistema sí/no.
4. La barra no debe aparecer en el vídeo. Se usará `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` cuando esté disponible; si no, se colocará fuera de la región grabada.
5. Al detener, se guarda MP4 H.264 + AAC y se abre una vista previa con:
   - reproducir;
   - guardar como;
   - copiar archivo;
   - abrir carpeta;
   - exportar GIF;
   - descartar.

Valores por defecto: 30 fps, resolución nativa de la región, dimensiones pares para H.264, bitrate automático según resolución/fps. Opciones: 15, 30 o 60 fps.

### 3.7 OCR y redacción

- Botón **Acciones de texto** en el editor y atajo directo de OCR.
- OCR local mediante `Windows.Media.Ocr`, usando los idiomas instalados del usuario.
- Mostrar líneas y palabras detectadas con rectángulos seleccionables sobre la imagen.
- Acciones:
  - copiar selección;
  - copiar todo el texto;
  - copiar como tabla cuando se detecten filas/columnas;
  - redacción rápida.
- La redacción rápida buscará correos electrónicos y teléfonos con expresiones regulares y añadirá rectángulos opacos como anotaciones. El usuario podrá deshacerlos antes de exportar.
- Si no hay paquete OCR para el idioma, se mostrará un mensaje claro y la app seguirá funcionando.

---

## 4. Arquitectura técnica

### 4.1 Decisiones principales

| Área | Elección | Motivo |
|---|---|---|
| GUI | `egui` + `eframe` | Ya se usa en otros proyectos Rust de Nacor; rápido para overlay y editor. |
| Captura fija MVP | `xcap` | Captura monitores y ventanas en Windows con una API sencilla. |
| Captura de vídeo | `windows-capture` | Envuelve Windows Graphics Capture e incluye codificador de vídeo. |
| APIs Windows | crate `windows` | DWM, OCR, carpetas conocidas, afinidad de captura, notificaciones y Win32. |
| Atajos globales | `global-hotkey` | Registro de atajos del sistema sin hooks invasivos. |
| Bandeja | `tray-icon` | Icono y menú nativos. |
| Portapapeles | `arboard` + formato PNG propio si hace falta | Imagen `CF_DIB`/`CF_BITMAP` y compatibilidad con apps que esperan PNG. |
| Imagen | `image` | PNG/JPG/BMP, recortes y composición. |
| Rasterizado de anotaciones | `tiny-skia` | Trazos y formas con antialiasing al exportar. |
| Texto en imagen | `ab_glyph` | Renderizado de texto con una fuente incluida o del sistema. |
| Diálogos de archivo | `rfd` | Guardar como / abrir imagen nativos. |
| Configuración | `serde` + TOML | Archivo legible y editable. |
| Errores | `thiserror` + `anyhow` en bordes | Errores de dominio claros sin `unwrap()` en producción. |
| Logs | `tracing` + archivo rotado | Diagnóstico sin enviar datos fuera. |

No se fijarán versiones a ciegas en esta especificación: al implementar, se usarán las últimas versiones estables compatibles entre sí y quedarán fijadas en `Cargo.lock`.

### 4.2 Spike técnico previo obligatorio

Antes de construir todo, validar en un prototipo pequeño:

1. Overlay `eframe` transparente, sin bordes, siempre encima y cubriendo el escritorio virtual.
2. Foco de teclado fiable para `Esc` y atajos del overlay.
3. Coordenadas correctas con dos monitores y escalados distintos.
4. Captura de todos los monitores con `xcap` y composición del escritorio virtual.
5. Registro de `Ctrl + Mayús + S/R` con `global-hotkey` mientras la app está en bandeja.
6. Copia de imagen con `arboard` y pegado correcto en Paint, Word/Docs, Discord y un navegador.
7. Grabación de una región con `windows-capture` y exclusión de la barra flotante.

Si los viewports de `eframe` no cumplen el punto 1 o 2, se pasará a `winit + egui-winit + glow/wgpu` manteniendo el resto de módulos. Esta decisión debe tomarse en el spike, no a mitad del editor.

### 4.3 Estructura del proyecto

```text
rusty-snip/
├─ Cargo.toml
├─ README.md
├─ assets/
│  ├─ icon.png
│  ├─ icon.ico
│  └─ fonts/
├─ src/
│  ├─ main.rs              # arranque, instancia única, event loop
│  ├─ app.rs               # estado global y máquina de estados
│  ├─ config.rs            # ajustes y persistencia
│  ├─ hotkeys.rs           # registro y conflictos
│  ├─ tray.rs              # icono y menú de bandeja
│  ├─ overlay.rs           # selección de región/ventana
│  ├─ editor.rs            # ventana de edición
│  ├─ recorder_ui.rs       # barra y vista previa de vídeo
│  ├─ settings_ui.rs
│  ├─ capture/
│  │  ├─ mod.rs            # trait CaptureBackend
│  │  ├─ still.rs          # captura fija con xcap
│  │  ├─ windows.rs        # enumeración HWND + límites DWM
│  │  └─ video.rs          # windows-capture / WGC
│  ├─ image_ops.rs         # recorte, máscara libre, blur, exportar
│  ├─ annotations.rs       # modelo vectorial + rasterizado
│  ├─ clipboard.rs
│  ├─ ocr.rs               # Windows.Media.Ocr
│  ├─ storage.rs           # carpetas, nombres y guardado
│  ├─ geometry.rs          # puntos/rectángulos físicos y lógicos
│  └─ platform.rs          # Win32 aislado: DPI, afinidad, autostart
└─ tests/
   ├─ geometry_tests.rs
   ├─ annotation_tests.rs
   └─ config_tests.rs
```

El código `unsafe` quedará confinado a `platform.rs` y `capture/windows.rs`, con comentarios que expliquen cada llamada Win32.

### 4.4 Máquina de estados

```rust
enum AppState {
    Idle,                 // solo bandeja
    Countdown { .. },     // retraso antes de capturar
    Selecting { .. },     // overlay de imagen
    SelectingVideo { .. },// overlay de región de vídeo
    Editing { .. },       // editor abierto
    Recording { .. },     // grabando
    PreviewVideo { .. },  // vista previa MP4/GIF
    Settings,
}
```

Reglas:

- Solo puede haber una selección o grabación activa.
- Pulsar el atajo durante una selección la cancela o la reinicia según ajuste; por defecto, la ignora para evitar parpadeos.
- Cerrar el editor vuelve a `Idle`; la app no se cierra salvo desde la bandeja.
- Un error de captura vuelve a `Idle` y muestra un aviso, nunca deja un overlay fantasma.

### 4.5 Geometría y DPI: la parte crítica

Tipos separados para no mezclar unidades:

```rust
struct PhysicalPoint { x: i32, y: i32 }
struct PhysicalRect  { x: i32, y: i32, width: u32, height: u32 }
struct MonitorInfo {
    id: String,
    bounds: PhysicalRect,   // puede tener x/y negativos
    scale_factor: f32,      // 1.0, 1.25, 1.5...
    is_primary: bool,
}
```

- La app se declarará **Per-Monitor DPI Aware V2** en el manifiesto.
- La imagen congelada del escritorio virtual se compondrá en píxeles físicos.
- Toda selección se convertirá a `PhysicalRect` antes de recortar.
- La conversión puntos lógicos de egui ↔ píxeles físicos se hará en un único módulo (`geometry.rs`) con tests.
- Casos obligatorios de prueba: monitor secundario a la izquierda (x negativa), secundario encima (y negativa), escalas 100 % + 150 %, selección que cruza dos monitores.

### 4.6 Modelo de anotaciones

```rust
enum Annotation {
    Stroke    { points: Vec<PhysicalPoint>, color: Color, width: f32 },
    Highlight { points: Vec<PhysicalPoint>, color: Color, width: f32 },
    Shape     { kind: ShapeKind, from: PhysicalPoint, to: PhysicalPoint, style: Style },
    Text      { pos: PhysicalPoint, text: String, size: f32, color: Color },
    Emoji     { pos: PhysicalPoint, emoji: String, size: f32 },
    Pixelate  { rect: PhysicalRect, block: u32 },
    Redaction { rect: PhysicalRect },
}
```

- Historial de deshacer/rehacer como pila de comandos.
- El borrador elimina la anotación completa que toca, no píxeles de la foto.
- Al exportar: imagen original → pixelados/redacciones → trazos y formas con `tiny-skia` → texto con `ab_glyph`.
- El resaltador se compondrá con alfa para no tapar el texto.

### 4.7 Portapapeles

Al confirmar una captura se copiará la imagen para poder pegarla inmediatamente. En Windows, `arboard` coloca la imagen como `CF_DIB`/`CF_BITMAP`. Si alguna app destino no la acepta bien, se añadirá también el formato registrado `PNG` mediante la crate `windows`, en la misma operación de portapapeles.

Copiar desde el editor copiará la imagen **con anotaciones ya rasterizadas**.

### 4.8 Almacenamiento y ajustes

- Capturas: `Imágenes\Capturas de pantalla` por defecto, configurable.
- Vídeos: `Vídeos\Grabaciones de pantalla` por defecto, configurable.
- Nombre: `RustySnip_2026-12-15_13-51-07.png`. Si existe, sufijo `_2`, `_3`…
- Configuración: `%APPDATA%\RustySnip\config.toml`.
- Logs: `%APPDATA%\RustySnip\logs\`, con rotación y sin contenido de capturas ni texto OCR.

Ejemplo de configuración:

```toml
[hotkeys]
capture_image = "Ctrl+Shift+S"
record_video  = "Ctrl+Shift+R"
ocr_region    = "Ctrl+Shift+T"

[capture]
delay_seconds = 0
copy_to_clipboard = true
auto_save = true
open_editor = true
include_cursor = false
default_mode = "rectangle"

[storage]
image_format = "png"
# image_dir = "D:\\Capturas"

[video]
fps = 30
microphone = false
system_audio = false
```

### 4.9 Rendimiento y calidad

- El overlay debe aparecer en menos de 200 ms en un PC normal tras pulsar el atajo.
- En reposo, la app en bandeja debe consumir CPU prácticamente cero: sin bucles de repintado continuo.
- La captura congelada se liberará al cerrar el overlay/editor.
- Sin `unwrap()`/`expect()` en rutas de usuario; errores con mensaje claro y log.
- `cargo fmt`, `cargo clippy -- -D warnings` y `cargo test` en verde antes de cada release.
- Binario release sin consola (`windows_subsystem = "windows"`), con icono y metadatos de versión.

### 4.10 Limitaciones conocidas de Windows

Deben documentarse en el README y, cuando ocurran, explicarse en la app:

- El escritorio seguro de UAC y la pantalla de bloqueo no se pueden capturar.
- Algunos juegos en pantalla completa exclusiva pueden salir negros o impedir el overlay; el modo ventana sin bordes funciona mejor.
- El contenido protegido por DRM puede aparecer negro.
- Con HDR activado, los colores pueden verse lavados según el backend; se probará y documentará.
- Capturar ventanas de procesos elevados puede fallar si RustySnip no se ejecuta como administrador. No se pedirá administrador por defecto.

---

## 5. Plan de implementación por hitos

### Hito 0: Spike técnico

Prototipo desechable que valide overlay, DPI/multimonitor, atajo global, captura con `xcap`, portapapeles y una grabación mínima con `windows-capture`.

**Terminado cuando:** se puede pulsar `Ctrl + Mayús + S`, seleccionar un rectángulo entre dos monitores con distinta escala y pegar el recorte exacto en Paint.

### Hito 1: MVP de captura

- Bandeja, instancia única y atajos configurables.
- Modos rectángulo, forma libre, ventana y pantalla completa.
- Retraso 0-5 s.
- Portapapeles + guardado automático.
- Ajustes básicos y persistencia.

**Terminado cuando:** los cuatro modos funcionan con coordenadas exactas en multimonitor y cancelar no deja archivos ni cambia el portapapeles.

### Hito 2: Editor

- Lápiz, resaltador, formas, texto, emoji, borrador, pixelado.
- Recorte posterior, zoom, deshacer/rehacer.
- Copiar/guardar con anotaciones rasterizadas.

**Terminado cuando:** una captura anotada se exporta igual a lo que se ve en el editor, a resolución nativa.

### Hito 3: OCR y extras de imagen

- Acciones de texto, copiar como tabla y redacción rápida.
- Marcado rápido.
- Selector de color.
- Historial de recientes opcional.

**Terminado cuando:** el OCR copia correctamente un párrafo y una tabla sencilla en español, y la redacción oculta correos/teléfonos de prueba.

### Hito 4: Vídeo y GIF

- Grabación de región MP4 con pausa/reanudación.
- Micrófono y audio del sistema.
- Vista previa y exportación GIF ≤ 30 s.

**Terminado cuando:** un vídeo de 1 minuto con audio se reproduce en el reproductor de Windows sin desincronización apreciable y la barra de control no aparece en la grabación.

### Hito 5: Pulido y distribución

- Icono propio, README con capturas, licencia.
- Inicio con Windows opcional.
- ZIP portable + instalador por usuario sin administrador.
- Release en GitHub con checksums. Avisar de que sin firma de código, SmartScreen puede mostrar una advertencia.

---

## 6. Criterios de aceptación

- [ ] `Ctrl + Mayús + S` abre el overlay en menos de 200 ms.
- [ ] La selección rectangular coincide píxel a píxel con lo seleccionado, también entre monitores.
- [ ] Forma libre exporta PNG con transparencia fuera del contorno.
- [ ] Modo ventana resalta y captura la ventana correcta, sin bordes de sombra extraños.
- [ ] `Esc` cancela sin crear archivo ni modificar el portapapeles.
- [ ] La captura se pega correctamente en Paint, Discord, navegador y un editor de documentos.
- [ ] El guardado automático usa la carpeta y nombre configurados y no sobrescribe archivos.
- [ ] El retraso permite capturar un menú desplegable abierto.
- [ ] Las anotaciones se ven igual en editor y archivo exportado.
- [ ] Deshacer/rehacer funciona con todas las herramientas.
- [ ] OCR copia texto en español y la redacción oculta datos de prueba.
- [ ] El vídeo MP4 incluye solo la región elegida, sin la barra de control.
- [ ] Pausar y reanudar no rompe la sincronización de audio.
- [ ] El GIF no supera 30 segundos.
- [ ] En reposo no hay consumo continuo de CPU.
- [ ] Cerrar el editor no cierra la app; salir desde la bandeja sí.
- [ ] Un atajo en conflicto se detecta y se avisa sin perder el anterior.

---

## 7. Referencias

- Funcionamiento oficial de la Herramienta Recortes: <https://support.microsoft.com/es-es/windows/apps/use-snipping-tool-to-capture-screenshots>
- `windows-capture` (Windows Graphics Capture + codificador): <https://docs.rs/crate/windows-capture/latest>
- `xcap` (captura de monitores y ventanas): <https://github.com/nashaofu/xcap>
- `arboard` (portapapeles, imagen en Windows como `CF_DIB`/`CF_BITMAP`): <https://docs.rs/arboard/3.4.1/arboard/struct.Clipboard.html>

---

## 8. Prompt listo para OpenCode

```text
Implementa RustySnip siguiendo la especificación de
especificacion-clon-herramienta-recortes-rust.md.

Empieza SOLO por el Hito 0 (spike técnico) y el Hito 1 (MVP de captura):
bandeja del sistema, instancia única, atajo global Ctrl+Shift+S configurable,
overlay con pantalla congelada, modos rectángulo/forma libre/ventana/pantalla
completa, multimonitor con DPI distinto por monitor, copiar al portapapeles,
guardado automático en Imágenes\Capturas de pantalla y ajustes en
%APPDATA%\RustySnip\config.toml.

Stack: Rust estable MSVC, egui/eframe, xcap para captura fija, global-hotkey,
tray-icon, arboard, image, serde+toml, rfd. Usa las últimas versiones estables
compatibles y deja Cargo.lock generado.

Reglas:
- Antes de tocar nada: git status. Si hay cambios sin commitear que no sean
  tuyos, para y dímelo.
- Si los viewports de eframe no permiten un overlay transparente siempre
  encima con foco de teclado fiable, para y propón winit + egui-winit antes
  de seguir.
- Coordenadas siempre en píxeles físicos; tipos separados para puntos
  lógicos y físicos, con tests de conversión y de monitores con coordenadas
  negativas.
- Sin unwrap()/expect() en rutas de usuario. cargo fmt, clippy -D warnings
  y cargo test en verde.
- No uses nombre, icono ni recursos de Microsoft: identidad propia.
- No hagas commit ni push sin que te lo diga.
- Al terminar, dime cómo probarlo paso a paso y qué queda pendiente del
  siguiente hito.
```
