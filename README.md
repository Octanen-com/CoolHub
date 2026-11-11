# Coolhub

A personal cooling & lighting control center for Linux, built for one machine:

- **CPU** AMD Ryzen 9 7950X3D · **GPU** NVIDIA RTX 3090 Ti
- **Board** MSI MPG X670E Carbon WiFi (Nuvoton NCT6687D, `nct6687` driver)
- **AIO** NZXT Kraken 2023 Elite (pump, radiator fans, 640×640 LCD)
- **RGB** NZXT 2023 RGB Controller (3 ARGB channels)
- **OS** CachyOS · KDE Plasma (Wayland)

## Architecture

```
Coolhub (Tauri desktop app: Rust backend + TypeScript UI, tray icon)
 ├─ CoolerControl daemon API (127.0.0.1:11987, bearer token)
 │    sensors, fan & pump curves, modes (presets), Kraken LCD modes
 └─ liquidctl
      NZXT RGB Controller lighting (unsupported by CoolerControl)
      Kraken LCD "GIF + live CPU/GPU temps" overlay (rendered by Coolhub)
```

Coolhub never runs as root. CoolerControl owns the hardware; liquidctl's udev
rules give the desktop user access to the NZXT devices.

## Features (v1)

- [ ] Dashboard: live temps, fan/pump RPM and duty, CPU/GPU load
- [ ] Fan & pump curve editor (CoolerControl profiles)
- [ ] Presets: Silent / Balanced / Performance (CoolerControl modes), switchable from the tray
- [ ] Kraken LCD: built-in modes, GIF upload, and GIF + live CPU/GPU temp overlay
- [ ] RGB: colors and effects for the 3 ARGB channels

## Setup

1. Create a CoolerControl access token with **write access**
   (CoolerControl → Settings → Access → Tokens) and save it:
   ```bash
   mkdir -p ~/.config/coolhub && nano ~/.config/coolhub/token && chmod 600 ~/.config/coolhub/token
   ```
2. Optional starter curves for the Kraken (dry run first, then apply):
   ```bash
   python3 scripts/apply-curves.py
   python3 scripts/apply-curves.py --apply
   ```
3. Build dependencies (Tauri on Arch/CachyOS):
   ```bash
   sudo pacman -S --needed rust webkit2gtk-4.1 libappindicator-gtk3 xdotool base-devel
   ```
