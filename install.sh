#!/bin/sh
# Muvrix installer.
#
# Detects the host OS and distribution, selects the best available package
# format (or uses the format you choose with --deb, --rpm, --appimage,
# --flatpak, --macos, --windows, or --format), verifies SHA-256 checksums
# against SHA256SUMS, and installs Muvrix. Designed to be safe to re-run and
# safe by default.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --deb
#   curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --rpm
#   curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --appimage
#   curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --flatpak
#   curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --macos
#   curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --windows
#   sh install.sh [--help] [--version] [--dry-run] [--yes|-y] [--system|--user]
#                 [--format auto|flatpak|deb|rpm|appimage|macos|windows]
#                 [--flatpak|--deb|--rpm|--appimage|--macos|--windows]
#                 [--uninstall] [--release X.Y.Z] [--from-local PATH]
set -eu

PROGNAME="install.sh"
MUVRIX_REPO="RobinMillford/Muvrix"
MUVRIX_APPID="org.muvrix.Muvrix"
INSTALLER_VERSION="0.1.3"

MODE="install"
DRY_RUN=0
ASSUME_YES=0
SCOPE="user"
FORMAT="${MUVRIX_FORMAT:-auto}"
VERSION_PIN=""
FROM_LOCAL=""

die()  { printf '%s: error: %s\n' "$PROGNAME" "$*" >&2; exit 1; }
info() { printf '%s: %s\n' "$PROGNAME" "$*"; }

usage() {
  cat <<EOF
Muvrix installer $INSTALLER_VERSION

Usage: $PROGNAME [OPTIONS]

Options:
  -h, --help          Show this help
  -V, --version       Print installer version
  -n, --dry-run       Show what would happen, but do nothing
  -y, --yes           Install even if SHA256SUMS is missing (NOT recommended)
      --format FMT    Package format: auto (default), flatpak, deb, rpm, appimage, macos, windows
      --flatpak       Shortcut for --format flatpak
      --deb           Shortcut for --format deb (Debian/Ubuntu)
      --rpm           Shortcut for --format rpm (Fedora/RHEL)
      --appimage      Shortcut for --format appimage (portable Linux x86_64)
      --macos         Shortcut for --format macos (macOS .app bundle)
      --windows       Shortcut for --format windows (Windows portable .zip via Git Bash)
      --system        Install system-wide (requires administrator privileges)
      --user          Install per-user (default for Flatpak and AppImage)
      --uninstall     Remove installed Muvrix package (preserves user data)
      --release X     Install a specific release version (e.g. --release 0.1.3)
      --from-local P  Install from a local package (.flatpak/.deb/.rpm/.AppImage)
                      or from a release directory

Examples:
  curl -fsSL https://raw.githubusercontent.com/$MUVRIX_REPO/main/install.sh | sh
  curl -fsSL https://raw.githubusercontent.com/$MUVRIX_REPO/main/install.sh | sh -s -- --deb
  curl -fsSL https://raw.githubusercontent.com/$MUVRIX_REPO/main/install.sh | sh -s -- --rpm
  curl -fsSL https://raw.githubusercontent.com/$MUVRIX_REPO/main/install.sh | sh -s -- --appimage
  curl -fsSL https://raw.githubusercontent.com/$MUVRIX_REPO/main/install.sh | sh -s -- --flatpak

What it does:
  1. Detects distribution, package manager, architecture and Flatpak.
  2. Selects your requested format (--format) or auto-detects the best match:
     Flatpak if installed, otherwise .deb on Debian/Ubuntu, .rpm on
     Fedora/RHEL, or AppImage on other Linux x86_64 distributions.
  3. Downloads the artifact from the GitHub release (or uses --from-local)
     and verifies its SHA-256 checksum against SHA256SUMS.
  4. Installs Muvrix and verifies it is ready to launch.
  5. Leaves user data (~/.var/app/org.muvrix.Muvrix/, ~/.config/muvrix/,
     ~/.local/share/muvrix/) untouched on uninstall.

Security:
  - HTTPS only; no -k flags; TLS certificates always verified.
  - Every release artifact is checked against the published SHA256SUMS.
  - Fails closed if verification cannot be completed (unless --yes).
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    -V|--version) printf '%s\n' "$INSTALLER_VERSION"; exit 0 ;;
    -n|--dry-run) DRY_RUN=1 ;;
    -y|--yes) ASSUME_YES=1 ;;
    --system) SCOPE="system" ;;
    --user) SCOPE="user" ;;
    --format)
      [ $# -ge 2 ] || die "--format requires an argument (auto|flatpak|deb|rpm|appimage)"
      FORMAT="$2"; shift ;;
    --format=*) FORMAT="${1#--format=}" ;;
    --flatpak) FORMAT="flatpak" ;;
    --deb) FORMAT="deb" ;;
    --rpm) FORMAT="rpm" ;;
    --appimage) FORMAT="appimage" ;;
    --macos) FORMAT="macos" ;;
    --windows) FORMAT="windows" ;;
    --uninstall) MODE="uninstall" ;;
    --release)
      [ $# -ge 2 ] || die "--release requires a version argument (e.g. 0.1.3)"
      VERSION_PIN="$2"; shift ;;
    --release=*) VERSION_PIN="${1#--release=}" ;;
    --from-local)
      [ $# -ge 2 ] || die "--from-local requires a path argument"
      FROM_LOCAL="$2"; shift ;;
    --from-local=*) FROM_LOCAL="${1#--from-local=}" ;;
    *) die "unknown option: $1" ;;
  esac
  shift
