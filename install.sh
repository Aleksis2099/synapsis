#!/usr/bin/env bash
# Instalador de synapsis para Linux, macOS y Windows con WSL (Windows sin WSL: install.ps1).
# synapsis installer for Linux, macOS and Windows with WSL (Windows without WSL: install.ps1).
#
#   curl -fsSL https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.sh | bash
#   # o / or
#   git clone https://github.com/Aleksis2099/synapsis.git && cd synapsis && ./install.sh
#
# Opciones / options: --searxng  --uninstall  --purge  --help
# Descarga el programa ya compilado. Lo compila aquí si se ejecuta desde una copia
# del código o si no hay uno hecho para este equipo. Todo se instala en tu usuario;
# solo al compilar puede hacer falta sudo para instalar git o el compilador de C,
# y siempre pregunta antes.

set -euo pipefail

REPO_URL="${SYNAPSIS_REPO:-https://github.com/Aleksis2099/synapsis.git}"
RELEASES="${SYNAPSIS_RELEASES:-https://github.com/Aleksis2099/synapsis/releases/latest/download}"
SRC_DIR="${SYNAPSIS_SRC:-$HOME/.local/src/synapsis}"
PREFIX="${SYNAPSIS_PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin/syn"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}"
SEARXNG_DIR="$DATA_DIR/searxng"
MIN_RUST="1.89"

if [ -t 1 ]; then
    B=$'\e[1m' DIM=$'\e[2m' RED=$'\e[31m' GRN=$'\e[32m' YEL=$'\e[33m' BLU=$'\e[34m' RST=$'\e[0m'
else
    B="" DIM="" RED="" GRN="" YEL="" BLU="" RST=""
fi
step() { printf '%s==>%s %s%s%s\n' "$BLU" "$RST" "$B" "$*" "$RST"; }
ok()   { printf '  %s✓%s %s\n' "$GRN" "$RST" "$*"; }
warn() { printf '  %s!%s %s\n' "$YEL" "$RST" "$*"; }
die()  { printf '%serror:%s %s\n' "$RED" "$RST" "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

# ── language ──────────────────────────────────────────────────────────────────

# The text in the chosen language: t 'en español' 'in English'.
t() { if [ "${SYN_LANG:-es}" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

# Questions read from the terminal, so they also work with `curl … | bash`.
ask() {
    local answer=""
    { printf '  %s %s ' "$1" "$(t '[s/N]' '[y/N]')" >/dev/tty; } 2>/dev/null || return 1
    read -r answer </dev/tty || true
    [[ "$answer" =~ ^[sSyY] ]]
}

# The language synapsis already uses, if one was chosen.
saved_lang() {
    local state="$DATA_DIR/synapsis/state.json"
    [ -f "$state" ] || return 1
    grep -o '"language": *"[a-z]*"' "$state" | grep -o '"[a-z]*"$' | tr -d '"' | grep -E '^(es|en)$'
}

# SYN_LANG chooses it; else the one synapsis already has; else, on a first
# install with a terminal, a question that suggests the system's language.
choose_lang() {
    ASKED_LANG=0
    case "${SYN_LANG:-}" in es|en) return ;; esac
    if SYN_LANG="$(saved_lang)"; then return; fi
    case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in
        es*) SYN_LANG=es ;;
        *) SYN_LANG=en ;;
    esac
    [ -e "$BIN" ] && return
    local suggested=1 answer=""
    [ "$SYN_LANG" = en ] && suggested=2
    { printf '\n  Idioma / Language:  1) Español  2) English  [%s] ' "$suggested" >/dev/tty; } 2>/dev/null || return 0
    read -r answer </dev/tty || true
    case "${answer:-$suggested}" in
        1|es*|Es*) SYN_LANG=es ;;
        2|en*|En*) SYN_LANG=en ;;
    esac
    ASKED_LANG=1
}

