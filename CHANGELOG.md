# Cambios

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