done

case "$FORMAT" in
  auto|flatpak|deb|rpm|appimage|macos|windows) ;;
  *) die "unsupported --format '$FORMAT' (expected: auto, flatpak, deb, rpm, appimage, macos, windows)" ;;
esac

run() {
  if [ "$DRY_RUN" = "1" ]; then
    printf '[dry-run] %s\n' "$*"
  else
    "$@"
  fi
}

run_priv() {
  if [ "$(id -u)" = "0" ]; then
    run "$@"
  elif have sudo; then
    run sudo "$@"
  else
    die "this operation requires administrator privileges (root or sudo)"
  fi
}

have() { command -v "$1" >/dev/null 2>&1; }

# ---------------------------------------------------------------------------
# Detect host
# ---------------------------------------------------------------------------
host_kernel=$(uname -s 2>/dev/null || printf 'Linux')
case "$host_kernel" in
  Darwin) host_os="macos" ;;
  MINGW*|MSYS*|CYGWIN*) host_os="windows" ;;
  *) host_os="linux" ;;
esac

os_id=""
os_like=""
if [ "$host_os" = "linux" ] && [ -r /etc/os-release ]; then
  os_id=$(awk -F= '/^ID=/{print $2; exit}' /etc/os-release | tr -d '"' | tr -d '[:space:]')
  os_like=$(awk -F= '/^ID_LIKE=/{print $2; exit}' /etc/os-release | tr -d '"')
elif [ "$host_os" = "macos" ]; then
  os_id="macos"
elif [ "$host_os" = "windows" ]; then
  os_id="windows"
fi

arch=$(uname -m)
case "$arch" in
  x86_64|amd64) arch=x86_64 ;;
  aarch64|arm64) arch=aarch64 ;;
  *) die "unsupported architecture: $arch (supported: x86_64, aarch64)" ;;
esac

have_flatpak=0
if [ "$host_os" = "linux" ] && have flatpak; then
  have_flatpak=1
fi

if [ "$SCOPE" = "system" ] && [ "$host_os" != "windows" ]; then
  if [ "$(id -u)" != "0" ] && ! have sudo; then
    die "--system requires administrator privileges (root or sudo). Use --user for a per-user install."
  fi
fi

# Resolve format from --from-local file extension when provided.
if [ -n "$FROM_LOCAL" ] && [ -f "$FROM_LOCAL" ]; then
  case "$FROM_LOCAL" in
    *.flatpak) FORMAT="flatpak" ;;
    *.deb) FORMAT="deb" ;;
    *.rpm) FORMAT="rpm" ;;
    *.AppImage|*.appimage) FORMAT="appimage" ;;
    *macos*.tar.gz|*macos*.zip) FORMAT="macos" ;;
    *windows*.zip) FORMAT="windows" ;;
  esac
fi

is_debian_like() {
  have apt-get || have apt || have dpkg
}

is_fedora_like() {
  have dnf || have yum
}

can_elevate() {
  [ "$(id -u)" = "0" ] || have sudo
}

select_format() {
  if [ "$FORMAT" != "auto" ]; then
    printf '%s\n' "$FORMAT"
    return
  fi
  if [ "$host_os" = "macos" ]; then
    printf 'macos\n'
    return
  elif [ "$host_os" = "windows" ]; then
    printf 'windows\n'
    return
  fi
  if [ "$have_flatpak" = "1" ]; then
    printf 'flatpak\n'
  elif is_debian_like && can_elevate; then
    printf 'deb\n'
  elif is_fedora_like && can_elevate; then
    printf 'rpm\n'
  else
    printf 'appimage\n'
  fi
}

