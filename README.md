# Coolhub

A cooling, lighting and LCD control center for Linux, in the spirit of NZXT CAM.
It is built and tested for one machine (below), on top of two open-source projects
that do the hardware work: [CoolerControl](https://gitlab.com/coolercontrol/coolercontrol)
and [liquidctl](https://github.com/liquidctl/liquidctl).

| | Tested hardware |
|---|---|
| CPU / GPU | AMD Ryzen 9 7950X3D · NVIDIA RTX 3090 Ti |
| Motherboard | MSI MPG X670E Carbon WiFi (Nuvoton NCT6687D fan chip) |
| AIO | NZXT Kraken 2023 Elite — pump, radiator fans, 640×640 LCD |
| RGB | NZXT 2023 RGB Controller with 3× F140 RGB Core fans |
| OS | CachyOS (Arch-based) · KDE Plasma 6 on Wayland |

## Features

- **Dashboard** — live CPU, GPU, liquid, drive, RAM and motherboard-fan readings with history graphs
- **Cooling** — drag-to-edit pump and radiator fan curves against liquid temperature, with safety rules
  (pump never below 50 %, every curve reaches 100 % by 50 °C, speeds never drop as temperature rises)
- **Presets** — Silent / Balanced / Performance, switchable from the tray icon
- **Lighting** — effects, colors, speed and direction per fan or all fans together
- **LCD** — CoolerControl's liquid / single-temperature screens, your own GIF or image, or
  **GIF + live temps**: position, arrangement, size, background, colors and labels;
  a crop circle to pick the part of the GIF that's shown; animated preview; mount correction
  for pump heads installed sideways
- **Tray app** — starts at login in the tray, single instance, closing the window keeps it running

## How it works

```mermaid
flowchart LR
    subgraph user["Your desktop session (no root)"]
        UI["Coolhub window<br/>React + TypeScript"]
        BE["Coolhub backend<br/>Rust (Tauri)"]
        UI -- "commands" --> BE
    end
    subgraph root["System service (root)"]
        CCD["coolercontrold<br/>CoolerControl daemon"]
    end
    LQ["liquidctl<br/>(run per command)"]
    BE -- "HTTP API on 127.0.0.1:11987<br/>+ access token" --> CCD
    BE -- "lighting commands" --> LQ
    CCD --> FANS["Motherboard fans<br/>(nct6687 driver)"]
    CCD --> KR["Kraken: pump, fans, LCD"]
    CCD --> SENS["CPU / GPU / drive sensors"]
    LQ --> RGB["NZXT RGB Controller"]
```

- **CoolerControl's daemon owns the cooling hardware.** It runs as a root system service,
  applies fan curves, reads every sensor and talks to the Kraken. Coolhub asks it to do
  things through its local API; it never writes to fans itself.
- **Coolhub is a normal desktop app.** It never runs as root. Its backend holds the access
  token (the UI never sees it) and only allows *writes* to curves, curve smoothing, device
  channel settings and modes — not to CoolerControl's own settings, tokens or GPU overclocking.
- **liquidctl drives the RGB controller,** because CoolerControl doesn't support it.
  Arguments are checked against fixed lists and run without a shell. The controller forgets
  its lighting on power loss, so Coolhub saves it and re-applies it every time it starts.
- **The LCD overlay is rendered by Coolhub:** it draws the temperatures onto every frame of
  your GIF, then uploads it through CoolerControl. It only re-uploads when a shown number
  moves by 2 °C or more (or after 30 s for smaller changes), because each upload rewrites the
  Kraken's image memory. Quitting from the tray hands the screen back to CoolerControl's
  live liquid display, so frozen numbers are never left on screen.

### What keeps running when

| Situation | Fans & pump | Lighting | LCD |
|---|---|---|---|
| Coolhub open or in the tray | Your curves (CoolerControl) | Your effect | Your choice, live temps update |
| Coolhub quit or crashed | **Still your curves** — CoolerControl keeps them | Stays as last set | Built-in modes keep working; GIF + temps falls back to the liquid screen on quit |
| CoolerControl stopped | Board fans return to BIOS control; the Kraken keeps its last settings or its own firmware defaults. Curves no longer react to temperature. | Stays as last set | Kraken's own default |

## What you need

| Component | Needed? | Why |
|---|---|---|
| `coolercontrold` (CoolerControl daemon) | **Required, running** | All sensors, fan curves, presets and LCD go through it. It must be enabled as a service so it starts at boot. |
| `coolercontrol` (CoolerControl window app) | Optional | Coolhub replaces it. The daemon also serves its own web UI at `http://localhost:11987` (for creating access tokens, etc.). |
| `liquidctl` | Required for Lighting | Drives the NZXT RGB Controller. Also lets CoolerControl talk to the Kraken. |
| `nct6687d-dkms-git` (AUR) | Only for this MSI board | Out-of-tree driver for the NCT6687D fan chip, so motherboard fan headers show up. Other boards may need a different driver or none. |
| WebKitGTK 4.1, GTK 3, libappindicator | Required | The window and tray icon. |
| NZXT CAM / Windows | No | — |

Coolhub expects exactly this hardware today: it looks for a device named "Kraken" with
`pump`, `fan` and `lcd` channels and a `liquid` sensor, and for the "NZXT 2023 RGB
Controller". Other coolers supported by CoolerControl would need small changes
(detecting the pump device and its channels, screen size, hiding pages that don't apply).

## Install (Arch / CachyOS)

> The repository is private. To let someone else install it, make it public (or add them
> as a collaborator) — the steps below then work on any Arch-based system.

**1. System packages** — CoolerControl and liquidctl are in the official `extra` repo:

```bash
sudo pacman -S --needed coolercontrold liquidctl webkit2gtk-4.1 libappindicator-gtk3
```

```bash
sudo systemctl enable --now coolercontrold
```

MSI boards with the NCT6687D chip also need the fan driver from the AUR
(`nct6687d-dkms-git`, plus `dkms` and your kernel's headers).

**2. CoolerControl access token** — open `http://localhost:11987` (or the CoolerControl app),
go to Settings → Access → Tokens, create a token **with write access**, and save it:

```bash
mkdir -p ~/.config/coolhub
```

```bash
kate ~/.config/coolhub/token
```

Paste the token, save, then:

```bash
chmod 600 ~/.config/coolhub/token
```

**3. Build and install Coolhub** — needs Rust and Node.js to build:

```bash
sudo pacman -S --needed rust nodejs npm base-devel git
```

```bash
git clone https://github.com/Octanen-com/coolhub.git
```

```bash
cd coolhub && npm install && scripts/install.sh
```

This installs for your user only (no sudo): `~/.local/bin/coolhub`, an app-menu entry,
icons, and an autostart entry that starts Coolhub in the tray at login.

**Update:** `git pull && rm -f src-tauri/target/release/coolhub && scripts/install.sh`

**Uninstall:** `scripts/install.sh --uninstall` (keeps your settings in `~/.config/coolhub`).

### First run

1. **Presets** → *Set up presets* creates Silent / Balanced / Performance in CoolerControl.
2. **LCD** → if the screen looks turned on your Kraken while Rotation is "Upright", open
   *Mount correction* and pick the angle that makes it upright (this machine uses 90°).
3. **Lighting** → pick effects and *Apply lighting*.

## Settings and files

| Path | What |
|---|---|
| `~/.config/coolhub/token` | CoolerControl access token (keep private, mode 600) |
| `~/.config/coolhub/lighting.json` | Last applied lighting |
| `~/.config/coolhub/lcd.json` | LCD mode, layout, crop, rotation |
| `~/.config/coolhub/lcd/background.*` | Copy of the GIF or image you picked |
| CoolerControl (`/etc/coolercontrol/`) | Fan curves, presets (modes), and LCD state |

`scripts/apply-curves.py` is the original one-off script that created the starter Kraken curves.

## Troubleshooting

- **"Can't reach CoolerControl"** — `systemctl status coolercontrold`; start it with
  `sudo systemctl enable --now coolercontrold`.
- **"No CoolerControl access token found" / 401 errors** — re-create the token (with write
  access) and save it to `~/.config/coolhub/token`.
- **LCD flickers, or CoolerControl logs "image bucket error"** — on the LCD page, tick
  *Fit in the Kraken's fast memory* (uses fewer GIF frames).
  Check the log with `journalctl -u coolercontrold -n 50`.
- **Motherboard fans missing** — the board's fan-chip driver isn't loaded (`lsmod | grep nct6687`).
- **Lighting resets after a reboot** — Coolhub re-applies it when it starts; make sure the
  autostart entry exists (`~/.config/autostart/coolhub.desktop`).

## Development

```bash
npm run tauri dev                 # run with hot reload
```

```bash
cd src-tauri && cargo test        # safety rules, validation, LCD layout/crop/rendering
```

| Path | What |
|---|---|
| `src/` | UI: pages (`Dashboard`, `Cooling`, `Presets`, `Lighting`, `Lcd`), curve and crop editors |
| `src-tauri/src/lib.rs` | API bridge with write allow-list, tray, startup, commands |
| `src-tauri/src/rgb.rs` | liquidctl lighting (validated, no shell) |
| `src-tauri/src/lcd.rs` | LCD modes, GIF overlay rendering, crop, upload pacing |
| `scripts/install.sh` | Per-user install / uninstall |

## Credits

Coolhub stands on [CoolerControl](https://gitlab.com/coolercontrol/coolercontrol) (GPL-3.0)
and [liquidctl](https://github.com/liquidctl/liquidctl) (GPL-3.0). It talks to them as
separate programs and doesn't include their code.
