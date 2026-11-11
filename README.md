# Coolhub

A personal cooling, lighting and LCD control center for Linux — an NZXT CAM–style
app built for one machine:

- **CPU** AMD Ryzen 9 7950X3D · **GPU** NVIDIA RTX 3090 Ti
- **Board** MSI MPG X670E Carbon WiFi (Nuvoton NCT6687D, `nct6687` driver)
- **AIO** NZXT Kraken 2023 Elite (pump, radiator fans, 640×640 LCD — pump head mounted sideways)
- **RGB** NZXT 2023 RGB Controller with 3× F140 RGB Core fans
- **OS** CachyOS · KDE Plasma (Wayland)

## Features

- **Dashboard** — live CPU, GPU, Kraken, drive, RAM and motherboard fan readings with history graphs
- **Cooling** — drag-to-edit pump and radiator fan curves against liquid temperature, with safety rules
  (pump ≥ 50 %, every curve reaches 100 % by 50 °C, no decreasing speeds)
- **Presets** — Silent / Balanced / Performance, switchable from the tray
- **Lighting** — effects, colors, speed and direction per fan or all together; re-applied at every start
- **LCD** — CoolerControl's liquid / single-temp screens, your own GIF or image, or
  **GIF + live temps** with position, arrangement, size, background, colors and labels;
  animated preview; mount correction for sideways pump heads

## Architecture

```
Coolhub (Tauri 2: Rust backend + React/TypeScript UI, tray icon)
 ├─ CoolerControl daemon API (127.0.0.1:11987, bearer token)
 │    sensors · fan & pump curves · modes (presets) · Kraken LCD modes and image uploads
 └─ liquidctl
      NZXT 2023 RGB Controller lighting (unsupported by CoolerControl)
```

Coolhub never runs as root and never touches fans directly — CoolerControl owns the
hardware, so curves keep running if Coolhub closes or crashes. The backend only allows
writes to curves, functions, device channel settings and modes; liquidctl arguments are
checked against fixed lists and run without a shell.

The "GIF + temps" overlay is rendered in Rust, thinned to fit the Kraken's ~2 MB image
memory, and re-uploaded only when a number moves ≥ 2 °C (or after 30 s for smaller
changes). Quitting from the tray hands the screen back to CoolerControl's live liquid display.

## Setup

1. Create a CoolerControl access token with **write access**
   (CoolerControl → Settings → Access → Tokens) and save it, e.g. in Kate:
   ```bash
   kate ~/.config/coolhub/token
   ```
   then `chmod 600 ~/.config/coolhub/token`.
2. Build dependencies (Arch/CachyOS):
   ```bash
   sudo pacman -S --needed rust webkit2gtk-4.1 libappindicator-gtk3 xdotool base-devel
   npm install
   ```
3. Install for your user (app menu entry + starts in the tray at login, no sudo):
   ```bash
   scripts/install.sh
   ```
   Remove with `scripts/install.sh --uninstall` (settings in `~/.config/coolhub` are kept).

## Development

```bash
npm run tauri dev                 # run with hot reload
cd src-tauri && cargo test        # backend tests (safety rules, validation, LCD layout/rendering)
```

Settings live in `~/.config/coolhub/` (`token`, `lighting.json`, `lcd.json`, `lcd/background.*`).