selected_format=$(select_format)
info "host: os=${os_id} arch=${arch} flatpak=${have_flatpak} scope=${SCOPE} format=${selected_format}"

macos_paths() {
  if [ "$SCOPE" = "system" ]; then
    MAC_APP_DIR="/Applications"
    MAC_BIN_DIR="/usr/local/bin"
  else
    MAC_APP_DIR="$HOME/Applications"
    MAC_BIN_DIR="$HOME/.local/bin"
  fi
  MAC_APP="$MAC_APP_DIR/Muvrix.app"
  MAC_CLI="$MAC_BIN_DIR/muvrix"
}

windows_paths() {
  if [ "$SCOPE" = "system" ]; then
    WIN_BASE="${PROGRAMFILES:-C:/Program Files}/Muvrix"
  else
    WIN_BASE="${LOCALAPPDATA:-$HOME/AppData/Local}/Programs/Muvrix"
  fi
  WIN_EXE="$WIN_BASE/muvrix.exe"
  WIN_BIN_DIR="$HOME/.local/bin"
  WIN_WRAPPER="$WIN_BIN_DIR/muvrix"
}

# ---------------------------------------------------------------------------
# AppImage paths
# ---------------------------------------------------------------------------
appimage_paths() {
  if [ "$SCOPE" = "system" ]; then
    AI_BIN_DIR="/usr/local/bin"
    AI_STORE_DIR="/usr/local/lib/muvrix"
    AI_APPS_DIR="/usr/local/share/applications"
    AI_ICON_DIR="/usr/local/share/icons/hicolor/256x256/apps"
  else
    AI_BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
    AI_STORE_DIR="${HOME}/.local/lib/muvrix"
    AI_APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    AI_ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
  fi
  AI_WRAPPER="$AI_BIN_DIR/muvrix"
  AI_IMAGE="$AI_STORE_DIR/Muvrix.AppImage"
  AI_DESKTOP="$AI_APPS_DIR/org.muvrix.Muvrix.desktop"
  AI_ICON="$AI_ICON_DIR/org.muvrix.Muvrix.png"
}

# ---------------------------------------------------------------------------
# Uninstall path
# ---------------------------------------------------------------------------
if [ "$MODE" = "uninstall" ]; then
  removed_any=0

  if [ "$have_flatpak" = "1" ]; then
    if [ "$FORMAT" = "auto" ] || [ "$FORMAT" = "flatpak" ]; then
      if [ "$DRY_RUN" = "1" ] || flatpak info "--$SCOPE" "$MUVRIX_APPID" >/dev/null 2>&1; then
        info "Removing $MUVRIX_APPID Flatpak ($SCOPE scope; user data in ~/.var/app/$MUVRIX_APPID is preserved)..."
        if [ "$SCOPE" = "system" ]; then
          run_priv flatpak uninstall --system -y "$MUVRIX_APPID" || true
        else
          run flatpak uninstall --user -y "$MUVRIX_APPID" || true
        fi
        if [ "$DRY_RUN" = "1" ]; then
          printf '[dry-run] would verify Flatpak installation is absent\n'
        elif flatpak info "--$SCOPE" "$MUVRIX_APPID" >/dev/null 2>&1; then
          die "uninstall reported success but the Flatpak application is still present"
        fi
        removed_any=1
      fi
    fi
  fi

  if [ "$FORMAT" = "auto" ] || [ "$FORMAT" = "deb" ]; then
    if have dpkg && dpkg -s muvrix >/dev/null 2>&1; then
      info "Removing muvrix .deb package..."
      if have apt-get; then
        run_priv apt-get remove -y muvrix
      elif have apt; then
        run_priv apt remove -y muvrix
      else
        run_priv dpkg -r muvrix
      fi
      removed_any=1
    fi
  fi

  if [ "$FORMAT" = "auto" ] || [ "$FORMAT" = "rpm" ]; then
    if have rpm && rpm -q muvrix >/dev/null 2>&1; then
      info "Removing muvrix .rpm package..."
      if have dnf; then
        run_priv dnf remove -y muvrix
      elif have yum; then
        run_priv yum remove -y muvrix
      else
        run_priv rpm -e muvrix
      fi
      removed_any=1
    fi
  fi

  if [ "$FORMAT" = "auto" ] || [ "$FORMAT" = "appimage" ]; then
    appimage_paths
    if [ -e "$AI_IMAGE" ] || [ -e "$AI_WRAPPER" ] || [ -e "$AI_DESKTOP" ]; then
      info "Removing Muvrix AppImage installation..."
      if [ "$SCOPE" = "system" ]; then
        run_priv rm -f "$AI_WRAPPER" "$AI_IMAGE" "$AI_DESKTOP" "$AI_ICON"
      else
        run rm -f "$AI_WRAPPER" "$AI_IMAGE" "$AI_DESKTOP" "$AI_ICON"
      fi
      removed_any=1
    fi
  fi

  if [ "$FORMAT" = "macos" ] || { [ "$FORMAT" = "auto" ] && [ "$host_os" = "macos" ]; }; then
    macos_paths
    if [ -e "$MAC_APP" ] || [ -L "$MAC_CLI" ]; then
      info "Removing Muvrix macOS app bundle..."
      if [ "$SCOPE" = "system" ]; then
        run_priv rm -rf "$MAC_APP"
        run_priv rm -f "$MAC_CLI"
      else
        run rm -rf "$MAC_APP"
        run rm -f "$MAC_CLI"
      fi
      removed_any=1
    fi
  fi

  if [ "$FORMAT" = "windows" ] || { [ "$FORMAT" = "auto" ] && [ "$host_os" = "windows" ]; }; then
    windows_paths
    if [ -e "$WIN_BASE" ] || [ -e "$WIN_WRAPPER" ]; then
      info "Removing Muvrix Windows installation..."
      run rm -rf "$WIN_BASE"
      run rm -f "$WIN_WRAPPER"
      removed_any=1
    fi
  fi

  if [ "$removed_any" = "0" ]; then
    info "Muvrix does not appear to be installed; nothing to uninstall."
    exit 0
  fi

  info "done. User data is preserved (~/.var/app/$MUVRIX_APPID, ~/.config/muvrix, ~/.local/share/muvrix)"
  exit 0
