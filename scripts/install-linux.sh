#!/usr/bin/env bash
# Install Better Basic TTS for the current user, on any Linux distribution.
#
#   scripts/install-linux.sh                 build (if needed) and install
#   scripts/install-linux.sh --uninstall     remove it again
#   scripts/install-linux.sh --prefix DIR    install somewhere else (~/.local)
#
# From a source checkout this builds with cargo first. From an unpacked
# release archive it installs the program that came with it. Nothing needs
# root; if system packages are missing, the command to install them is shown.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
prefix="${HOME}/.local"
uninstall=false

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) prefix="${2:?--prefix needs a directory}"; shift 2 ;;
    --uninstall) uninstall=true; shift ;;
    -h | --help) sed -n '2,11s/^# \{0,1\}//p' "$0"; exit 0 ;;
    *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
done

program="$prefix/bin/better-basic-tts"
desktop="$prefix/share/applications/better-basic-tts.desktop"
icon="$prefix/share/icons/hicolor/scalable/apps/better-basic-tts.svg"

if $uninstall; then
  rm -f "$program" "$desktop" "$icon"
  echo "Removed. Your settings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/better-basic-tts."
  exit 0
fi

# --- which distribution -----------------------------------------------------

distro=""
if [ -r /etc/os-release ]; then
  distro="$(. /etc/os-release && echo "${ID:-} ${ID_LIKE:-}")"
fi

# packages <what>: the command that installs what is needed to build / run.
packages() {
  case " $distro " in
    *" debian "* | *" ubuntu "*)
      [ "$1" = build ] && echo "sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev libxcb1-dev libasound2-dev libfontconfig-dev libfreetype-dev espeak-ng"
      [ "$1" = run ] && echo "sudo apt install espeak-ng libxkbcommon-x11-0 libvulkan1 mesa-vulkan-drivers" ;;
    *" fedora "* | *" rhel "*)
      [ "$1" = build ] && echo "sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libX11-devel libxcb-devel alsa-lib-devel fontconfig-devel freetype-devel espeak-ng"
      [ "$1" = run ] && echo "sudo dnf install espeak-ng libxkbcommon-x11 vulkan-loader mesa-vulkan-drivers" ;;
    *" arch "*)
      [ "$1" = build ] && echo "sudo pacman -S --needed base-devel libxkbcommon libxkbcommon-x11 wayland libx11 libxcb alsa-lib fontconfig freetype2 espeak-ng"
      [ "$1" = run ] && echo "sudo pacman -S --needed espeak-ng libxkbcommon-x11 vulkan-icd-loader" ;;
    *suse*)
      [ "$1" = build ] && echo "sudo zypper install gcc pkgconf-pkg-config libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libX11-devel libxcb-devel alsa-devel fontconfig-devel freetype2-devel espeak-ng"
      [ "$1" = run ] && echo "sudo zypper install espeak-ng libxkbcommon-x11-0 libvulkan1" ;;
    *)
      echo "your package manager (needed: ALSA, xkbcommon, xkbcommon-x11, xcb, X11, Wayland, fontconfig, freetype, espeak-ng)" ;;
  esac
  return 0
}

case " $distro " in
  *" nixos "*)
    echo "On NixOS, use the flake instead: nix profile install .#with-piper (see the README)." >&2
    exit 1 ;;
esac

# --- the program ------------------------------------------------------------

if [ -x "$here/better-basic-tts" ]; then
  # An unpacked release.
  binary="$here/better-basic-tts"
  data="$here"
  missing="$(ldd "$binary" 2>&1 | grep 'not found' || true)"
  if [ -n "$missing" ]; then
    printf 'Some system libraries are missing or too old:\n%s\n\nInstall them with:\n  %s\n' "$missing" "$(packages run)" >&2
    echo "If it is GLIBC that is too old, build from source instead (see the README)." >&2
    exit 1
  fi
else
  root="$(cd "$here/.." && pwd)"
  binary="$root/target/release/better-basic-tts"
  data="$root/packaging/linux"
  if ! command -v cargo >/dev/null; then
    echo "Rust is needed to build. Get it from https://rustup.rs or your package manager." >&2
    exit 1
  fi
  missing=""
  if command -v pkg-config >/dev/null; then
    for library in alsa xcb xkbcommon xkbcommon-x11; do
      pkg-config --exists "$library" || missing="$missing $library"
    done
  else
    missing=" pkg-config"
  fi
  if [ -n "$missing" ]; then
    printf 'Missing for the build:%s\n\nInstall what is needed with:\n  %s\n' "$missing" "$(packages build)" >&2
    exit 1
  fi
  echo "Building (the first time takes several minutes) ..."
  (cd "$root" && cargo build --release --locked -p better-basic-tts)
fi

# --- installation -----------------------------------------------------------

install -Dm755 "$binary" "$program"
install -Dm644 "$data/better-basic-tts.svg" "$icon"
mkdir -p "$(dirname "$desktop")"
# The full path, because the menu may not have ~/.local/bin on its PATH.
sed "s|^Exec=better-basic-tts|Exec=\"$program\"|" "$data/better-basic-tts.desktop" > "$desktop"
if command -v update-desktop-database >/dev/null; then
  update-desktop-database -q "$(dirname "$desktop")" || true
fi

echo "Installed $program"
case ":$PATH:" in
  *":$prefix/bin:"*) ;;
  *) echo "Note: $prefix/bin is not on your PATH; the application menu works regardless." ;;
esac
if ! command -v espeak-ng >/dev/null && ! command -v espeak >/dev/null; then
  printf 'Note: there is no voice yet. Install one with:\n  %s\n' "$(packages run)"
fi
if [ -n "${WAYLAND_DISPLAY:-}" ]; then
  case ":${XDG_CURRENT_DESKTOP:-}:" in
    *:KDE:*)
      echo "Note: keys are assigned in System Settings > Shortcuts > Add New > Application > Better Basic TTS." ;;
    *)
      echo "Note: on Wayland, bind this command to a key in your desktop's keyboard settings:"
      echo "  $program speak-selection" ;;
  esac
fi
