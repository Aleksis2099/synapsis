# Cambios

## 0.19.0 — 2026-12-29

- **Los agentes siguen trabajando al cerrar:** si cierras synapsis mientras un agente en modo Auto
  trabaja, te devuelve la terminal con un mensaje que dice cuántos siguen en segundo plano y cómo
  verlos (`syn --resume`). Lo continúa otro synapsis sin pantalla que se cierra solo al terminar el
  último, aunque cierres la ventana. Solo los chats en modo Auto: los que piden permiso o preguntan
  se detienen, porque nadie podría responderles y no terminarían nunca.
- **Panel de tareas:** la lista de tareas del agente se ve en un panel a la derecha, que se va
  tachando a medida que avanza.
- **Un borrador por chat:** cada chat tiene su propia barra de escribir. Lo que escribes en uno no
  pasa a otro al cambiar, así que puedes redactar varios mensajes a la vez. Los borradores se guardan
  en disco, por si synapsis se cierra sin querer.
- **`/export`:** guarda un chat completo como Markdown (`.md`).
- **Mensajes en cola:** mientras el agente trabaja puedes escribirle; tu mensaje espera en cola y el
  agente lo lee en su siguiente paso, sin detenerse. Sirve para corregirlo a mitad de una tarea.
- **`/btw`:** una pregunta de paso sobre el chat. Se responde en un cuadro aparte, no queda en el chat
  y no interrumpe al agente.
- **Menos consumo en reposo:** synapsis ya no se despierta cada 90 ms; sin nada que hacer, duerme
  hasta que pulses una tecla o llegue una respuesta.
- **Varias ventanas a la vez, sincronizadas:** antes de usar un chat, cada ventana lee lo que otra
  haya escrito, y al cerrar solo guarda los chats que trabajaban en ella. Antes, cerrar una ventana con
  una copia vieja de un chat borraba lo último que habías hablado en otra. Mientras un agente trabaja
  en una ventana, en las demás ese chat se ve `trabajando` y se actualiza solo.
- **Esc detiene un agente desde cualquier ventana**, también el que siguió en segundo plano.
- Si al cerrar un comando estaba a medias, el agente sabe que se cortó y lo repite si hace falta.

## 0.18.0 — 2026-12-28

- **Subagente `explore`:** para buscar en proyectos grandes, el agente manda a un explorador que solo
  lee (`list_dir`, `glob`, `grep`, `read_file`) con su propia conversación, y le devuelve solo un
  informe con archivos y líneas. Así el contexto del agente principal no se llena con lo que leyó.
  Va uno a la vez dentro de synapsis, sin procesos nuevos. Con `explore_model` en `config.toml` puede
  usar otro modelo (con Ollama conviene el mismo, para no cargar otro en RAM).
- `syn -p` muestra también lo que hace el explorador.

## 0.17.0 — 2026-12-28

- **`syn -p "petición"`:** el agente sin pantalla, para scripts. La respuesta sale por la terminal y
  lo que llegue por stdin va con la petición (`cat error.log | syn -p "¿por qué falla?"`). Sin
  `--auto` no edita ni ejecuta nada.
- **Lista de tareas:** en tareas de 3 pasos o más, el agente apunta los pasos y los va marcando
  (`☑`/`☐`) en el chat.
- **Git en el contexto:** en un repositorio, el agente recibe al empezar la rama y un `git status`
  corto, una sola vez por chat.
- **Caché de Anthropic:** con la API de Anthropic, lo que se repite en cada turno del agente se lee de
  la caché, que cuesta una décima parte. Las APIs tipo OpenAI ya lo hacían solas.

## 0.16.0 — 2026-12-28

Para usar el agente en proyectos reales con más tranquilidad:

- **`/undo`** (o `/deshacer`): deja los archivos que el agente editó o creó en su último turno como
  estaban antes, sin necesitar git; repítelo para ir más atrás. El agente se entera con tu siguiente
  mensaje. No deshace lo que hizo con comandos.
- **Reintentos:** si la API falla un momento antes de responder (límite de uso 429, error 5xx, sin
  conexión), synapsis espera 2, 5 y 15 s y lo vuelve a intentar, en vez de cortar la tarea.
- **Compactar automático:** si el chat pasa del 90% de lo que le cabe al modelo, se resume solo antes
  de enviar tu siguiente mensaje.
- **Ediciones más robustas:** `edit_file` funciona con archivos de Windows (saltos de línea CRLF) y
  aunque el modelo se equivoque en los espacios al final de las líneas; `write_file` mantiene los CRLF.

## 0.15.1 — 2026-12-28

- `/init` ahora sirve para darle al agente el contexto del proyecto: si ya hay un `AGENTS.md` o un
  `CLAUDE.md`, lo lee, revisa el proyecto sin cambiar nada (también en modo Auto) y te resume lo que
  entendió y lo que parezca desactualizado. Solo si no hay ninguno escribe el `AGENTS.md`.

## 0.15.0 — 2026-12-28