fi

# ---------------------------------------------------------------------------
# Format-specific prerequisites
# ---------------------------------------------------------------------------
install_flatpak_prereq() {
  pkg_install_flatpak() {
    case "$1" in
      apt-get) run_priv apt-get update && run_priv apt-get install -y flatpak ;;
      apt)     run_priv apt update && run_priv apt install -y flatpak ;;
      dnf)     run_priv dnf install -y flatpak ;;
      yum)     run_priv yum install -y flatpak ;;
      zypper)  run_priv zypper --non-interactive install flatpak ;;
      pacman)  run_priv pacman -S --needed --noconfirm flatpak ;;
      apk)     run_priv apk add flatpak ;;
      *)       die "detected package manager '$1' is not supported by this installer" ;;
    esac
  }

  if [ "$have_flatpak" = "0" ]; then
    info "Flatpak is not installed; attempting to install it..."
    found=0
    for pm in apt-get apt dnf yum zypper pacman apk; do
      if have "$pm"; then
        pkg_install_flatpak "$pm"
        found=1
        break
      fi
    done
    if [ "$found" = "0" ]; then
      die "no supported package manager found. Install Flatpak manually: https://flatpak.org/setup"
    fi
    if ! have flatpak; then
      if [ "$DRY_RUN" = "1" ]; then
        info "[dry-run] continuing without verifying flatpak presence"
      else
        die "Flatpak installation appears to have failed"
      fi
    fi
  fi
}

if [ "$selected_format" = "flatpak" ]; then
  install_flatpak_prereq
  if [ -z "$FROM_LOCAL" ] && have flatpak; then
    if ! flatpak remotes "--$SCOPE" 2>/dev/null | grep -q '^flathub\b'; then
      info "adding Flathub remote ($SCOPE scope)..."
      if [ "$SCOPE" = "system" ]; then
        run_priv flatpak remote-add --if-not-exists --system flathub https://dl.flathub.org/repo/flathub.flatpakrepo
      else
        run flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
      fi
    fi
  fi
elif [ "$selected_format" = "deb" ] || [ "$selected_format" = "rpm" ]; then
  if [ "$(id -u)" != "0" ] && ! have sudo; then
    die "installing a .$selected_format package requires administrator privileges (root or sudo). Try --appimage or --flatpak for a per-user install."
  fi
fi

# ---------------------------------------------------------------------------
# Installers per format
# ---------------------------------------------------------------------------
tmpdir=""
cleanup() {
  if [ -n "$tmpdir" ] && [ -d "$tmpdir" ]; then
    rm -rf "$tmpdir"
  fi
}
trap cleanup EXIT INT TERM