usage() {
    if [ "${SYN_LANG:-es}" = en ]; then
        cat <<EOF
synapsis installer (command: syn)

Usage: install.sh [option]

  (no options)    Install or update synapsis in $BIN
  --searxng       Also install SearXNG in your user (for /web)
  --uninstall     Remove the program and the downloaded code (keeps your chats and config)
  --purge         Like --uninstall, and also delete config, keys and chats
  -h, --help      This help

Variables: SYNAPSIS_REPO, SYNAPSIS_SRC (code, by default $SRC_DIR),
SYNAPSIS_PREFIX (by default $PREFIX, the program goes in \$PREFIX/bin),
SYN_LANG (es or en).
EOF
    else
        cat <<EOF
Instalador de synapsis (comando: syn)

Uso: install.sh [opción]

  (sin opciones)  Instala o actualiza synapsis en $BIN
  --searxng       Además instala SearXNG en tu usuario (para /web)
  --uninstall     Quita el programa y el código descargado (conserva tus chats y config)
  --purge         Como --uninstall, y además borra config, claves y chats
  -h, --help      Esta ayuda

Variables: SYNAPSIS_REPO, SYNAPSIS_SRC (código, por defecto $SRC_DIR),
SYNAPSIS_PREFIX (por defecto $PREFIX, el binario va en \$PREFIX/bin),
SYN_LANG (es o en).
EOF
    fi
}

# ── ready-made program ────────────────────────────────────────────────────────

is_mac() { [ "$(uname -s)" = Darwin ]; }

TMP=""
trap '[ -z "$TMP" ] || rm -rf "$TMP"' EXIT

# Nothing is replaced unless the new program runs. It is moved from the same
# folder, so this also works while syn is open.
download() {
    local target
    step "$(t 'Descargando synapsis' 'Downloading synapsis')"
    case "$(uname -s)-$(uname -m)" in
        Linux-x86_64)  target=x86_64-unknown-linux-musl ;;
        Darwin-arm64)  target=aarch64-apple-darwin ;;
        Darwin-x86_64) target=x86_64-apple-darwin ;;
        MINGW*|MSYS*|CYGWIN*) die "$(t 'en Windows instálalo desde PowerShell' 'on Windows, install it from PowerShell'): irm https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.ps1 | iex" ;;
        *) warn "$(t "no hay un programa ya compilado para $(uname -sm); se compila aquí" "there is no ready-made program for $(uname -sm); it is built here")"; return 1 ;;
    esac
    mkdir -p "$PREFIX/bin"
    TMP="$(mktemp -d "$PREFIX/bin/.syn.XXXXXX")"
    if curl -fsSL "$RELEASES/syn-$target.tar.gz" | tar -xzf - -C "$TMP" 2>/dev/null && "$TMP/syn" --version >/dev/null &&
        mv -f "$TMP/syn" "$BIN"; then
        ok "$(t 'instalado' 'installed'): $BIN ($("$BIN" --version))"
    else
        warn "$(t 'no se pudo usar el programa ya compilado; se compila aquí' "the ready-made program couldn't be used; it is built here")"
        return 1
    fi
}

# ── system packages ───────────────────────────────────────────────────────────

distro_install_cmd() {
    local id=""
    if [ -r /etc/os-release ]; then
        id="$(. /etc/os-release; echo "${ID:-} ${ID_LIKE:-}")"
    fi
    case "$id" in
        *arch*|*manjaro*|*endeavouros*) echo "sudo pacman -S --needed git base-devel curl" ;;
        *debian*|*ubuntu*|*mint*|*pop*) echo "sudo apt install -y git build-essential curl" ;;
        *fedora*|*rhel*|*centos*)       echo "sudo dnf install -y git gcc curl" ;;
        *suse*)                         echo "sudo zypper install -y git gcc curl" ;;
        *alpine*)                       echo "sudo apk add git build-base curl" ;;
        *void*)                         echo "sudo xbps-install -S git base-devel curl" ;;
        *)                              echo "" ;;
    esac
}