- Las preguntas del agente y los permisos (permitir o denegar un comando o una edición) salen abajo,
  en el lugar de la barra de escribir, como en Claude Code, y no flotando en medio: el chat se sigue
  viendo, y se puede desplazar mientras decides.
- Cuando el agente termina, su pensamiento y los comandos que ejecutó quedan plegados en una línea
  (`▸ Pensamiento y 5 herramientas (bash ×5) · clic para ver`), para leer la respuesta sin estorbos.
  Un clic los abre y otro los pliega. Mientras trabaja se ven abiertos, para seguir lo que hace.
  El botón «copiar» copia la respuesta que ves.
- `/init` le pide al agente que explore el proyecto y escriba su `AGENTS.md`, o que mejore el que ya
  hay. Acepta notas (`/init los tests se corren con make check`) y pasa el chat a modo agente.
- El agente lee el `AGENTS.md` y el `CLAUDE.md` si el proyecto tiene los dos; antes, solo el primero.
- Mientras una herramienta trabaja ya no se repite su línea: dice «ejecutando bash…».

## 0.14.0 — 2026-12-26

- El agente puede preguntarte con opciones: cuando hay una decisión que solo tú puedes tomar, aparece
  un cuadro con 2 a 4 respuestas. Eliges con el número, con ↑↓ y Enter o con un clic, escribes la tuya
  propia, o cierras con Esc. Funciona en todos los modos, también en Plan y Auto.
- `AGENTS.md` explica el proyecto a cualquier agente que trabaje en él, el de synapsis incluido.

## 0.13.0 — 2026-12-26

- synapsis está en español o en inglés. Al instalarlo por primera vez, el instalador pregunta el
  idioma y sugiere el del sistema; una actualización mantiene el que había. `/language` (o
  `/idioma`) lo cambia al momento y `syn --language en|es` desde la terminal.
- Todo está traducido: pantallas, avisos, ayuda, `syn --help`, los comentarios de `config.toml`, los
  dos instaladores y un `README.en.md`.
- La ayuda (F1) es tan ancha como su contenido y ya no corta las descripciones largas.
- El nombre automático del chat sale en el idioma en que escribes: antes, a veces salía en español
  aunque escribieras en inglés.

## 0.12.0 — 2026-12-26

- Las tablas que escribe el modelo se dibujan con bordes y columnas alineadas, con negritas y código
  dentro de las celdas. Si no caben, el texto salta de línea dentro de su celda. Antes se veían tal
  cual, con `|` y `**`.

## 0.11.0 — 2026-12-25

- Indicador de contexto abajo a la derecha: `contexto 12k/32k · 37%` dice cuánto ocupa el chat de lo
  que le cabe al modelo, medido con lo que el propio modelo informa en cada respuesta. A partir del
  80% se pone amarillo y sugiere `/compact`, y a partir del 95%, rojo. Sustituye a la suma de tokens
  de todo el chat, que no servía para eso.
- El tamaño del contexto sale del `num_ctx` en Ollama y de la lista de modelos en Anthropic y
  OpenRouter. Para otros proveedores se puede poner `context = …` en su configuración.

## 0.10.0 — 2026-12-23

- synapsis funciona en Windows sin WSL (en pruebas). Se instala desde PowerShell con
  `irm https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.ps1 | iex`, sin
  administrador, y `syn update` también funciona ahí.
- En Windows, `!comando` y el agente usan PowerShell, y el agente lo sabe para escribir sus comandos.
- Alt+V pega imágenes en cualquier sistema; en Windows es la forma de hacerlo, porque Windows
  Terminal se queda con Ctrl+V.
- GitHub prueba cada cambio también en Windows y publica `syn.exe` junto a los programas de Linux y Mac.

## 0.9.0 — 2026-12-22

- Las imágenes se ven en el chat: debajo del mensaje aparece una vista previa pequeña, hecha con
  bloques de colores para que funcione en cualquier terminal. Un clic la abre en tu visor.
- Los chats se nombran según su tema: tras la primera respuesta, el modelo les pone un nombre corto
  en lugar de la primera frase. Se apaga con `auto_title = false` en `config.toml`.
- `/title` (o `/titulo`) sugiere un nombre nuevo según todo el chat; se acepta o se cambia en el
  cuadro de renombrar, y nunca se aplica sin preguntar.
- Corregido: en `!comando`, la salida y los mensajes de error se mezclaban a veces en otro orden;
  ahora salen en el orden real, como en la terminal.

## 0.8.0 — 2026-12-19

- synapsis funciona en macOS (en pruebas) y en Windows dentro de WSL, con el mismo instalador.
- El instalador descarga el programa ya compilado: tarda segundos y no necesita Rust. Lo sigue
  compilando dentro de una copia del repositorio o si no hay programa para ese equipo.
- `syn update` mira la última versión publicada, no el código en desarrollo.
- Corregido: para compilar hace falta Rust 1.89, no 1.85 como se indicaba.

## 0.7.1 — 2026-12-19