install_flatpak_bundle() {
  bundle="$1"
  info "installing from local bundle: $bundle"
  if [ "$SCOPE" = "system" ]; then
    run_priv flatpak install --system --reinstall --assumeyes "$bundle"
  else
    run flatpak install --user --reinstall --assumeyes "$bundle"
  fi
}

install_deb_package() {
  pkg_path="$1"
  info "installing Debian package: $pkg_path"
  if have apt-get; then
    run_priv apt-get update
    run_priv apt-get install -y "$pkg_path"
  elif have apt; then
    run_priv apt update
    run_priv apt install -y "$pkg_path"
  elif have dpkg; then
    run_priv dpkg -i "$pkg_path"
  else
    die "apt-get, apt, or dpkg is required to install .deb packages"
  fi
}

install_rpm_package() {
  pkg_path="$1"
  info "installing RPM package: $pkg_path"
  if have dnf; then
    run_priv dnf install -y "$pkg_path"
  elif have yum; then
    run_priv yum install -y "$pkg_path"
  elif have zypper; then
    run_priv zypper --non-interactive install --allow-unsigned-rpm "$pkg_path"
  elif have rpm; then
    run_priv rpm -Uvh "$pkg_path"
  else
    die "dnf, yum, zypper, or rpm is required to install .rpm packages"
  fi
}

install_appimage_package() {
  pkg_path="$1"
  appimage_paths
  info "installing AppImage to $AI_IMAGE (launcher: $AI_WRAPPER)..."

  if [ "$DRY_RUN" = "1" ]; then
    run mkdir -p "$AI_BIN_DIR" "$AI_STORE_DIR" "$AI_APPS_DIR"
    printf '[dry-run] install AppImage %s -> %s and launcher -> %s\n' "$pkg_path" "$AI_IMAGE" "$AI_WRAPPER"
    return 0
  fi

  if [ "$SCOPE" = "system" ]; then
    run_priv mkdir -p "$AI_BIN_DIR" "$AI_STORE_DIR" "$AI_APPS_DIR" "$AI_ICON_DIR"
    run_priv cp "$pkg_path" "$AI_IMAGE"
    run_priv chmod 755 "$AI_IMAGE"
  else
    mkdir -p "$AI_BIN_DIR" "$AI_STORE_DIR" "$AI_APPS_DIR" "$AI_ICON_DIR"
    cp "$pkg_path" "$AI_IMAGE"
    chmod 755 "$AI_IMAGE"
  fi

  need_extract_and_run=0
  if ! "$AI_IMAGE" --appimage-version >/dev/null 2>&1; then
    need_extract_and_run=1
  fi

  wrapper_tmp=$(mktemp)
  if [ "$need_extract_and_run" = "1" ]; then
    cat > "$wrapper_tmp" <<EOF
#!/bin/sh
export APPIMAGE_EXTRACT_AND_RUN=1
exec "$AI_IMAGE" "\$@"
EOF
  else
    cat > "$wrapper_tmp" <<EOF
#!/bin/sh
exec "$AI_IMAGE" "\$@"
EOF
  fi
  chmod 755 "$wrapper_tmp"

  desktop_tmp=$(mktemp)
  cat > "$desktop_tmp" <<EOF
[Desktop Entry]
Name=Muvrix
GenericName=Media Player
Comment=Modern native desktop media player with advanced video shaders and pro audio DSP
Exec=$AI_WRAPPER %U
Icon=org.muvrix.Muvrix
Terminal=false
Type=Application
Categories=AudioVideo;Player;Video;Audio;
MimeType=video/mp4;video/x-matroska;video/webm;video/x-msvideo;video/quicktime;audio/flac;audio/mpeg;audio/ogg;audio/wav;audio/aac;
StartupNotify=true
StartupWMClass=org.muvrix.Muvrix
EOF
  chmod 644 "$desktop_tmp"

  if [ "$SCOPE" = "system" ]; then
    run_priv cp "$wrapper_tmp" "$AI_WRAPPER"
    run_priv chmod 755 "$AI_WRAPPER"
    run_priv cp "$desktop_tmp" "$AI_DESKTOP"
    run_priv chmod 644 "$AI_DESKTOP"
  else
    cp "$wrapper_tmp" "$AI_WRAPPER"
    chmod 755 "$AI_WRAPPER"
    cp "$desktop_tmp" "$AI_DESKTOP"
    chmod 644 "$AI_DESKTOP"
  fi
  rm -f "$wrapper_tmp" "$desktop_tmp"
}

