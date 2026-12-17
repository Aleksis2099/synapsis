# synapsis

Se ejecuta con **`syn`**. Cliente de terminal (TUI) en Rust para conversar con modelos de IA, **locales o en la nube**,
en dos modos:

- **Chat**: conversación normal.
- **Agente**: el modelo puede explorar, leer, editar archivos y ejecutar comandos en la carpeta
  de trabajo. Escribir archivos y ejecutar comandos pide tu aprobación.

Se usa con el ratón: clic en los chats, en el modelo, en los modos, en los botones, en `⧉ copiar`
y en `▸` para desplegar el razonamiento o la salida de las herramientas. La rueda desplaza la vista
y puedes arrastrar el borde del panel lateral para cambiar su ancho.

## Instalar y ejecutar

```sh
cargo install --path .     # instala el comando `syn`
syn                        # o: cargo run --release
syn --agent -C ~/mi-proyecto
syn -m ollama/gpt-oss:20b
syn -m anthropic/claude-opus-5-5
syn --help
syn --version
```

## Proveedores

### Añadir uno de forma interactiva: `/connect`

Escribe `/connect` (o elige **＋ Conectar un proveedor…** en `Ctrl+P`):

1. Elige el proveedor de la lista: OpenAI, Anthropic, OpenRouter, Gemini, Groq, DeepSeek, Mistral,
   xAI, Together, Fireworks, Cerebras, Moonshot, Hugging Face, Ollama (local o en otra máquina),
   LM Studio, llama.cpp, vLLM o **Otro compatible con OpenAI/Anthropic**.
2. Pega la API key o escribe la URL, según el caso.
3. synapsis prueba la conexión pidiendo la lista de modelos, lo guarda y te abre el selector con ellos.

`/connect openai` va directo a ese proveedor (sirve también para cambiar una clave). Las claves se
guardan en `~/.local/share/synapsis/auth.json` con permisos 600 (solo tu usuario puede leerlo), nunca
en `config.toml`. El proveedor nuevo se añade a `config.toml` sin tocar tus comentarios. Si un
servicio no tiene lista de modelos, usa **Guardar igualmente** y escribe `proveedor/modelo` en el
selector.

### A mano, en el archivo

La primera vez se crea `~/.config/synapsis/config.toml` (ruta: `syn --config-path`). Ya incluye:

| Proveedor   | Tipo        | Clave |
|-------------|-------------|-------|
| ollama      | `ollama` (API nativa, con `num_ctx`) | no hace falta |
| lmstudio    | `openai`    | no hace falta |
| anthropic   | `anthropic` | `ANTHROPIC_API_KEY` |
| openai      | `openai`    | `OPENAI_API_KEY` |
| openrouter  | `openai`    | `OPENROUTER_API_KEY` |
| gemini      | `openai`    | `GEMINI_API_KEY` |
| groq        | `openai`    | `GROQ_API_KEY` |
| deepseek    | `openai`    | `DEEPSEEK_API_KEY` |
| mistral     | `openai`    | `MISTRAL_API_KEY` |

Cualquier servidor compatible con OpenAI (llama.cpp, vLLM, LocalAI…) se añade con otro bloque
`[[providers]]` y `kind = "openai"`. Los modelos se piden a cada API al arrancar. En el selector
(`Ctrl+P`) también puedes escribir `proveedor/modelo` para usar uno que no aparezca en la lista.

## Atajos

| Tecla | Acción |
|---|---|
| Enter / Shift+Enter (o Alt+Enter, Ctrl+J) | Enviar / nueva línea |
| Tab · Ctrl+T | Cambiar entre Chat y Agente |
| Ctrl+P | Elegir modelo |
| Ctrl+N | Nuevo chat |
| Alt+↑ / Alt+↓ | Chat anterior / siguiente |
| Esc · Ctrl+C | Detener la respuesta |
| Ctrl+O | Auto-aprobar herramientas del agente en este chat |
| Ctrl+Y | Copiar la última respuesta |
| Ctrl+V | Pegar una imagen (o texto) del portapapeles |
| Ctrl+B | Mostrar u ocultar el panel lateral |
| PgUp / PgDn | Desplazar el chat |
| F1 | Ayuda |
| Ctrl+Q | Salir |

