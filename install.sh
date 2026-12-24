#!/usr/bin/env bash
# Instalador de synapsis para Linux, macOS y Windows con WSL (Windows sin WSL: install.ps1).
#
#   curl -fsSL https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.sh | bash
#   # o
#   git clone https://github.com/Aleksis2099/synapsis.git && cd synapsis && ./install.sh
#
# Opciones: --searxng  --uninstall  --purge  --help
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

# Questions read from the terminal, so they also work with `curl … | bash`.
ask() {
    local answer=""
    { printf '  %s [s/N] ' "$1" >/dev/tty; } 2>/dev/null || return 1
    read -r answer </dev/tty || true
    [[ "$answer" =~ ^[sSyY] ]]
}

usage() {
    cat <<EOF
Instalador de synapsis (comando: syn)

Uso: install.sh [opción]

  (sin opciones)  Instala o actualiza synapsis en $BIN
  --searxng       Además instala SearXNG en tu usuario (para /web)
  --uninstall     Quita el programa y el código descargado (conserva tus chats y config)
  --purge         Como --uninstall, y además borra config, claves y chats
  -h, --help      Esta ayuda

Variables: SYNAPSIS_REPO, SYNAPSIS_SRC (código, por defecto $SRC_DIR),
SYNAPSIS_PREFIX (por defecto $PREFIX, el binario va en \$PREFIX/bin).
EOF
}

# ── ready-made program ────────────────────────────────────────────────────────

is_mac() { [ "$(uname -s)" = Darwin ]; }

TMP=""
trap '[ -z "$TMP" ] || rm -rf "$TMP"' EXIT

# Nothing is replaced unless the new program runs. It is moved from the same
# folder, so this also works while syn is open.
download() {
    local target
    step "Descargando synapsis"
    case "$(uname -s)-$(uname -m)" in
        Linux-x86_64)  target=x86_64-unknown-linux-musl ;;
        Darwin-arm64)  target=aarch64-apple-darwin ;;
        Darwin-x86_64) target=x86_64-apple-darwin ;;
        MINGW*|MSYS*|CYGWIN*) die "en Windows instálalo desde PowerShell: irm https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.ps1 | iex" ;;
        *) warn "no hay un programa ya compilado para $(uname -sm); se compila aquí"; return 1 ;;
    esac
    mkdir -p "$PREFIX/bin"
    TMP="$(mktemp -d "$PREFIX/bin/.syn.XXXXXX")"
    if curl -fsSL "$RELEASES/syn-$target.tar.gz" | tar -xzf - -C "$TMP" 2>/dev/null && "$TMP/syn" --version >/dev/null &&
        mv -f "$TMP/syn" "$BIN"; then
        ok "instalado: $BIN ($("$BIN" --version))"
    else
        warn "no se pudo usar el programa ya compilado; se compila aquí"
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
    step "Comprobando dependencias"
    if is_mac; then
        # There, git and cc exist even when they are not installed.
        xcode-select -p >/dev/null 2>&1 || die "ejecuta 'xcode-select --install' y, cuando termine, repite la instalación"
        ok "herramientas de Apple"
        return
    fi
    local missing=()
    have git || missing+=(git)
    have cc || have gcc || have clang || missing+=("compilador de C (cc)")
    have curl || missing+=(curl)
    if [ ${#missing[@]} -eq 0 ]; then
        ok "git, compilador de C y curl"
        return
    fi
    warn "Faltan: ${missing[*]}"
    local cmd
    cmd="$(distro_install_cmd)"
    if [ -z "$cmd" ]; then
        die "instálalos con el gestor de paquetes de tu distribución y vuelve a ejecutar el instalador"
    fi
    printf '  Se pueden instalar con:\n    %s\n' "$cmd"
    if ask "¿Ejecutarlo ahora?"; then
        eval "$cmd"
    else
        die "instálalos y vuelve a ejecutar el instalador"
    fi
}

# ── Rust ──────────────────────────────────────────────────────────────────────

version_ge() { [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n1)" = "$2" ]; }

check_rust() {
    step "Comprobando Rust"
    if ! have cargo && [ -x "$HOME/.cargo/bin/cargo" ]; then
        export PATH="$HOME/.cargo/bin:$PATH"
    fi
    if ! have cargo; then
        warn "No se encontró Rust (cargo)."
        echo "  Se puede instalar en tu usuario con rustup (https://rustup.rs)."
        if ask "¿Instalar Rust ahora?"; then
            curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
            export PATH="$HOME/.cargo/bin:$PATH"
        else
            die "synapsis se compila con Rust; instálalo y vuelve a ejecutar el instalador"
        fi
    fi
    local v
    v="$(rustc --version | awk '{print $2}')"
    if ! version_ge "$v" "$MIN_RUST"; then
        warn "Rust $v es antiguo (hace falta $MIN_RUST o más)."
        if have rustup; then
            rustup update stable
            v="$(rustc --version | awk '{print $2}')"
        else
            die "actualiza Rust con el gestor de paquetes de tu distribución"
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
    step "Código fuente"
    local here
    if here="$(local_checkout)"; then
        SRC="$here"
        ok "usando esta copia: $SRC"
        return
    fi
    SRC="$SRC_DIR"
    if [ -d "$SRC/.git" ]; then
        git -C "$SRC" pull --ff-only --quiet
        ok "actualizado en $SRC"
    else
        mkdir -p "$(dirname "$SRC")"
        git clone --depth 1 --quiet "$REPO_URL" "$SRC"
        ok "descargado en $SRC"
    fi
}

build() {
    step "Compilando (la primera vez tarda unos minutos)"
    cargo install --path "$SRC" --root "$PREFIX" --locked --force --quiet
    ok "instalado: $BIN ($("$BIN" --version))"
}

# ── PATH and optional tools ───────────────────────────────────────────────────

check_path() {
    case ":$PATH:" in
        *":$PREFIX/bin:"*) return ;;
    esac
    warn "$PREFIX/bin no está en tu PATH, así que 'syn' aún no se encuentra."
    case "${SHELL##*/}" in
        zsh)  echo "  Añádelo con:  echo 'export PATH=\"$PREFIX/bin:\$PATH\"' >> ~/.zshrc && source ~/.zshrc" ;;
        fish) echo "  Añádelo con:  fish_add_path $PREFIX/bin" ;;
        *)    echo "  Añádelo con:  echo 'export PATH=\"$PREFIX/bin:\$PATH\"' >> ~/.bashrc && source ~/.bashrc" ;;
    esac
}