install_macos_package() {
  pkg_path="$1"
  macos_paths
  info "installing macOS app bundle to $MAC_APP..."
  if [ "$DRY_RUN" = "1" ]; then
    printf '[dry-run] extract %s -> %s and link %s\n' "$pkg_path" "$MAC_APP" "$MAC_CLI"
    return 0
  fi

  stage=$(mktemp -d)
  case "$pkg_path" in
    *.zip) unzip -q "$pkg_path" -d "$stage" ;;
    *) tar -xzf "$pkg_path" -C "$stage" ;;
  esac
  [ -d "$stage/Muvrix.app" ] || { rm -rf "$stage"; die "archive did not contain Muvrix.app"; }

  if [ "$SCOPE" = "system" ]; then
    run_priv mkdir -p "$MAC_APP_DIR" "$MAC_BIN_DIR"
    run_priv rm -rf "$MAC_APP"
    run_priv cp -R "$stage/Muvrix.app" "$MAC_APP"
    run_priv ln -sf "$MAC_APP/Contents/MacOS/muvrix" "$MAC_CLI"
  else
    mkdir -p "$MAC_APP_DIR" "$MAC_BIN_DIR"
    rm -rf "$MAC_APP"
    cp -R "$stage/Muvrix.app" "$MAC_APP"
    ln -sf "$MAC_APP/Contents/MacOS/muvrix" "$MAC_CLI"
  fi
  if have xattr; then
    xattr -dr com.apple.quarantine "$MAC_APP" >/dev/null 2>&1 || true
  fi
  rm -rf "$stage"
}

install_windows_package() {
  pkg_path="$1"
  windows_paths
  info "installing Windows package to $WIN_BASE..."
  if [ "$DRY_RUN" = "1" ]; then
    printf '[dry-run] extract %s -> %s and create %s\n' "$pkg_path" "$WIN_BASE" "$WIN_WRAPPER"
    return 0
  fi

  mkdir -p "$WIN_BASE" "$WIN_BIN_DIR"
  if have unzip; then
    unzip -oq "$pkg_path" -d "$WIN_BASE"
  elif have powershell.exe; then
    win_zip=$(cygpath -w "$pkg_path" 2>/dev/null || printf '%s' "$pkg_path")
    win_dest=$(cygpath -w "$WIN_BASE" 2>/dev/null || printf '%s' "$WIN_BASE")
    powershell.exe -NoProfile -NonInteractive -Command "Expand-Archive -Path '$win_zip' -DestinationPath '$win_dest' -Force"
  else
    die "unzip or powershell.exe is required to extract Windows .zip archives"
  fi

  cat > "$WIN_WRAPPER" <<EOF
#!/bin/sh
exec "$WIN_EXE" "\$@"
EOF
  chmod 755 "$WIN_WRAPPER"
}

install_artifact() {
  fmt="$1"
  artifact_path="$2"
  case "$fmt" in
    flatpak)  install_flatpak_bundle "$artifact_path" ;;
    deb)      install_deb_package "$artifact_path" ;;
    rpm)      install_rpm_package "$artifact_path" ;;
    appimage) install_appimage_package "$artifact_path" ;;
    macos)    install_macos_package "$artifact_path" ;;
    windows)  install_windows_package "$artifact_path" ;;
    *) die "internal error: unknown format $fmt" ;;
  esac
}

find_local_artifact() {
  dir="$1"
  fmt="$2"
  pattern=""
  case "$fmt" in
    flatpak)  pattern="*.flatpak" ;;
    deb)      pattern="*.deb" ;;
    rpm)      pattern="*.rpm" ;;
    appimage) pattern="*.AppImage" ;;
    macos)    pattern="*macos*.tar.gz" ;;
    windows)  pattern="*windows*.zip" ;;
  esac
  for base in "$dir" "$dir/target/packages" "$dir/target/dist"; do
    [ -d "$base" ] || continue
    for cand in "$base"/$pattern; do
      if [ -f "$cand" ]; then
        printf '%s\n' "$cand"
        return 0
      fi
    done
  done
  return 1
}

