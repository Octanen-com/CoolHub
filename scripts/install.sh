#!/usr/bin/env bash
# Install Coolhub for the current user (no sudo):
#   binary    ~/.local/bin/coolhub
#   menu      ~/.local/share/applications/coolhub.desktop
#   icon      ~/.local/share/icons/hicolor/*/apps/coolhub.png
#   autostart ~/.config/autostart/coolhub.desktop   (starts in the tray)
#
# Usage:  scripts/install.sh            build (if needed) and install
#         scripts/install.sh --uninstall
# Your settings in ~/.config/coolhub are kept either way.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$HOME/.local/bin/coolhub"
APPS="$HOME/.local/share/applications/coolhub.desktop"
AUTOSTART="$HOME/.config/autostart/coolhub.desktop"
ICONS="$HOME/.local/share/icons/hicolor"

if [[ "${1:-}" == "--uninstall" ]]; then
  pkill -x coolhub 2>/dev/null || true
  rm -f -- "$BIN" "$APPS" "$AUTOSTART"
  for size in 32x32 64x64 128x128 256x256; do
    rm -f -- "$ICONS/$size/apps/coolhub.png"
  done
  echo "Coolhub uninstalled. Settings kept in ~/.config/coolhub."
  exit 0
fi

RELEASE="$ROOT/src-tauri/target/release/coolhub"
if [[ ! -x "$RELEASE" ]]; then
  echo "Building Coolhub (release)…"
  (cd "$ROOT" && npm run tauri build -- --no-bundle)
fi

# Stop a running copy so the binary can be replaced.
pkill -x coolhub 2>/dev/null && sleep 1 || true

install -Dm755 "$RELEASE" "$BIN"
install -Dm644 "$ROOT/src-tauri/icons/32x32.png" "$ICONS/32x32/apps/coolhub.png"
install -Dm644 "$ROOT/src-tauri/icons/64x64.png" "$ICONS/64x64/apps/coolhub.png"
install -Dm644 "$ROOT/src-tauri/icons/128x128.png" "$ICONS/128x128/apps/coolhub.png"
install -Dm644 "$ROOT/src-tauri/icons/128x128@2x.png" "$ICONS/256x256/apps/coolhub.png"

desktop_entry() {
  cat <<EOF
[Desktop Entry]
Type=Application
Name=Coolhub
GenericName=Cooling & Lighting Control
Comment=Fan curves, presets, RGB lighting and the Kraken LCD
Exec=$BIN $1
Icon=coolhub
Terminal=false
Categories=System;Monitor;Settings;
Keywords=fan;cooling;rgb;nzxt;kraken;lcd;temperature;
StartupWMClass=coolhub
EOF
}

mkdir -p "$(dirname "$APPS")" "$(dirname "$AUTOSTART")"
desktop_entry "" > "$APPS"
{ desktop_entry "--hidden"; echo "X-GNOME-Autostart-enabled=true"; } > "$AUTOSTART"

update-desktop-database "$(dirname "$APPS")" 2>/dev/null || true
gtk-update-icon-cache -q "$ICONS" 2>/dev/null || true

echo "Coolhub installed:"
echo "  app menu  → Coolhub"
echo "  autostart → starts in the tray at login"
echo "  remove    → scripts/install.sh --uninstall"