Comandos (menú con `/`): `!comando` (shell), `@archivo`, `/web <pregunta>`, `/skill <petición>`, `/connect [proveedor]`, `/skills`, `/new`, `/model`, `/chat`, `/agent`, `/auto`, `/clear`, `/cd <carpeta>`, `/quit`.

## Copiar: seleccionar con el ratón

Arrastra sobre el texto de los mensajes (o del cuadro de entrada) y al soltar **queda copiado** al
portapapeles y a la selección primaria (clic central). Si arrastras más allá del borde superior o
inferior, el chat se desplaza para seguir seleccionando. Un clic o una tecla quita el resaltado.
Los botones `⧉ copiar` copian un mensaje entero, y **Shift+arrastrar** sigue usando la selección
propia de la terminal.

## Imágenes

- **Ctrl+V** pega la imagen del portapapeles (una captura de pantalla, por ejemplo).
- **Arrastrar un archivo** a la terminal (o pegar su ruta) lo adjunta; otros archivos se etiquetan con `@`.
- `@foto.png` también adjunta la imagen.

En el texto aparece `[Imagen #1]`; si borras esa marca, la imagen no se envía. Formatos: PNG, JPEG,
WebP y GIF (máx. 20 MB). Se guarda una copia en `~/.local/share/synapsis/images/` (se borra con el
chat) y en el mensaje puedes pulsar **abrir** para verla. El modelo tiene que aceptar imágenes
(p. ej. `gemma4`, `qwen2.5vl`, `llava` en Ollama; Claude; GPT-4o y posteriores).

## Comandos: escribe `/`

Al escribir `/` aparece un menú con los comandos y tus skills. Se filtra mientras escribes; ↑↓ o la
rueda para moverte, `Tab` para completar, `Enter` (o clic) para elegir y `Esc` para cerrarlo.

## Skills

Una skill es una carpeta con un `SKILL.md` (cabecera con `name` y `description`, y las instrucciones
debajo) dentro de `~/.config/synapsis/skills/`. Para usar las que ya tienes de otros programas,
enlázalas:

```sh
mkdir -p ~/.config/synapsis/skills
ln -s ~/.claude/skills/ryoku ~/.config/synapsis/skills/
```

Se usan **solo cuando las llamas**: `/ryoku cambia el wallpaper`. Las instrucciones de la skill van
únicamente en ese mensaje; si no llamas a ninguna, no se envía nada extra al modelo. `/skills` lista
las que hay. En modo agente, el modelo puede leer los archivos que la skill menciona con `read_file`.

## Etiquetar archivos: `@`

Escribe `@` y aparece un buscador de archivos de la carpeta actual (respeta `.gitignore`). Filtra
mientras escribes; `Enter`, `Tab` o clic etiqueta el archivo. Las carpetas se abren para seguir
bajando por ellas.

```
explica @src/main.rs y compáralo con @src/app.rs
```

El contenido de los archivos etiquetados (o el listado, si es una carpeta) se envía **solo en ese
mensaje**; en el chat se ven resaltados. Los binarios no se envían y los muy grandes se recortan.

## Buscar en internet: `/web`

```
/web ¿qué novedades trae la última versión de Rust?
```

En ese mensaje el modelo recibe dos herramientas: `web_search` (busca con tu SearXNG local) y
`web_fetch` (abre una página y la convierte en texto). Funciona en modo Chat y Agente, también con
modelos locales. Sin `/web` no se envía nada extra. El contenido de las páginas se marca como no
fiable y las herramientas peligrosas siguen pidiendo aprobación.