verify_checksum_file() {
  sums_file="$1"
  artifact_file="$2"
  artifact_base="${artifact_file##*/}"
  artifact_dir="${artifact_file%/*}"
  [ "$artifact_dir" != "$artifact_file" ] || artifact_dir="."

  line=$(grep -F " $artifact_base" "$sums_file" || true)
  if [ -z "$line" ]; then
    die "SHA256SUMS does not list $artifact_base -- refusing to install"
  fi
  if have sha256sum; then
    ( cd "$artifact_dir" && printf '%s\n' "$line" | sha256sum -c - >/dev/null ) ||
      die "checksum verification FAILED -- refusing to install unverified artifact"
  elif have shasum; then
    ( cd "$artifact_dir" && printf '%s\n' "$line" | shasum -a 256 -c - >/dev/null ) ||
      die "checksum verification FAILED -- refusing to install unverified artifact"
  else
    die "sha256sum or shasum is required to verify artifact checksums"
  fi
  info "checksum verified ($artifact_base)"
}

default_artifact_name() {
  fmt="$1"
  ver="${2:-$INSTALLER_VERSION}"
  ver="${ver#v}"
  mac_arch="arm64"
  if [ "$arch" = "x86_64" ]; then
    mac_arch="x86_64"
  fi
  case "$fmt" in
    flatpak)  printf 'org.muvrix.Muvrix.flatpak\n' ;;
    deb)      printf 'muvrix_%s_amd64.deb\n' "$ver" ;;
    rpm)      printf 'muvrix-%s-1.x86_64.rpm\n' "$ver" ;;
    appimage) printf 'Muvrix-%s-x86_64.AppImage\n' "$ver" ;;
    macos)    printf 'Muvrix-%s-macos-%s.tar.gz\n' "$ver" "$mac_arch" ;;
    windows)  printf 'muvrix-%s-windows-x86_64.zip\n' "$ver" ;;
  esac
}

resolve_artifact_from_sums() {
  fmt="$1"
  sums_file="$2"
  case "$fmt" in
    flatpak)  awk '$2 == "org.muvrix.Muvrix.flatpak" {print $2; exit}' "$sums_file" ;;
    deb)      awk '$2 ~ /^muvrix_.*_amd64\.deb$/ {print $2; exit}' "$sums_file" ;;
    rpm)      awk '$2 ~ /^muvrix-.*\.x86_64\.rpm$/ {print $2; exit}' "$sums_file" ;;
    appimage) awk '$2 ~ /^Muvrix-.*\.AppImage$/ {print $2; exit}' "$sums_file" ;;
    macos)
      if [ "$arch" = "aarch64" ]; then
        awk '$2 ~ /^Muvrix-.*-macos-(arm64|aarch64)\.tar\.gz$/ {print $2; exit}' "$sums_file"
      else
        awk '$2 ~ /^Muvrix-.*-macos-x86_64\.tar\.gz$/ {print $2; exit}' "$sums_file"
      fi
      ;;
    windows)  awk '$2 ~ /^muvrix-.*-windows-x86_64\.zip$/ {print $2; exit}' "$sums_file" ;;
  esac
}

# ---------------------------------------------------------------------------
# Install from local path or GitHub release
# ---------------------------------------------------------------------------
if [ -n "$FROM_LOCAL" ]; then
  [ -e "$FROM_LOCAL" ] || die "--from-local path does not exist: $FROM_LOCAL"
  if [ -f "$FROM_LOCAL" ]; then
    local_pkg="$FROM_LOCAL"
  else
    local_pkg=$(find_local_artifact "$FROM_LOCAL" "$selected_format" || true)
    [ -n "$local_pkg" ] || die "no $selected_format package found in $FROM_LOCAL"
    local_dir="${local_pkg%/*}"
    if [ -f "$local_dir/SHA256SUMS" ] && [ "$DRY_RUN" = "0" ]; then
      verify_checksum_file "$local_dir/SHA256SUMS" "$local_pkg"
    fi
  fi
  install_artifact "$selected_format" "$local_pkg"