check_system_deps() {
    step "$(t 'Comprobando dependencias' 'Checking dependencies')"
    if is_mac; then
        # There, git and cc exist even when they are not installed.
        xcode-select -p >/dev/null 2>&1 || die "$(t "ejecuta 'xcode-select --install' y, cuando termine, repite la instalación" "run 'xcode-select --install' and, when it finishes, install again")"
        ok "$(t 'herramientas de Apple' "Apple's tools")"
        return
    fi
    local missing=()
    have git || missing+=(git)
    have cc || have gcc || have clang || missing+=("$(t 'compilador de C (cc)' 'C compiler (cc)')")
    have curl || missing+=(curl)
    if [ ${#missing[@]} -eq 0 ]; then
        ok "$(t 'git, compilador de C y curl' 'git, C compiler and curl')"
        return
    fi
    warn "$(t 'Faltan' 'Missing'): ${missing[*]}"
    local cmd
    cmd="$(distro_install_cmd)"
    if [ -z "$cmd" ]; then
        die "$(t 'instálalos con el gestor de paquetes de tu distribución y vuelve a ejecutar el instalador' "install them with your distribution's package manager and run the installer again")"
    fi
    printf '  %s\n    %s\n' "$(t 'Se pueden instalar con:' 'They can be installed with:')" "$cmd"
    if ask "$(t '¿Ejecutarlo ahora?' 'Run it now?')"; then
        eval "$cmd"
    else
        die "$(t 'instálalos y vuelve a ejecutar el instalador' 'install them and run the installer again')"
    fi
}

# ── Rust ──────────────────────────────────────────────────────────────────────

version_ge() { [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n1)" = "$2" ]; }

check_rust() {
    step "$(t 'Comprobando Rust' 'Checking Rust')"
    if ! have cargo && [ -x "$HOME/.cargo/bin/cargo" ]; then
        export PATH="$HOME/.cargo/bin:$PATH"
    fi
    if ! have cargo; then
        warn "$(t 'No se encontró Rust (cargo).' 'Rust (cargo) was not found.')"
        echo "  $(t 'Se puede instalar en tu usuario con rustup' 'It can be installed in your user with rustup') (https://rustup.rs)."
        if ask "$(t '¿Instalar Rust ahora?' 'Install Rust now?')"; then
            curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
            export PATH="$HOME/.cargo/bin:$PATH"
        else
            die "$(t 'synapsis se compila con Rust; instálalo y vuelve a ejecutar el instalador' 'synapsis is built with Rust; install it and run the installer again')"
        fi
    fi
    local v
    v="$(rustc --version | awk '{print $2}')"
    if ! version_ge "$v" "$MIN_RUST"; then
        warn "$(t "Rust $v es antiguo (hace falta $MIN_RUST o más)." "Rust $v is old ($MIN_RUST or newer is needed).")"
        if have rustup; then
            rustup update stable
            v="$(rustc --version | awk '{print $2}')"
        else
            die "$(t 'actualiza Rust con el gestor de paquetes de tu distribución' "update Rust with your distribution's package manager")"
        fi
    fi
    ok "Rust $v"
}

# ── source code ───────────────────────────────────────────────────────────────

# If the script runs from a clone of the repository, build that clone. Not when
# it comes from a pipe (`curl … | bash`, `syn update`): then there is no script file.
local_checkout() {
    local here
    [ -f "${BASH_SOURCE[0]:-}" ] || return 1
    here="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" 2>/dev/null && pwd)" || return 1
    [ -f "$here/Cargo.toml" ] && grep -q '^name = "synapsis"' "$here/Cargo.toml" && echo "$here"
}

get_source() {
    step "$(t 'Código fuente' 'Source code')"
    local here
    if here="$(local_checkout)"; then
        SRC="$here"
        ok "$(t 'usando esta copia' 'using this copy'): $SRC"
        return
    fi
    SRC="$SRC_DIR"
    if [ -d "$SRC/.git" ]; then
        git -C "$SRC" pull --ff-only --quiet
        ok "$(t 'actualizado en' 'updated in') $SRC"
    else
        mkdir -p "$(dirname "$SRC")"
        git clone --depth 1 --quiet "$REPO_URL" "$SRC"
        ok "$(t 'descargado en' 'downloaded to') $SRC"
    fi
}

build() {
    step "$(t 'Compilando (la primera vez tarda unos minutos)' 'Building (the first time takes a few minutes)')"
    cargo install --path "$SRC" --root "$PREFIX" --locked --force --quiet
    ok "$(t 'instalado' 'installed'): $BIN ($("$BIN" --version))"
}

# ── PATH and optional tools ───────────────────────────────────────────────────

check_path() {
    case ":$PATH:" in
        *":$PREFIX/bin:"*) return ;;
    esac
    warn "$(t "$PREFIX/bin no está en tu PATH, así que 'syn' aún no se encuentra." "$PREFIX/bin is not in your PATH, so 'syn' isn't found yet.")"
    local add
    add="$(t 'Añádelo con:' 'Add it with:')"
    case "${SHELL##*/}" in
        zsh)  echo "  $add  echo 'export PATH=\"$PREFIX/bin:\$PATH\"' >> ~/.zshrc && source ~/.zshrc" ;;
        fish) echo "  $add  fish_add_path $PREFIX/bin" ;;
        *)    echo "  $add  echo 'export PATH=\"$PREFIX/bin:\$PATH\"' >> ~/.bashrc && source ~/.bashrc" ;;
    esac
}

