<div align="center">

# ◆ synapsis

**Chat y agentes de IA en tu terminal, con modelos locales o en la nube.**

Una TUI escrita en Rust que se usa con teclado *y* ratón. Habla con Ollama, LM Studio, llama.cpp,
OpenAI, Anthropic, OpenRouter, Gemini, Groq y cualquier API compatible con OpenAI. Puede funcionar
como agente que lee, edita y ejecuta en tu proyecto, con el nivel de permiso que elijas.

[![Licencia: MIT](https://img.shields.io/badge/licencia-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.89%2B-orange.svg)
![Linux, macOS y Windows](https://img.shields.io/badge/plataforma-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-lightgrey.svg)

**Español** · [English](README.en.md)

</div>

```
 ☰  ◆ synapsis        │  Chat   Agente  │  ollama › gemma4:e4b ▾             ? Preguntar ⇥   ? ayuda
 ＋  Nuevo chat        │ ┃ Tú  ⧉ copiar
 CHATS (3)            │ ┃ Arregla el bug en main.rs por favor
 ▾ ● Trabajo          │
 ◇ Arregla el bu… ✎ ✕ │ ┃ ◆ gemma4:e4b  ⧉ copiar
   20:09 · agente     │ ┃ ▸ Pensamiento · 2 líneas (clic para ver)
 ◇ Script de copia…   │ ┃ Voy a revisar el archivo.
   19:37 · agente     │ ┃ ⚙ read_file src/main.rs
 ──────────────────── │ ┃   ↳      1    fn main() {
 ○ Resumen del art…   │ ┃ ▍ Listo
   19:52 · chat       │ ┃ El problema era un unwrap():
                      │ ┃ ╭─ rust ⧉ copiar
                      │ ┃ │ fn main() { println!("hola"); }
                      │ ┃ ╰─
                      │╭─ Agente · Preguntar ─────── Enter enviar · ⇧Enter nueva línea · ! shell ─╮
                      ││ Pide algo al agente…                                                     │
                      │╰─────────────────────────────────────────────────────────────── ➤ Enviar ─╯
```

## Características

- **Dos modos**: *Chat* para conversar y *Agente* para trabajar en una carpeta con herramientas
  (`list_dir`, `glob`, `grep`, `read_file`, `edit_file`, `write_file` y `bash`, o `powershell` en Windows).
  Cuando duda, **te pregunta con opciones** (`ask_user`) en lugar de adivinar.
- **Cuatro permisos para el agente**, con `Tab`: *Preguntar*, *Aceptar ediciones*, *Plan* (solo lectura) y *Auto*.
- **Local o en la nube**: Ollama (API nativa), cualquier servidor compatible con OpenAI y Anthropic.
  `/connect` añade proveedores de forma interactiva.
- **Ratón**: clic en chats, modelos, modos y botones. Arrastra para **seleccionar y copiar** texto.
- **Imágenes**: Ctrl+V (Alt+V en Windows) pega una captura y también puedes arrastrar archivos; se ven en el chat. Funciona con modelos con visión.
- **`@archivo`**: etiqueta archivos o carpetas y su contenido va con el mensaje.
- **`/web`**: búsqueda en internet con un SearXNG local, también para modelos locales.
- **`!comando`**: ejecuta en tu shell (incluso con `sudo`) y el modelo ve la salida.
- **Skills**: instrucciones reutilizables (`/nombre petición`) que solo se cargan cuando las usas.
- **Varios chats a la vez**, guardados en disco. `Ctrl+R` o `syn -r` continúa uno anterior, y puedes
  organizarlos en **grupos** con nombre y color (`F3`). El modelo les pone **nombre** según el tema.
- **Cada chat recuerda su carpeta**, así el agente siempre trabaja en el proyecto correcto.
- **Indicador de contexto** abajo a la derecha: cuánto del contexto del modelo ocupa el chat.
- **Tablas** dibujadas con bordes y columnas alineadas.
- **`/compact`** resume los chats largos y **`/retry`** repite la última respuesta.
- **Temas** con `/theme`: Tokyo Night, Catppuccin, Gruvbox, Nord y Claro.
- **En español o en inglés**: el instalador te pregunta y `/language` lo cambia.
- **Claves de API** guardadas solo en tu equipo, que solo tu usuario puede leer.
- **`syn update`** actualiza a la última versión.

## Instalación

### Linux y macOS

```sh
curl -fsSL https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.sh | bash
```

Descarga el programa ya compilado, deja el comando **`syn`** en `~/.local/bin` y te avisa si esa
carpeta no está en tu `PATH`. No necesita `sudo` ni Rust. Hay programa para Linux x86_64, Mac con
chip Apple y Mac Intel; en otros equipos, como Linux ARM, el instalador lo compila.

La primera vez te pregunta en qué idioma lo quieres (español o inglés).

En macOS está **en pruebas**: si algo falla, cuéntalo en
[Issues](https://github.com/Aleksis2099/synapsis/issues). Dos detalles:

- Las versiones antiguas de la app Terminal no muestran bien los colores. Usa iTerm2 o Ghostty.
- Para `Alt+↑ / Alt+↓`, activa en tu terminal la tecla Option como Meta (o Alt).

### Windows

Abre **PowerShell** (no hace falta como administrador) y pega:

```powershell
irm https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.ps1 | iex
```

Descarga `syn.exe`, lo deja en `~\.local\bin` y añade esa carpeta a tu `PATH`. Después escribe `syn`.
Funciona en Windows 10 y 11 de 64 bits, también en los de ARM.

En Windows está **en pruebas**: si algo falla, cuéntalo en
[Issues](https://github.com/Aleksis2099/synapsis/issues). Diferencias con Linux:

- Usa **Windows Terminal** (viene con Windows 11). En la consola antigua se ve peor.
- **Alt+V** pega imágenes: Windows Terminal se queda con Ctrl+V y no pega imágenes.
- `!comando` y el agente usan **PowerShell** (`pwsh` si lo tienes instalado). `!sudo` no pide contraseña:
  se ejecuta tal cual.
- `/web` necesita un SearXNG que instales por tu cuenta; `--searxng` es solo para Linux y macOS.

También puedes usar synapsis dentro de WSL, el Linux de Microsoft: instala Ubuntu con `wsl --install`
y pega ahí el comando `curl` de Linux.

### Desde el código

```sh
git clone https://github.com/Aleksis2099/synapsis.git
cd synapsis
./install.sh
```

Dentro de una copia del repositorio, el instalador la compila. Comprueba `git`, un compilador de C y
Rust (1.89 o más); si falta algo, te dice cómo instalarlo y pregunta antes de usar `sudo`. También
sirve `cargo install --path .`, que deja `syn` en `~/.cargo/bin`.

### Opciones del instalador

| Opción | Qué hace |
|---|---|
| `./install.sh` | Instala synapsis |
| `./install.sh --searxng` | Además instala SearXNG en tu usuario para `/web` |
| `./install.sh --uninstall` | Quita el programa y conserva tus chats y configuración |
| `./install.sh --purge` | Quita el programa y borra también configuración, claves y chats |

Sin descargar el repositorio: `curl -fsSL …/install.sh | bash -s -- --searxng`, con la dirección de arriba.
`SYN_LANG=es` (o `en`) elige el idioma sin preguntar.

### Actualizar

```sh
syn update
```

Si hay una versión nueva en GitHub, la descarga y reemplaza `syn` (en Windows, con `install.ps1`).
Tus chats y tu configuración no se tocan. synapsis nunca se actualiza solo.

Con una versión anterior a la 0.6.0, que no tiene `syn update`, repite el comando `curl` de arriba.
Si trabajas en tu propia copia del repositorio: `git pull && ./install.sh`.

### Opcional

- **Ollama** para modelos locales: <https://ollama.com/download>
- En Linux, **wl-clipboard** (Wayland) o **xclip** (X11) para copiar y pegar imágenes.
- **SearXNG** para `/web`: `./install.sh --searxng`.

## Primeros pasos

```sh
syn                              # abre la interfaz
syn --agent -C ~/mi-proyecto     # modo agente en esa carpeta
syn -r                           # continuar un chat anterior (Enter: el último)
syn -m ollama/gemma4:e4b         # con un modelo concreto (proveedor/modelo)
syn update                       # actualizar a la última versión
syn --help
```

1. Si tienes Ollama funcionando, sus modelos aparecen solos en `Ctrl+P`.
2. Para un servicio en la nube escribe `/connect`, elige el proveedor y pega tu API key.
3. Escribe y pulsa Enter. `Shift+Tab` cambia entre Chat y Agente, y `Tab` cambia los
   permisos del agente. `F1` muestra todos los atajos.

## Proveedores

### `/connect` (interactivo)

Escribe `/connect` o elige **＋ Conectar un proveedor…** en `Ctrl+P`:

1. Elige el proveedor: OpenAI, Anthropic, OpenRouter, Gemini, Groq, DeepSeek, Mistral, xAI,
   Together, Fireworks, Cerebras, Moonshot, Hugging Face, Ollama (local o en otra máquina),
   LM Studio, llama.cpp, vLLM, u **otro compatible con OpenAI/Anthropic**.
2. Pega la API key o escribe la URL, según el caso.
3. synapsis prueba la conexión pidiendo la lista de modelos y lo guarda.

Las claves se guardan en `~/.local/share/synapsis/auth.json` con permisos 600, nunca en
`config.toml`. También puedes usar variables de entorno (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`…).

### En el archivo de configuración

La primera vez se crea `~/.config/synapsis/config.toml` (ruta: `syn --config-path`) con Ollama, LM
Studio, Anthropic, OpenAI, OpenRouter, Gemini, Groq, DeepSeek y Mistral ya definidos. Para añadir
otro servidor compatible con OpenAI:

```toml
[[providers]]
name = "mi-servidor"
kind = "openai"                 # openai | anthropic | ollama
base_url = "http://localhost:8080/v1"
api_key_env = "MI_SERVIDOR_KEY" # opcional
```

En el selector (`Ctrl+P`) puedes escribir `proveedor/modelo` para usar un modelo que no aparezca en
la lista.

## Atajos

| Tecla | Acción |
|---|---|
| Enter / Shift+Enter (o Alt+Enter, Ctrl+J) | Enviar / nueva línea |
| Shift+Tab · Ctrl+T | Cambiar entre Chat y Agente |
| Tab | Permisos del agente: Preguntar → Aceptar ediciones → Plan → Auto |
| Ctrl+P | Elegir modelo |
| Ctrl+N | Nuevo chat |
| Ctrl+R | Buscar un chat anterior y continuarlo |
| F2 | Cambiar el nombre del chat |
| F3 | Poner el chat en un grupo |
| Alt+↑ / Alt+↓ | Chat anterior / siguiente |
| Esc · Ctrl+C | Detener la respuesta |
| Ctrl+O | Activar o quitar el modo Auto del agente |
| Ctrl+Y | Copiar la última respuesta |
| Ctrl+V · Alt+V | Pegar una imagen (o texto) del portapapeles. En Windows, Alt+V |
| Ctrl+B | Mostrar u ocultar el panel lateral |
| PgUp / PgDn · rueda | Desplazar el chat |
| F1 | Ayuda |
| Ctrl+Q | Salir |

Al escribir `/` aparece un menú con todos los comandos y tus skills: `/new`, `/resume`, `/model`,
`/connect`, `/chat`, `/agent`, `/plan`, `/auto`, `/rename`, `/title`, `/group`, `/web`, `/retry`, `/compact`, `/theme`, `/language`, `/cd`, `/init`, `/undo`, `/export`, `/btw`, `/skills`, `/clear`, `/help`, `/quit`.

## Idioma

synapsis está en español o en inglés. Al instalarlo por primera vez, el instalador te pregunta cuál
quieres y te sugiere el de tu sistema. Después:

- **`/language`** (o `/idioma`) cambia al otro idioma al momento; `/language en` o `/language es`
  elige uno.
- **`syn --language en`** lo cambia desde la terminal.

Se guarda para la próxima vez. El modelo te responde en el idioma en que le escribas, sea cual sea el
de synapsis.

## Chats largos y respuestas repetidas

- Abajo a la derecha, **`contexto 12k/32k · 37%`** dice cuánto leyó y escribió el modelo en su última
  respuesta, frente a lo que le cabe. Pasado el 80% se pone amarillo y sugiere `/compact`; pasado el
  95%, rojo, porque el modelo empieza a olvidar el principio del chat.
- Lo que le cabe sale del `num_ctx` en Ollama, o de la lista de modelos en Anthropic y OpenRouter. Si tu
  proveedor no lo dice, solo se ven los tokens; añade `context = 128000` (o lo que sea) a ese proveedor
  en `config.toml` para ver también el porcentaje.
- **`/compact`** pide al modelo un resumen y, desde ahí, solo le envía ese resumen y lo que sigue. Lo
  anterior se queda en pantalla. Un resumen pierde detalles: si necesitas algo exacto, repítelo.
- Si el chat pasa del **90%**, synapsis hace ese resumen solo antes de enviar tu siguiente mensaje,
  para que no se rompa a mitad de una tarea larga.
- Si la API falla un momento (límite de uso, error del servidor, sin conexión) antes de responder,
  synapsis espera y lo vuelve a intentar hasta 3 veces (2, 5 y 15 s).
- **`/retry`** borra la última respuesta y la pide de nuevo. Puedes cambiar antes de modelo con
  `Ctrl+P`. En modo agente, lo que ya cambió en tus archivos no se deshace (para eso, `/undo`).

## Borradores y exportar

- **Cada chat tiene su propia barra de escribir.** Si escribes algo en un chat y cambias a otro, el
  texto (y las imágenes pegadas) se queda en el primero: puedes redactar mensajes para varios chats a
  la vez. En la lista, los chats con algo sin enviar dicen `✎ borrador`.
- Los borradores se guardan en disco con el chat, así que no se pierden si synapsis se cierra.
- **`/export`** (o `/exportar`) guarda el chat completo como Markdown en la carpeta de trabajo
  (`chat-nombre-del-chat.md`; nunca sobrescribe uno anterior). Con `/export notas/chat.md` eliges el
  archivo. Incluye tus mensajes, las respuestas, el razonamiento (plegado), las herramientas que usó
  el agente y lo que devolvieron.

## Varias ventanas

Puedes tener synapsis abierto en varias terminales a la vez: todas usan los mismos chats.

- Antes de usar un chat, cada ventana mira si otra lo cambió y lee la versión nueva. Al volver a una
  ventana, aparecen los chats que otra creó y se van los que borró.
- Al cerrar, una ventana solo guarda los chats que estaban trabajando en ella, así que nunca pone una
  copia vieja encima de lo que escribiste en otra.
- Mientras un agente trabaja en una ventana, en las demás ese chat dice `trabajando`, se actualiza solo
  y no se puede escribir en él hasta que termine. **Esc** lo detiene desde cualquiera de ellas.

## Nombres de los chats

- Al empezar, el chat se llama como tu primera frase. Cuando llega la primera respuesta, el modelo
  le pone un nombre corto según el tema (por ejemplo «Tasas de cambio MXN a DOP»). Es una petición
  pequeña más, en segundo plano, y no cambia un nombre que hayas puesto tú.
- **`/title`** (o `/titulo`) pide al modelo un nombre nuevo según todo el chat, útil si el tema
  cambió. Aparece en el cuadro de renombrar: Enter lo acepta (puedes editarlo antes) y Esc lo deja
  como estaba. Nunca cambia el nombre sin preguntarte.
- Para no usar el nombre automático, pon `auto_title = false` en `config.toml`.

## Grupos de chats

Con `F3` o `/group nombre` pones el chat en un grupo. El panel lateral muestra cada grupo como una
sección con su color. Los chats sin grupo van al final, debajo de una línea.

- Clic en el título del grupo: lo pliega o lo despliega. Plegado ocupa una línea, dice cuántos chats
  tiene y avisa si alguno espera permiso (`⚠`), está trabajando o tiene una respuesta nueva (`●`).
- Clic en el `●` del grupo: cambia el color. Clic en `✎` (aparece al pasar el ratón): renombrarlo.
- Con el nombre vacío, el chat sale del grupo (`F3`) o el grupo se deshace (`✎`). Los chats no se borran.
- Un grupo existe mientras tenga algún chat.

## Ratón y copiar

- Haz **clic** en chats, en el modelo, en los modos, en `⧉ copiar` y en `▸` para desplegar el
  razonamiento o la salida de las herramientas. Arrastra el borde del panel lateral para cambiar su ancho.
- **Doble clic** en un chat del panel (o clic en `✎`) para cambiarle el nombre. También con `F2` o
  `/rename nombre`. Si lo dejas vacío, vuelve a la primera frase del chat.
- **Arrastra sobre el texto** (mensajes o entrada): al soltar queda copiado al portapapeles y a la
  selección primaria (clic central). Si pasas del borde, el chat se desplaza.
- **Shift+arrastrar** usa la selección propia de la terminal.

## Imágenes

- **Ctrl+V** o **Alt+V** pega la imagen del portapapeles. En Windows, Alt+V.
- **Arrastra un archivo** a la terminal (o pega su ruta). Las imágenes se adjuntan y los demás
  archivos se etiquetan con `@`.
- `@foto.png` también adjunta la imagen.

En el texto aparece `[Imagen #1]`; si borras esa marca, la imagen no se envía. Al enviarla, el chat
muestra una vista previa pequeña; con un clic se abre en tu visor de imágenes. Admite PNG, JPEG,
WebP y GIF de hasta 20 MB. El modelo tiene que aceptar imágenes, por ejemplo `gemma4`, `qwen2.5vl` o
`llava` en Ollama, Claude o GPT-4o.

## Etiquetar archivos: `@`

Escribe `@` y aparece un buscador de archivos de la carpeta actual, que respeta `.gitignore`:

```
explica @src/main.rs y compáralo con @src/app.rs
```

El contenido va **solo en ese mensaje**. Los binarios no se envían y los archivos muy grandes se recortan.

## Buscar en internet: `/web`

```
/web ¿qué novedades trae la última versión de Rust?
```

En ese mensaje el modelo recibe `web_search` (busca con tu SearXNG local) y `web_fetch` (abre una
página como texto). Sin `/web` no se envía nada extra. El contenido web se marca como no fiable,
y `web_fetch` no abre direcciones de tu equipo ni de tu red local.

Necesita SearXNG. `./install.sh --searxng` lo instala en tu usuario, sin Docker ni sudo, como un
servicio de systemd de usuario que solo escucha en `127.0.0.1:8888`. En macOS no hay systemd: el
instalador te da la línea `start_command` para `config.toml`. No arranca con el sistema:
synapsis lo enciende cuando usas `/web`. Si ya tienes otra instancia, cámbiala en `config.toml`:

```toml
[web]
searxng = "http://127.0.0.1:8888"
start_command = "systemctl --user start searxng"
```

### Páginas que necesitan JavaScript (opcional)

Algunas páginas llegan casi vacías porque cargan su contenido con JavaScript. Para esos casos puedes
indicar un programa que las lea. Está probado con [Obscura](https://github.com/h4ckf0r0day/obscura)
0.2.9, un navegador sin ventana (44 MB de descarga, Linux x86_64):

```sh
curl -fsSL https://github.com/h4ckf0r0day/obscura/releases/download/v0.2.9/obscura-x86_64-linux-no-render.tar.gz | tar xz -C ~/.local/bin obscura
```

Y en la sección `[web]` de `config.toml`:

```toml
fetch_command = "obscura fetch --dump markdown --timeout 20 --quiet {url}"
```

Solo se usa cuando la página trae muy poco texto. Sirve cualquier programa que escriba el texto de la
página; se ejecuta sin shell y sin tus claves de API. No salta los bloqueos contra bots, y algunas
páginas (Bluesky, por ejemplo) siguen sin leerse. En ese caso se avisa al modelo para que no invente.

## Modo shell: `!comando`

```
!git status
!sudo pacman -Syu --noconfirm
!cd ~/otro-proyecto
```

- Se ejecuta en bash (en Windows, en PowerShell) en la carpeta actual y la salida aparece en vivo.
- El modelo la verá como contexto en tu siguiente mensaje («¿por qué falló?»).
- **sudo** (Linux y macOS) pide la contraseña en un diálogo enmascarado. No va al modelo ni a variables de entorno,
  y solo se recuerda en memoria 5 minutos.
- No es una terminal interactiva: usa opciones no interactivas como `-y` o `--noconfirm`.

## Modo agente

Las herramientas de lectura se ejecutan sin preguntar. Para lo demás, `Tab` (o un clic en el modo)
elige cuánto puede hacer el agente en ese chat:

| Modo | Editar archivos | Ejecutar comandos |
|---|---|---|
| **Preguntar** (por defecto) | Pide permiso | Pide permiso |
| **Aceptar ediciones** | Sin preguntar dentro de la carpeta de trabajo; fuera de ella o en `.git`, pide permiso | Pide permiso |
| **Plan** | Bloqueado | Bloqueado |
| **Auto** | Sin preguntar | Sin preguntar |

- Al pedir permiso muestra, en el lugar de la barra de escribir, una vista previa (diff o comando)
  para **Permitir**, **Permitir siempre** (esa herramienta, en ese chat) o **Denegar**.
- Cuando termina, su pensamiento y las herramientas que usó quedan **plegados** en una línea
  (`▸ Pensamiento y 5 herramientas (bash ×5) · clic para ver`), para que leas la respuesta sin
  estorbos. Un clic los abre; otro, los vuelve a plegar. Mientras trabaja los ves abiertos.
- En **Plan** el agente investiga y te propone los pasos. Cuando te convenza, pulsa `Tab` para salir
  de Plan y pídele que lo haga.
- El cambio se aplica al momento, aunque el agente esté trabajando. En ese caso `Tab` se salta
  *Auto*, para no activarlo de paso; usa `Ctrl+O` si lo quieres.
- El modo no se guarda: al reabrir synapsis todos los chats empiezan en *Preguntar*.
- **Mensajes en cola:** mientras el agente trabaja puedes seguir escribiendo. Enter pone tu mensaje
  en cola (lo ves como `⏳ en cola: …`) y el agente lo lee en su siguiente paso, sin detener lo que
  hace: sirve para corregirlo o añadir algo a mitad de una tarea. Si termina antes, responde a tu
  mensaje justo después. Con Esc se detiene y los mensajes en cola se quedan en el chat.
- **`/btw <pregunta>`** es una pregunta de paso: el modelo responde en un cuadro aparte usando lo que
  hay en el chat, pero ni la pregunta ni la respuesta quedan en el chat, y el agente sigue con lo
  suyo sin enterarse. Útil para «¿qué archivo estaba tocando?» o «¿qué significa ese error?».
  Funciona también en modo chat.
- **`/undo`** (o `/deshacer`) deja los archivos que el agente editó o creó en su último turno como
  estaban antes; repítelo para ir más atrás. No necesita git. Solo cubre `edit_file` y `write_file`:
  lo que haga con comandos (`bash`) no se deshace, y se olvida al cerrar synapsis.

### Lista de tareas y git

- En tareas de 3 pasos o más, el agente lleva una **lista de tareas** (`todo`). Se ve en un **panel a
  la derecha** que se actualiza mientras trabaja: lo hecho sale tachado (`☑`), lo siguiente resaltado
  (`▸`) y lo pendiente con `☐`. El `✕` lo cierra hasta que el agente escriba una lista nueva. Si la
  ventana es estrecha, la lista se ve dentro del chat.
- Si la carpeta es un repositorio git, al empezar el chat el agente recibe la rama y un `git status`
  corto. Se toma una sola vez por chat, para que el modelo pueda reutilizar su caché.

### Seguir trabajando al cerrar

Si cierras synapsis (`Ctrl+Q`, `/salir`) mientras un agente en modo **Auto** trabaja, no se detiene:
synapsis te devuelve la terminal con un mensaje como este, y el agente sigue en segundo plano.

```
◆ synapsis sigue trabajando con 2 agentes en segundo plano.
  Se cerrará por completo cuando terminen. Para ver cómo van:

    syn --resume
```

- Lo hace otro synapsis sin pantalla (`syn --background`), que continúa esos chats desde donde se
  guardaron y **se cierra solo** cuando acaba el último. Mientras espera al modelo no gasta CPU.
- Sigue aunque cierres la ventana de la terminal.
- **Solo continúan los chats en modo Auto.** Los que piden permiso o hacen preguntas se detienen al
  cerrar: en segundo plano nadie podría responderles y no terminarían nunca. Si un agente en Auto
  pregunta algo con `ask_user`, la pregunta queda sin respuesta y decide él.
- Si un comando estaba a medias al cerrar, se corta: el agente lo sabe y lo repite si hace falta.
- Si vuelves a abrir synapsis mientras tanto, esos chats dicen `trabajando` y se actualizan solos; no
  puedes escribir en ellos hasta que terminen, pero **Esc los detiene**. Para no gastar nada,
  synapsis solo se despierta cuando hay algo que mostrar.
- Lo que el agente cambie en segundo plano no entra en `/undo`.

### Subagente `explore`

En proyectos grandes, buscar llena el contexto: leer 20 archivos para encontrar algo puede ocupar casi
todo lo que le cabe a un modelo local. Para eso el agente puede mandar a un **explorador**:

- Trabaja con su propia conversación y **solo puede leer** (`list_dir`, `glob`, `grep`, `read_file`),
  así que nunca pide permiso. Mientras busca ves lo que hace (`↳ grep /login/`).
- Al agente principal solo le llega su **informe** (archivos, líneas y la respuesta), no lo que leyó.
- Va uno a la vez, dentro de synapsis: sin procesos nuevos, y casi sin RAM de más.
- Usa el mismo modelo del chat. En `config.toml`, `explore_model = "proveedor/modelo"` elige otro
  (por ejemplo, uno barato de una API). Con Ollama conviene el mismo: otro modelo local se cargaría
  aparte y usaría más RAM.

### Preguntas del agente

Cuando hay una decisión que solo tú puedes tomar (qué enfoque, hasta dónde, una preferencia), el
agente te pregunta con `ask_user` y aparece, abajo, en lugar de la barra de escribir, un cuadro con 2
a 4 opciones:

- Pulsa el **número** de una opción, o muévete con `↑↓` y pulsa Enter. También vale un clic.
- **Escribe** para dar tu propia respuesta y pulsa Enter.
- **Esc** cierra la pregunta sin responder; el agente decide o te lo pregunta en su respuesta.

Funciona en todos los modos, también en *Plan* y *Auto*, porque preguntar no cambia nada.

### `AGENTS.md`, `CLAUDE.md` y `/init`

Si la carpeta tiene un `AGENTS.md` o un `CLAUDE.md` (o los dos), se añaden a las instrucciones del
agente. Es el sitio para contarle lo que no ve en el código: cómo se prueba, qué convenciones hay.

`/init` le da al agente el contexto del proyecto antes de pedirle nada:

- Si ya hay un `AGENTS.md` o `CLAUDE.md`, lo lee, revisa el proyecto **sin cambiar nada** y te
  resume lo que entendió (y lo que parezca desactualizado).
- Si no hay ninguno, explora el proyecto y escribe su `AGENTS.md`.

Puedes añadir notas: `/init fíjate sobre todo en la carpeta api`. Cambia el chat a modo agente si
estabas en chat.

## Sin pantalla: `syn -p`

Para scripts y tareas automáticas: una petición al agente, y la respuesta sale en la terminal.

```sh
syn -p "¿qué hace src/main.rs?"
cat error.log | syn -p "¿por qué falla?"          # lo que llega por stdin va con la petición
syn -p "arregla el test que falla" --auto         # permite editar y ejecutar sin preguntar
```

La respuesta va a la salida estándar; las herramientas que usa (`⚙ bash ls`), a la de errores. Sin
`--auto`, lo que necesitaría permiso se deniega. Usa el último modelo, u otro con `-m`. Sale con
código 1 si algo falla.

## Skills

Una skill es una carpeta con un `SKILL.md` dentro de `~/.config/synapsis/skills/`:

```markdown
---
name: resumir
description: Resume textos largos en puntos clave
---
Resume el texto del usuario en 3–5 puntos, en su idioma.
```

Úsala con `/resumir <tu texto>`. Solo se envía cuando la llamas; `/skills` las lista.

## Privacidad y datos

| Qué | Dónde |
|---|---|
| Configuración | `~/.config/synapsis/config.toml` |
| Claves de `/connect` | `~/.local/share/synapsis/auth.json` (permisos 600 en Linux y macOS) |
| Chats | `~/.local/share/synapsis/sessions/` |
| Imágenes pegadas | `~/.local/share/synapsis/images/` (se borran con su chat) |

En Windows son las mismas carpetas dentro de tu usuario: `C:\Users\<tú>\.config\synapsis`, etc.

synapsis no tiene telemetría. Solo se conecta a los proveedores que configures, a tu SearXNG
local, a las páginas que el modelo abre con `/web` y a GitHub cuando ejecutas `syn update`.

## Desarrollo

```sh
cargo run --release
cargo test                           # interfaz, ratón, formatos de cada API
cargo test -- --ignored --nocapture  # pruebas con Ollama local (TEST_MODEL=gemma4:e4b)
```

```
src/
  main.rs      argumentos y terminal      app.rs       estado, teclado, ratón
  ui.rs        dibujo y zonas clicables   markdown.rs  markdown → líneas con estilo
  agent.rs     bucle del agente           tools.rs     herramientas del agente
  connect.rs   asistente /connect         shell.rs     !comando y sudo
  images.rs    imágenes y portapapeles    mentions.rs  @archivo
  web.rs       /web                       skills.rs    skills
  session.rs   chats                      config.rs    configuración
  lang.rs      español e inglés
  llm/         openai.rs, anthropic.rs, ollama.rs, sse.rs
```

Al subir una etiqueta `vX.Y.Z`, GitHub prueba el código en Linux, macOS y Windows, lo compila y publica
los programas que descargan los instaladores (`.github/workflows/ci.yml`).

Los cambios de cada versión están en [CHANGELOG.md](CHANGELOG.md).

## Licencia

[MIT](LICENSE) © 2026 Aleksis2099