else
  if [ "$selected_format" != "macos" ] && [ "$arch" != "x86_64" ]; then
    die "prebuilt release packages for $selected_format currently target x86_64/amd64 (detected $arch). Build from source instead: https://github.com/$MUVRIX_REPO/blob/main/docs/BUILDING.md"
  fi

  if [ -n "$VERSION_PIN" ]; then
    ver_clean="${VERSION_PIN#v}"
    release_tag="v$ver_clean"
    base_url="https://github.com/$MUVRIX_REPO/releases/download/$release_tag"
  else
    ver_clean="$INSTALLER_VERSION"
    release_tag="latest"
    base_url="https://github.com/$MUVRIX_REPO/releases/latest/download"
  fi

  fallback_name=$(default_artifact_name "$selected_format" "$ver_clean")
  sums_name="SHA256SUMS"

  if [ "$DRY_RUN" = "1" ]; then
    info "[dry-run] would download $sums_name from $base_url/$sums_name"
    info "[dry-run] would download $fallback_name ($release_tag) from $base_url/$fallback_name"
    info "[dry-run] would verify $fallback_name against $sums_name"
    install_artifact "$selected_format" "/tmp/$fallback_name"
  else
    have curl || die "curl is required for network installation"
    tmpdir=$(mktemp -d)

    info "downloading $sums_name ($release_tag)..."
    have_sums=0
    if curl -fsSL -o "$tmpdir/$sums_name" "$base_url/$sums_name"; then
      have_sums=1
    else
      if [ "$ASSUME_YES" != "1" ]; then
        die "could not download $sums_name from $base_url. The project may not have published a release for '$release_tag' yet.
       Build from source instead: https://github.com/$MUVRIX_REPO#from-source
       Or install a locally built package: $PROGNAME --from-local /path/to/checkout"
      fi
      info "warning: $sums_name not available for '$release_tag'; installing without checksum verification (--yes)"
    fi

    artifact_name=""
    if [ "$have_sums" = "1" ]; then
      artifact_name=$(resolve_artifact_from_sums "$selected_format" "$tmpdir/$sums_name" || true)
    fi
    if [ -z "$artifact_name" ]; then
      artifact_name="$fallback_name"
    fi

    info "downloading $artifact_name ($release_tag)..."
    if ! curl -fsSL -o "$tmpdir/$artifact_name" "$base_url/$artifact_name"; then
      die "could not download $artifact_name from $base_url.
       Build from source instead: https://github.com/$MUVRIX_REPO#from-source
       Or install a locally built package: $PROGNAME --from-local /path/to/checkout"
    fi

    if [ "$have_sums" = "1" ]; then
      verify_checksum_file "$tmpdir/$sums_name" "$tmpdir/$artifact_name"
    fi

    install_artifact "$selected_format" "$tmpdir/$artifact_name"
  fi
fi

# ---------------------------------------------------------------------------
# Verify install
# ---------------------------------------------------------------------------
if [ "$DRY_RUN" = "1" ]; then
  info "[dry-run] would verify installation and print how to launch"
  exit 0
fi

case "$selected_format" in
  flatpak)
    if ! have flatpak; then
      info "Flatpak not present; installation may have completed in a different way."
      exit 0
    fi
    if flatpak info "--$SCOPE" "$MUVRIX_APPID" >/dev/null 2>&1; then
      commit=$(flatpak info "--$SCOPE" "$MUVRIX_APPID" | awk '/^Commit:/{print $2; exit}')
      info "installed: $MUVRIX_APPID (commit $commit)"
      info "launch:    flatpak run $MUVRIX_APPID"
      info "or open Muvrix from your application menu"
    else
      die "installation finished but $MUVRIX_APPID is not reported as installed"
    fi
    ;;
  deb)
    if have muvrix; then
      info "installed: muvrix (.deb)"
      info "launch:    muvrix"
      info "or open Muvrix from your application menu"
    else
      die "installation finished but 'muvrix' was not found in PATH"
    fi
    ;;
  rpm)
    if have muvrix; then
      info "installed: muvrix (.rpm)"
      info "launch:    muvrix"
      info "or open Muvrix from your application menu"
    else
      die "installation finished but 'muvrix' was not found in PATH"
    fi
    ;;
  appimage)
    appimage_paths
    if [ -x "$AI_WRAPPER" ]; then
      info "installed: $AI_WRAPPER (AppImage at $AI_IMAGE)"
      case ":$PATH:" in
        *":$AI_BIN_DIR:"*) info "launch:    muvrix" ;;
        *)
          info "launch:    $AI_WRAPPER"
          info "tip:       add $AI_BIN_DIR to your PATH (export PATH=\"$AI_BIN_DIR:\$PATH\")"
          ;;
      esac
      info "or open Muvrix from your application menu"
    else
      die "installation finished but $AI_WRAPPER was not created"
    fi
    ;;
  macos)
    macos_paths
    if [ -d "$MAC_APP" ]; then
      info "installed: $MAC_APP (CLI link: $MAC_CLI)"
      info "launch:    open -a \"$MAC_APP\""
    else
      die "installation finished but $MAC_APP was not created"
    fi
    ;;
  windows)
    windows_paths
    if [ -f "$WIN_EXE" ]; then
      info "installed: $WIN_EXE (CLI wrapper: $WIN_WRAPPER)"
      info "launch:    \"$WIN_EXE\""
    else
      die "installation finished but $WIN_EXE was not created"
    fi
    ;;
esac