Si SearXNG está apagado, synapsis lo arranca con `start_command`. Configuración en `config.toml`:

```toml
[web]
searxng = "http://127.0.0.1:8888"
start_command = "systemctl --user start searxng"
```

### SearXNG sin contenedores

Instalado en tu usuario (sin sudo), con un servicio de systemd de usuario que **no** arranca solo:

```
~/.local/share/searxng/{src,venv,settings.yml}
~/.config/systemd/user/searxng.service
```

- Encender / apagar: `systemctl --user start|stop searxng`
- Arrancar siempre al iniciar sesión: `systemctl --user enable searxng`
- Actualizar: `git -C ~/.local/share/searxng/src pull && uv pip install --python ~/.local/share/searxng/venv -r ~/.local/share/searxng/src/requirements.txt`
- Desinstalar: `systemctl --user stop searxng; rm -r ~/.local/share/searxng ~/.config/systemd/user/searxng.service`

## Modo shell: `!comando`

Empieza el mensaje con `!` para ejecutarlo en tu shell (bash) en la carpeta actual, sin pasar por
el modelo. La caja de texto se vuelve naranja y dice **Shell**.

```
!git status
!cargo build --release
!sudo pacman -Syu --noconfirm
!cd ~/otro-proyecto
```

- La salida aparece en vivo y queda en el chat; el modelo la ve como contexto en tu siguiente
  mensaje (por ejemplo: «¿por qué falló?»). `Esc` detiene el comando.
- **sudo**: si hace falta contraseña, synapsis la pide en un diálogo enmascarado, la comprueba y se la
  pasa a sudo con un ayudante temporal (`SUDO_ASKPASS`) en un directorio privado que se borra al
  terminar. Nunca va en variables de entorno ni al modelo, y solo se recuerda en memoria 5 minutos.
- `!cd carpeta` cambia la carpeta de trabajo (también la del agente).
- No hay terminal interactiva detrás: los programas que piden confirmación necesitan su opción
  no interactiva (`--noconfirm`, `-y`), y `vim`, `htop` o `ssh` interactivo no funcionarán aquí.

## Modo agente

Herramientas: `list_dir`, `glob`, `grep`, `read_file`, `edit_file`, `write_file`, `bash`.
Las de solo lectura se ejecutan sin preguntar; `edit_file`, `write_file` y `bash` muestran un diálogo
(con vista previa del diff o del comando) para **Permitir**, **Permitir siempre** (esa herramienta,
en ese chat) o **Denegar**. Si la carpeta tiene un `AGENTS.md` (o `CLAUDE.md`), se añade al prompt.

Varios chats pueden trabajar a la vez: el panel lateral marca con un spinner los que están
respondiendo y con ⚠ los que esperan tu aprobación.

## Datos

- Configuración: `~/.config/synapsis/config.toml`
- Claves guardadas con `/connect`: `~/.local/share/synapsis/auth.json`
- Chats: `~/.local/share/synapsis/sessions/*.json`
- Imágenes pegadas: `~/.local/share/synapsis/images/`

## Estructura

```
src/
  main.rs        argumentos, terminal, tests en vivo
  app.rs         estado, teclado, ratón, eventos
  ui.rs          dibujo y zonas clicables
  markdown.rs    markdown → líneas con estilo
  input.rs       editor multilínea
  connect.rs     asistente /connect
  shell.rs       modo shell (!comando) y sudo
  skills.rs      skills (/nombre)
  mentions.rs    @archivo
  web.rs         /web: web_search y web_fetch
  agent.rs       turno de chat / bucle del agente
  tools.rs       herramientas del agente
  session.rs     chats y su guardado
  config.rs      configuración
  llm/           openai.rs, anthropic.rs, ollama.rs, sse.rs
```

Tests: `cargo test` (interfaz y ratón); `cargo test -- --ignored --nocapture` habla con Ollama local
(`TEST_MODEL=gpt-oss:20b` para elegir otro modelo).