- Los grupos se pliegan y despliegan con un clic en su título, y así se quedan al volver a abrir.
  Plegado, el título dice cuántos chats tiene y avisa si alguno necesita atención.
- Para renombrar un grupo, ahora es el botón `✎` de su título.
- Los chats sin grupo ya no llevan el título «Sin grupo»: los separa una línea.

## 0.7.0 — 2026-12-19

- Temas con `/theme`: Tokyo Night, Catppuccin, Gruvbox, Nord y Claro. Se ven al moverse por la lista.
- Cada chat recuerda su carpeta de trabajo y vuelve a ella al abrirlo. Los chats anteriores toman la
  carpeta actual la próxima vez que se usen.
- `/compact` resume un chat largo: el modelo sigue desde el resumen y en pantalla no se borra nada.
- `/retry` repite la última respuesta, también con otro modelo.
- `/web` puede leer páginas que necesitan JavaScript con un programa externo opcional, como Obscura:
  `fetch_command` en la sección `[web]` de `config.toml`. Instrucciones en el README.
- Si de una página casi no se pudo leer texto, se avisa al modelo para que no invente su contenido.
- `web_fetch` indica que acepta HTML; algunos sitios, como crates.io, respondían 404 sin eso.

## 0.6.0 — 2026-12-19

- `syn update` actualiza a la última versión publicada en GitHub, sin tocar chats ni configuración.
  Si ya la tienes, no hace nada.
- El instalador con `curl … | bash` siempre descarga de GitHub; antes, dentro de una copia del
  proyecto, compilaba esa copia.

## 0.5.0 — 2026-12-19

- Continuar un chat anterior: `Ctrl+R`, `/resume` (o `/continue`) y `syn -r` al arrancar. La lista va
  del más reciente al más antiguo y se filtra por nombre o grupo.
- Grupos de chats con nombre y color: `F3` o `/group <nombre>`. El panel los muestra como secciones;
  clic en `●` cambia el color y clic en el nombre lo renombra.
- Alt+↑ / Alt+↓ siguen el orden que se ve en el panel.

## 0.4.1 — 2026-12-19

- Seguridad: `web_fetch` ya no abre direcciones de este equipo ni de la red local, tampoco a través
  de redirecciones o de nombres que apunten a ellas. Una página maliciosa podía pedírselo al modelo.

## 0.4.0 — 2026-12-18

- Renombrar chats: `F2`, `/rename <nombre>`, doble clic en el panel o el botón `✎`. Con el nombre
  vacío vuelve al automático.
- Modos del agente con `Tab`: Preguntar, Aceptar ediciones, Plan (solo lectura) y Auto. También
  `/plan`, `/auto`, Ctrl+O y clic en el modo.
- **Cambio de tecla:** `Tab` ya no alterna Chat/Agente; eso es `Shift+Tab` (o Ctrl+T).
- `/clear` también quita el nombre automático del chat.

## 0.3.1 — 2026-12-16

- Listo para publicar en GitHub: README nuevo, licencia MIT, `.gitignore` que evita subir secretos.
- `install.sh`: instala o actualiza desde git (`git clone` + `cargo install`), con `--searxng`,
  `--uninstall` y `--purge`.
- Ejemplos de skills genéricos.

## 0.3.0 — 2026-12-16

- Seleccionar texto con el ratón lo copia al soltar (portapapeles y selección primaria), en los
  mensajes y en la entrada; el chat se desplaza si arrastras más allá del borde.
- Imágenes: Ctrl+V pega la del portapapeles, arrastrar un archivo o `@foto.png` la adjunta. Se
  envían a Ollama, APIs compatibles con OpenAI y Anthropic. Botón «abrir» en el mensaje.
- Pegar rutas de archivos que no son imágenes las etiqueta con `@`.
- Borrar un chat (o `/clear`) borra también sus imágenes guardadas.

## 0.2.0 — 2026-12-16

- Nuevo nombre: **synapsis**, comando `syn`. Las carpetas de `aitui` se migran solas.
- `@archivo`: etiquetar archivos o carpetas; su contenido va en ese mensaje.
- `/web <pregunta>`: búsqueda en internet con SearXNG local (`web_search`, `web_fetch`); lo arranca si está apagado.
- Menú interactivo al escribir `/` con comandos y skills.
- Skills (`/nombre <petición>`) desde `~/.config/synapsis/skills/`, solo cuando se llaman.
- Modo shell `!comando` con salida en vivo, `sudo` (contraseña en diálogo, en memoria 5 min) y `!cd`.
- `/connect`: asistente para añadir proveedores; claves en `auth.json` (permisos 600).
- La versión se muestra en la barra superior, en la ayuda y con `syn --version`.

## 0.1.0 — 2026-12-16

- Primera versión (como `aitui`): TUI en Rust con modos Chat y Agente, ratón, varios chats a la vez.
- Proveedores: Ollama (API nativa), cualquier API compatible con OpenAI, y Anthropic.
- Agente con `list_dir`, `glob`, `grep`, `read_file`, `edit_file`, `write_file`, `bash` y aprobaciones.