optional_tools() {
    step "$(t 'Opcional' 'Optional')"
    if is_mac || have wl-copy || have xclip; then
        ok "$(t 'portapapeles (copiar texto y pegar imágenes)' 'clipboard (copy text and paste images)')"
    else
        warn "$(t 'instala wl-clipboard (Wayland) o xclip (X11) para copiar y pegar imágenes' 'install wl-clipboard (Wayland) or xclip (X11) to copy and paste images')"
    fi
    if have ollama; then
        ok "$(t 'Ollama (modelos locales)' 'Ollama (local models)')"
    else
        warn "$(t 'para modelos locales instala Ollama' 'for local models install Ollama'): https://ollama.com/download"
    fi
    if [ -d "$SEARXNG_DIR/src" ]; then
        ok "$(t 'SearXNG (búsqueda web con /web)' 'SearXNG (web search with /web)')"
    else
        echo "  ${DIM}· $(t '/web necesita SearXNG: vuelve a ejecutar con --searxng para instalarlo' '/web needs SearXNG: run again with --searxng to install it')${RST}"
    fi
}

# ── SearXNG (optional, for /web) ──────────────────────────────────────────────

install_searxng() {
    step "$(t 'SearXNG (búsqueda web local para /web)' 'SearXNG (local web search for /web)')"
    have python3 || have uv || die "$(t 'SearXNG necesita Python 3 (o uv)' 'SearXNG needs Python 3 (or uv)')"
    have git || die "$(t 'SearXNG necesita git' 'SearXNG needs git')"
    if [ -d "$SEARXNG_DIR/src/.git" ]; then
        git -C "$SEARXNG_DIR/src" pull --ff-only --quiet
        ok "$(t 'código actualizado' 'code updated')"
    else
        mkdir -p "$SEARXNG_DIR"
        git clone --depth 1 --quiet https://github.com/searxng/searxng.git "$SEARXNG_DIR/src"
        ok "$(t 'descargado en' 'downloaded to') $SEARXNG_DIR/src"
    fi

    local py="$SEARXNG_DIR/venv/bin/python"
    if have uv; then
        [ -x "$py" ] || uv venv --quiet --python 3.12 "$SEARXNG_DIR/venv"
        uv pip install --quiet --python "$py" setuptools wheel -r "$SEARXNG_DIR/src/requirements.txt"
        uv pip install --quiet --python "$py" --no-build-isolation -e "$SEARXNG_DIR/src"
    else
        [ -x "$py" ] || python3 -m venv "$SEARXNG_DIR/venv"
        "$py" -m pip install --quiet -U pip setuptools wheel
        "$py" -m pip install --quiet -r "$SEARXNG_DIR/src/requirements.txt"
        "$py" -m pip install --quiet --no-build-isolation -e "$SEARXNG_DIR/src"
    fi
    ok "$(t 'entorno de Python listo' 'Python environment ready')"

    local settings="$SEARXNG_DIR/settings.yml"
    if [ ! -f "$settings" ]; then
        local secret
        secret="$("$py" -c 'import secrets; print(secrets.token_hex(32))')"
        (umask 077; cat >"$settings" <<EOF
# SearXNG para synapsis: solo local, salida JSON, sin extras.
use_default_settings: true
general:
  instance_name: "synapsis-search"
  enable_metrics: false
server:
  secret_key: "$secret"
  bind_address: "127.0.0.1"
  port: 8888
  limiter: false
  public_instance: false
  image_proxy: false
  method: "GET"
search:
  safe_search: 0
  formats:
    - html
    - json
ui:
  static_use_hash: true
EOF
        )
        ok "$(t 'configuración en' 'settings in') $settings ($(t 'solo escucha en' 'it only listens on') 127.0.0.1:8888)"
    fi

    if have systemctl; then
        local unit="$CONFIG_DIR/systemd/user/searxng.service"
        mkdir -p "$(dirname "$unit")"
        cat >"$unit" <<EOF
[Unit]
Description=SearXNG local (buscador para synapsis)
After=network-online.target

[Service]
Environment=SEARXNG_SETTINGS_PATH=$settings
WorkingDirectory=$SEARXNG_DIR/src
ExecStart=$py -m searx.webapp
Restart=on-failure
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/tmp

[Install]
WantedBy=default.target
EOF
        systemctl --user daemon-reload || true
        ok "$(t "servicio de usuario 'searxng' (no arranca solo: synapsis lo enciende al usar /web)" "user service 'searxng' (it doesn't start by itself: synapsis turns it on when you use /web)")"
        echo "  ${DIM}· $(t 'encender/apagar' 'turn on/off'): systemctl --user start|stop searxng${RST}"
        echo "  ${DIM}· $(t 'arrancar al iniciar sesión' 'start when you log in'): systemctl --user enable searxng${RST}"
    else
        warn "$(t "sin systemd: para que synapsis lo encienda, pon esto en [web] de $CONFIG_DIR/synapsis/config.toml" "no systemd: for synapsis to turn it on, put this in [web] of $CONFIG_DIR/synapsis/config.toml")"
        echo "    start_command = \"SEARXNG_SETTINGS_PATH='$settings' nohup '$py' -m searx.webapp >/dev/null 2>&1 &\""
    fi
}

# ── uninstall ─────────────────────────────────────────────────────────────────

uninstall() {
    local purge="$1"
    step "$(t 'Desinstalando synapsis' 'Uninstalling synapsis')"
    if have cargo && cargo install --list --root "$PREFIX" 2>/dev/null | grep -q '^synapsis '; then
        cargo uninstall --quiet --root "$PREFIX" synapsis
    else
        rm -f "$BIN"
    fi
    ok "$(t 'quitado' 'removed') $BIN"
    if [ -d "$SRC_DIR/.git" ]; then
        rm -rf "$SRC_DIR"
        ok "$(t 'borrado el código en' 'deleted the code in') $SRC_DIR"
    fi
    if [ "$purge" = 1 ]; then
        echo "  $(t 'Se borrarán tu configuración, claves de API, chats e imágenes:' 'This deletes your configuration, API keys, chats and images:')"
        echo "    $CONFIG_DIR/synapsis  $DATA_DIR/synapsis"
        if ask "$(t '¿Seguro?' 'Sure?')"; then
            rm -rf "$CONFIG_DIR/synapsis" "$DATA_DIR/synapsis"
            ok "$(t 'datos borrados' 'data deleted')"
        fi
    else
        echo "  ${DIM}· $(t "tus chats y configuración siguen en $DATA_DIR/synapsis y $CONFIG_DIR/synapsis (--purge los borra)" "your chats and configuration stay in $DATA_DIR/synapsis and $CONFIG_DIR/synapsis (--purge deletes them)")${RST}"
    fi
    if [ -d "$SEARXNG_DIR" ]; then
        echo "  ${DIM}· $(t 'SearXNG sigue instalado; para quitarlo:' 'SearXNG is still installed; to remove it:')${RST}"
        if have systemctl; then
            echo "    systemctl --user disable --now searxng; rm -rf $SEARXNG_DIR $CONFIG_DIR/systemd/user/searxng.service"
        else
            echo "    rm -rf $SEARXNG_DIR"
        fi
    fi
}

# ── main ──────────────────────────────────────────────────────────────────────

main() {
    local searxng=0
    case "${1:-}" in
        -h|--help) choose_lang_quiet; usage; exit 0 ;;
        --uninstall) choose_lang_quiet; uninstall 0; exit 0 ;;
        --purge) choose_lang_quiet; uninstall 1; exit 0 ;;
        --searxng) searxng=1 ;;
        "") ;;
        *) choose_lang_quiet; usage; die "$(t 'opción desconocida' 'unknown option'): $1" ;;
    esac
    choose_lang
    if local_checkout >/dev/null || ! download; then
        check_system_deps
        check_rust
        get_source
        build
    fi
    # The language chosen here, for synapsis too (an update keeps the one it had).
    if [ "$ASKED_LANG" = 1 ] || ! saved_lang >/dev/null; then
        "$BIN" --language "$SYN_LANG" >/dev/null 2>&1 || true
    fi
    if [ "$searxng" = 1 ]; then install_searxng; fi
    optional_tools
    check_path
    echo
    printf '%s%s%s %s %ssyn%s %s %s/connect%s %s\n' "$GRN$B" "$(t '¡Listo!' 'Done!')" "$RST" "$(t 'Ejecuta' 'Run')" "$B" "$RST" \
        "$(t 'y usa' 'and use')" "$B" "$RST" "$(t 'para añadir un proveedor.' 'to add a provider.')"
    echo "$(t 'Actualizar más tarde' 'Update later'): syn update"
}

# For --help and the like: no question, only what is already known.
choose_lang_quiet() {
    case "${SYN_LANG:-}" in es|en) return ;; esac
    SYN_LANG="$(saved_lang)" && return
    case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in es*) SYN_LANG=es ;; *) SYN_LANG=en ;; esac
}

main "$@"