optional_tools() {
    step "Opcional"
    if is_mac || have wl-copy || have xclip; then
        ok "portapapeles (copiar texto y pegar imágenes)"
    else
        warn "instala wl-clipboard (Wayland) o xclip (X11) para copiar y pegar imágenes"
    fi
    if have ollama; then
        ok "Ollama (modelos locales)"
    else
        warn "para modelos locales instala Ollama: https://ollama.com/download"
    fi
    if [ -d "$SEARXNG_DIR/src" ]; then
        ok "SearXNG (búsqueda web con /web)"
    else
        echo "  ${DIM}· /web necesita SearXNG: vuelve a ejecutar con --searxng para instalarlo${RST}"
    fi
}

# ── SearXNG (optional, for /web) ──────────────────────────────────────────────

install_searxng() {
    step "SearXNG (búsqueda web local para /web)"
    have python3 || have uv || die "SearXNG necesita Python 3 (o uv)"
    have git || die "SearXNG necesita git"
    if [ -d "$SEARXNG_DIR/src/.git" ]; then
        git -C "$SEARXNG_DIR/src" pull --ff-only --quiet
        ok "código actualizado"
    else
        mkdir -p "$SEARXNG_DIR"
        git clone --depth 1 --quiet https://github.com/searxng/searxng.git "$SEARXNG_DIR/src"
        ok "descargado en $SEARXNG_DIR/src"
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
    ok "entorno de Python listo"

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
        ok "configuración en $settings (solo escucha en 127.0.0.1:8888)"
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
        ok "servicio de usuario 'searxng' (no arranca solo: synapsis lo enciende al usar /web)"
        echo "  ${DIM}· encender/apagar: systemctl --user start|stop searxng${RST}"
        echo "  ${DIM}· arrancar al iniciar sesión: systemctl --user enable searxng${RST}"
    else
        warn "sin systemd: para que synapsis lo encienda, pon esto en [web] de $CONFIG_DIR/synapsis/config.toml"
        echo "    start_command = \"SEARXNG_SETTINGS_PATH='$settings' nohup '$py' -m searx.webapp >/dev/null 2>&1 &\""
    fi
}

# ── uninstall ─────────────────────────────────────────────────────────────────

uninstall() {
    local purge="$1"
    step "Desinstalando synapsis"
    if have cargo && cargo install --list --root "$PREFIX" 2>/dev/null | grep -q '^synapsis '; then
        cargo uninstall --quiet --root "$PREFIX" synapsis
    else
        rm -f "$BIN"
    fi
    ok "quitado $BIN"
    if [ -d "$SRC_DIR/.git" ]; then
        rm -rf "$SRC_DIR"
        ok "borrado el código en $SRC_DIR"
    fi
    if [ "$purge" = 1 ]; then
        echo "  Se borrarán tu configuración, claves de API, chats e imágenes:"
        echo "    $CONFIG_DIR/synapsis  $DATA_DIR/synapsis"
        if ask "¿Seguro?"; then
            rm -rf "$CONFIG_DIR/synapsis" "$DATA_DIR/synapsis"
            ok "datos borrados"
        fi
    else
        echo "  ${DIM}· tus chats y configuración siguen en $DATA_DIR/synapsis y $CONFIG_DIR/synapsis (--purge los borra)${RST}"
    fi
    if [ -d "$SEARXNG_DIR" ]; then
        echo "  ${DIM}· SearXNG sigue instalado; para quitarlo:${RST}"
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
        -h|--help) usage; exit 0 ;;
        --uninstall) uninstall 0; exit 0 ;;
        --purge) uninstall 1; exit 0 ;;
        --searxng) searxng=1 ;;
        "") ;;
        *) usage; die "opción desconocida: $1" ;;
    esac
    if local_checkout >/dev/null || ! download; then
        check_system_deps
        check_rust
        get_source
        build
    fi
    if [ "$searxng" = 1 ]; then install_searxng; fi
    optional_tools
    check_path
    echo
    printf '%s¡Listo!%s Ejecuta %ssyn%s y usa %s/connect%s para añadir un proveedor.\n' "$GRN$B" "$RST" "$B" "$RST" "$B" "$RST"
    echo "Actualizar más tarde: syn update"
}

main "$@"
