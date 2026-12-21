<p align="center">
  <img src="docs/assets/pillfer-logo.png" alt="Pillfer Logo" width="420" />
</p>

# Pillfer

[Tiếng Việt](README.vi.md) · English

> **A native Rust Dynamic Island overlay for Windows 10/11 featuring real-time GPU Liquid Glass refraction, 240 Hz Apple-grade spring physics, 1:1 SDF click-through, smart tab-strip auto-dodge, and a full all-in-one productivity suite.**

[![Release Workflow](https://img.shields.io/github/actions/workflow/status/mm4you/pillfer/release.yml?branch=main&style=flat-square&label=Windows%20Release)](https://github.com/mm4you/pillfer/actions/workflows/release.yml)
[![Version](https://img.shields.io/badge/Version-v0.2.13-111827?style=flat-square)](https://github.com/mm4you/pillfer/releases)
[![Rust Edition 2024](https://img.shields.io/badge/Rust-2024%20Pure%20Native-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=flat-square)](LICENSE)

---

## Live Demo

![File Shelf, speaker selection, meeting reminder and appearance presets](docs/assets/pillfer-demo.gif)

The development preview combines recorded file handling with rendered examples of the output switcher, meeting reminders and four themes.

- Hover over the island to see CPU, GPU and memory usage. Open the mixer, camera, clipboard or settings in one click. Under **System → Customize → Quick tools**, drag rows to reorder or unpin all to hide the bar.
- **Alt+Space** supports inline composition and selection. The tray menu keeps additional options in the same panel.
- In **Mixer**, the green dot marks your default output. Icons distinguish speakers, headphones, Bluetooth, displays and other audio devices. A Bluetooth battery reading appears when a device can be matched.
- After saving a camera photo, choose **Open photo** or **Copy file**. During playback, a volume change briefly replaces track details and then restores them.
- Export a shelf image as PNG, JPEG, WebP or at half size. Select files and choose **Zip files** to save a ZIP next to the first selected file. The archive appears on the shelf for dragging, copying or sharing. To send a file to a phone, select **QR** on a trusted private network. Anyone with the HTTP link and network access can download it while the panel is open, for up to five minutes. A change to the default route’s IPv4 address ends the share. Clipboard QR codes encode text directly.
- Optional settings in `config.toml` include `weather_coordinates` (latitude and longitude sent to [Open-Meteo](https://open-meteo.com/en/docs)) and `calendar_file` (an absolute path to a local ICS file). Reminders use explicit start times within 15 minutes. Recurrence rules are not expanded.

### Compact Pill (`Floating Pill` · `Liquid Glass`)
Concentric `18×18` rounded artwork, dual-copy seamless scrolling marquee title, real-time 5-band audio spectrum, zero outer dark halo, optional inline Pomodoro countdown & toast banners, and subtle cursor-driven **Magnetic Reach**.

![Pillfer Compact Pill](docs/assets/compact-pill.png)

### Expanded Card (`Media` · `Tools` · `Mixer` · `System`)
Snell's Law chromatic dispersion across the optical glass edge (`ps_5_0`), segmented 5-tab bar, spring-squashed **JellySlider** seek/volume/brightness bars with lifted value bubbles, optional **Spinning Vinyl** album art, and borderless Apple transport controls.

![Pillfer Expanded Liquid Glass](docs/assets/expanded-glass.png)

### Tools Suite (`File Shelf` · `Clipboard` · `Pomodoro` · `Palette` · `Region OCR`)
All-in-one daily utilities packed directly into the island: drag-and-drop **File Shelf** (`CF_HDROP` Explorer/app paste), 18-item **Clipboard History**, **Pomodoro Focus Timer**, keyboard **`Alt+Space` Command Palette** + live math evaluator, and **`Ctrl+Shift+O` Region Screenshot + Windows Native OCR**.

![Pillfer Tools Panel](docs/assets/tools-panel.png)

### MacBook Pro Notch (`Shape: MacBook Notch`)
Flush top-bezel docking (`y = 0`) with branchless $C^1$-continuous concave ears, crisp `10px` / `18px` bottom corners, suppressed top-edge specular seam, and integrated right-wing `AI` / Pomodoro indicator.

![Pillfer MacBook Notch](docs/assets/macbook-notch.png)

---

## Preview · v0.2.13

This Windows x64 preview includes Vietnamese and English controls, file shelf improvements, image clipboard history, notes, display selection and quick system actions. The portable build does not include a signed notification package. See the [preview notes](RELEASE-NOTES.md) for testing limits.

Open **Tools → Notes** or search for `notes` with **Alt+Space**. Use the button beside the input to switch between notes and tasks. Enter saves a line and Esc cancels an edit. Select text to edit, pin one reminder to the compact island or undo the last deletion. Notes are stored as plain text in `%APPDATA%\Pillfer\notes.md`. Enable the optional **Ctrl+Shift+N** shortcut in the tray under **Shortcuts**.

## Key Features

### 1. Real-Time GPU Liquid Glass & Tactile UI Physics
- **Direct3D 11 + DirectComposition (`DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL` + `DXGI_ALPHA_MODE_PREMULTIPLIED`)** + **Direct2D / DirectWrite (`Segoe UI Variable Text`)** on a fixed `760×340` DIP logical stage with `32px` overscan.
- **Snell's Law Chromatic Glass (`liquid_glass.hlsl`, `ps_5_0`)**: 2-pass separable GPU Gaussian frost blur (`blur.hlsl`) over live `Magnification.dll` screen capture behind the island, clean `10:30 / 4:30` optical hairline, cursor proximity glow, and zero muddy outer black shadow (`shadow_alpha = 0`).
- **Tactile Controls**: Spring-animated **JellySlider** (velocity stretch + floating `%`/`mm:ss` value pill on hover/drag), optional **Spinning Vinyl Artwork** with concentric track ring, and subtle **Magnetic Reach** (`±2.5px` edge pull when hovering nearby outside the pill).
- **Idle island** shows local time and battery status, or the date on a PC without a battery.

### 2. Smart 4-Signal `TabGuard` Auto-Dodge + 1:1 SDF Click-Through
- **Pixel-Exact Click-Through**: Dynamic `WS_EX_LAYERED | WS_EX_TRANSPARENT` synchronized 1:1 with the analytical Signed Distance Function (`sdf_island` in `geometry.rs` & `liquid_glass.hlsl`), `WM_NCHITTEST`, and `MA_NOACTIVATE` (focus-stealing disabled outside Palette input).
- **Never Blocks Browser/IDE Tabs (`TabGuard`)**: Monitors foreground window bounds (ignoring Desktop `Progman`/`WorkerW` and Taskbar `Shell_TrayWnd`) and retracts + yields clicks on frame 0 upon any of 4 signals:
  1. **Tab-Corridor Glide**: horizontal cursor movement along top-row tabs toward the island (`>= 40 ms` inside `half_w + 56px`).
  2. **Fast Sweep**: rapid sweep (`>= 900 px/s`) across the pill toward top tabs.
  3. **External Drag**: dragging a browser tab or window titlebar through `ly <= 62px`.
  4. **Manual Ghost Key**: holding `Alt` over the top strip (`ly <= 56px`).
- **Stay-Dodged Discipline**: Remains retracted while the cursor stays over the tab strip (`ly <= 56px`) so it never pops back over a tab close button (`×`), restoring cleanly once leaving tabs or holding still at the top bezel center (`ly <= 2px` for `>= 0.22s`).

### 3. All-in-One Native Productivity Suite (`Tools` Tab & Global Hotkeys)
- **File Shelf (`WM_DROPFILES` + `CF_HDROP`)**: Drag & drop files directly onto the pill (or click `+ Add File`) to stash them cleanly; click **Copy** to place `CF_HDROP` file objects onto the Windows clipboard for direct `Ctrl+V` pasting into Explorer, Discord, Slack, or Chrome.
- **System → Hardware** shows CPU and GPU usage, memory, network speeds and per-drive space while open. Temperatures appear when available. A dash marks missing readings.
- **Photo Booth** opens the webcam from the camera icon next to **Focus** in **Tools** in video-only mode. Compare six looks on mirrored preview thumbnails. Taking a photo stops the camera. Choose **Copy image** to paste the photo immediately, **Retake** to try again or **Save photo** to write the mirrored PNG with the selected colors under **Pictures → Pillfer**. After saving, choose **Open photo** to view the PNG or **Copy file** to paste it into another app. Reopen Camera during the same session to access the last saved file, even if you closed the panel during saving. Only the path is retained. Choose **Retake** to restart the webcam. Leaving the camera panel discards the unsaved preview.
- **Clipboard History (development build)** keeps up to 18 recent text and image entries in memory. Select a thumbnail or text row to copy it again. The history holds up to six images and 64 MiB of original DIB data.
- **Region Screenshot + Windows Native OCR (`Ctrl+Shift+O`)**: Full-screen crosshair overlay captures any screen region via GDI and extracts text using Windows' built-in `Windows.Media.Ocr` engine (zero external OCR models), copying recognized text straight to clipboard.
- **Command Palette + Live Calculator (`Alt+Space`)**: Indexed Start Menu app launcher (`.lnk`), instant arithmetic evaluator (`2 + 3 * 4`, `(10 + 5) / 3`), built-in Pillfer switches (`notch`, `pill`, `glass`, `obsidian`, `vinyl`, `ocr`, `pomodoro`), system actions (`terminal`, `explorer`, `settings`, `lock`), and `web <query>` search.
- **Pomodoro Focus Timer**: Built-in `15m` / `25m` / `45m` presets with live countdown on the Compact pill and completion toast banner.

On development builds, open **Monitor** in the tray menu to pin the island to a display or enable **Follow Mouse Monitor**. The island waits 200 ms before switching. If the saved display is disconnected, Pillfer uses the primary display.

Enable **Shortcuts → Pin window shortcut (Ctrl+Shift+T)** in the tray menu to toggle the focused window on top. It defaults to off so browsers can still use the shortcut to reopen closed tabs.

Open **System** or search for `caffeine` or `mute` with **Alt+Space**. Select **Keep awake** for an open-ended session or select 30 minutes, one hour or two hours. Click the cup on the compact island to stop. Exiting Pillfer also releases the power request.

The microphone control affects the default Windows input device. A meeting app can use a different device or its own mute setting. Enable **Shortcuts → Microphone (Ctrl+Shift+M)** in the tray menu to use the global shortcut. It defaults to off to avoid conflicts with meeting apps.

### 4. Hardware, Audio, Privacy & AI Agent Integration
- **Media (`WinRT SMTC` + `WASAPI` Loopback FFT + `LRCLIB`)**: Auto-trimmed album art, dominant accent colors, 24-bin FFT visualizer (suspended when paused), seek scrubbing, and live synced `.lrc` lyrics.
- **Master, Display Brightness & Per-App Audio Mixer**: `CoreAudio` master + per-process `ISimpleAudioVolume` sliders plus **Display Brightness** slider via `Dxva2` DDC/CI (with automatic WMI laptop panel fallback).
- **Bluetooth Device Battery & Privacy Indicators**: `SetupAPI` (`DEVPKEY_Bluetooth_Battery`) wireless headset/mouse battery readouts in System tab alongside `ConsentStore` Mic/Cam active app indicators and laptop AC/battery status.
- **Updates**: Use **System** or the tray to check for releases and apply a verified download. To download in the background and install on the next launch, set `download_updates_in_background = true` in `%APPDATA%\Pillfer\config.toml` before opening Pillfer. The default asks before installing.
- **AI Coding Agent Bridge** is off by default. Set `agent_enabled = true` in `%APPDATA%\Pillfer\config.toml` and restart to enable the tab, watchers and approval server. It watches `Claude Code`, `Codex`, and `Antigravity` sessions with circular context `%` progress rings, completion toasts (`Working -> Done`), and local HMAC-SHA256 tool-approval server (`http://127.0.0.1:47329/hook`).
- **Auto-Hide Liquid Drop & Run at Startup**: Retracts into the top bezel when idle with squash-and-stretch drop kinematics, hides automatically during borderless fullscreen games/videos, and supports one-click **Run at Windows Startup** (`HKCU\...\Run`).

---

## Architecture

Pillfer is structured as a 5-crate Rust workspace (`edition = "2024"`, `windows = "0.62.2"`):

```mermaid
flowchart LR
    P["island-providers<br/>SMTC · WASAPI FFT · CoreAudio · LRCLIB<br/>Clipboard/CF_HDROP · Native OCR · DDC/CI Brightness<br/>BT Battery · Privacy · Agent HMAC + Toasts"] -->|IslandEvent channel| W
    C["island-core<br/>Config · 240Hz Springs · Analytical SDF<br/>Pomodoro · Palette Math & App Index"] --> W["island-platform<br/>Win32 Stage · 1:1 Click-Through · TabGuard<br/>RegionPicker · WM_DROPFILES · Hotkeys · Tray"]
    W -->|IslandCommand channel| P
    W -->|UiSnapshot + PillLayout| R["island-render<br/>D3D11 + DirectComposition · Magnifier Capture<br/>HLSL Glass · JellySlider · Vinyl Art · D2D UI"]
    A["island-app (pillfer.exe)<br/>Embedded Icon · DPI-V2 · SingleInstance · Log"] --> W
```

See [docs/CHECKLIST.md](docs/CHECKLIST.md) for the live feature & implementation tracker.

---

## Footprint Comparison

Measured on Windows x64 release binaries:

| Project | Stack / Runtime | Shipped Footprint | Glass Refraction | Tab-Strip Protection |
|---|---|---|---|---|
| **Pillfer** (`v0.2.0`) | **Pure Rust + D3D11 / DComp / HLSL** | **1 standalone EXE (`6.83 MiB` / `7,157,760` bytes)** | Real-time HLSL `ps_5_0` Snell RGB refraction over live backdrop | **4-signal `TabGuard`** (corridor glide, `>=900 px/s` sweep, drag, `Alt`) + 1:1 SDF click-through |
| [Atoll](https://github.com/Fuwni/dynamic-island-windows) (`v2.4.0`) | C# `.NET 10` (WPF + HLSL) | `298` extracted files (`~208.7 MiB` / `218,830,587` bytes) | WPF HLSL `ShaderEffect` (`ps_3_0`) | `CursorYield` (fast entry `>= 1200 px/s` + 350 ms dwell) |
| [rajsriv/dynamic-island-for-windows](https://github.com/rajsriv/dynamic-island-for-windows) (`ver1.8`) | Python `3.11` + `PyQt6` (PyInstaller) | `1` packed EXE (`~56.54 MiB` / `59,283,635` bytes, `1,330` bundled entries) | CPU `QLinearGradient` / `#000000` pill (no optical backdrop refraction) | Expanded rectangular hitbox (`adjusted(-15, -10, 80, 50)`) polls every 25 ms |

---

## Installation & Usage

### Option A — Download Prebuilt Binary (Recommended)
1. Download `pillfer-win-x64.exe` (or `pillfer-win-x64.zip`) from the **[Releases](https://github.com/mm4you/pillfer/releases)** page.
2. Run `pillfer-win-x64.exe` directly — no `.NET`, `Python`, or `WebView2` runtime installation required on Windows 10/11.

### Option B — Build from Source
Requirements: Windows 10/11 + [Rust toolchain](https://rustup.rs/) (MSVC target).

```powershell
git clone https://github.com/mm4you/pillfer.git
cd pillfer
cargo test --workspace
cargo build --release
.\target\release\pillfer.exe
```

> Run `cargo test --workspace` for the standard suite. The optional Windows tests require hardware and network access. With playback paused, run `powershell.exe -NoProfile -File scripts/test-windows.ps1` to provide a temporary, muted Windows media session with artwork. Add `-ArtworkChanges 32` to record memory samples during cover changes. See [the checklist](docs/CHECKLIST.md) for the latest results.

---

## Controls & Configuration

- **Left Click Pill / Notch**: Expand card (`Media` / `Tools` / `Mixer` / `System`)
- **`Alt + Space`**: Open Command Palette directly from anywhere
- **`Ctrl + Shift + O`**: Launch Region Screenshot + Windows Native OCR
- **Drag & Drop Files onto Island**: Stash directly into File Shelf
- **Scroll Wheel over Pill**: Quick-adjust Master Volume HUD
- **Drag Jelly Sliders**: Live scrub media seek, master volume, brightness, or per-app audio
- **Click Outside Expanded Card / `×` Button**: Collapse cleanly back to Compact / Idle
- **Tray Menu**: Toggle `Command Palette`, `Screenshot + OCR`, `Floating Pill` ↔ `MacBook Notch`, `Liquid Glass` ↔ `Obsidian Black`, `Vinyl Record Art`, `Live Optical Refraction`, `Auto-Hide Liquid Drop`, `Tab Auto-Dodge`, `Hide in Fullscreen`, and `Run at Windows Startup`.

Settings are saved atomically at `%APPDATA%\Pillfer\config.toml`:

```toml
shape_mode = "floating_pill"       # or "mac_book_notch"
material_mode = "liquid_glass"     # or "obsidian"
live_backdrop_capture = true
glass_refraction_strength = 1.0
glass_chromatic_aberration = 0.75
glass_bevel_px = 10.0
glass_thickness = 9.0
hide_in_fullscreen = true
cursor_yield = true                # enables 4-signal TabGuard auto-dodge
auto_hide_when_idle = true
follow_mouse_monitor = false
agent_enabled = false
hook_port = 47329
vinyl_artwork = false
magnetic_reach = true
run_at_startup = false
pomodoro_minutes = 25
```

---

## License

Licensed under the [MIT License](LICENSE) © 2026 [Nhựt Khang (mm4you)](https://github.com/mm4you).

## Development performance measurements

On 13 December 2026, the Windows release build ran on a 12-logical-processor system at 125% display scaling. Obsidian was visible and idle with live capture disabled. Frame tracing confirmed zero presentations per second during both samples. Both builds already had dirty-frame skipping enabled.

| Visible idle | CPU | Busiest GPU engine | Working set | Duration |
|---|---:|---:|---:|---:|
| Before the agent scanner change | 2.082% | 0.000% | 69.32 MiB | 11.19 s |
| After the agent scanner change | 0.117% | 0.000% | 79.49 MiB | 11.10 s |

Each row is a single run after 16 seconds of warm-up. Working set was higher in the second run. To repeat, set `$env:PILLFER_TRACE_FRAMES='1'` before launching Pillfer and run `.\scripts\measure-pillfer.ps1 -Scenario ObsidianIdle -Seconds 10` in PowerShell. CPU is process time divided by elapsed time and logical processor count. The script samples working set and private bytes about four times per second and reports their average and sampled peaks. It also reports the mean of the busiest process GPU engine over each valid counter interval. GPU usage is blank when Windows provides no valid sample for the process. The script checks the frame trace for the requested process and rejects a run if it changes state. Supported scenarios are `HiddenIdle`, `CompactPlayback`, `ExpandedLiquidGlass`, and `ObsidianIdle`.

On 14 December 2026, two isolated release builds ran on the same machine at 125% scaling with a 1920 × 1080, 144 Hz display. The baseline was built from `v0.2.10`, and the candidate used the working tree. Each row uses one 10-second measurement after 10 seconds of warm-up for visible scenarios or 16 seconds for HiddenIdle. Both builds used identical test-only changes to isolate data, leave input to the existing desktop, and disable Clipboard watching, Agent scanning, and scheduled updates.

| Scenario and build | CPU | Busiest GPU engine | Working set | Private bytes | Backdrop captures/s | Presents/s |
|---|---:|---:|---:|---:|---:|---:|
| Expanded Liquid Glass, baseline | 1.078% | 4.576% | 133.63 MiB | 105.09 MiB | 38.87 | 0.00 |
| Expanded Liquid Glass, candidate | 0.429% | 1.250% | 144.25 MiB | 107.56 MiB | 11.84 | 0.00 |
| Compact playback, baseline | 0.325% | 3.505% | 72.46 MiB | 44.59 MiB | 0.00 | 64.21 |
| Compact playback, candidate | 0.026% | 2.602% | 71.99 MiB | 44.21 MiB | 0.00 | 64.11 |
| HiddenIdle, baseline | 0.013% | 0.000% | 61.43 MiB | 42.20 MiB | 0.00 | 0.00 |
| HiddenIdle, timer candidate | 0.013% | 0.000% | 71.13 MiB | 43.61 MiB | 0.00 | 0.00 |

The Tools panel was open and settled over an unchanged desktop region. Both builds skipped presentation when captured pixels stayed unchanged. The candidate took fewer captures while the panel was still, and its working set was higher in this run. Compact used Obsidian and a muted local Windows media session. Capture and presentation rates use only complete trace intervals. GPU measurements cover only the Pillfer process. HiddenIdle used Obsidian and a paused local session with empty metadata. Each run had 39 memory samples and 9 GPU samples. Peak working set rose from 61.86 to 71.33 MiB and peak private bytes from 42.30 to 43.64 MiB. Both builds logged zero captures, presents, deferrals and failures over four complete trace intervals each. This comparison used the timer build described below, before the menu changes.

A subsequent Compact test compared the candidate before and after adding a [high-resolution waitable timer](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw) for active motion. Over one 10-second run per build, presentation increased from 64.28 to 114.87 frames/s, process CPU increased from 0.078% to 0.494%, and the busiest GPU engine increased from 4.138% to 8.091%. The timer build logged 17 deferred presents and zero failed presents in its complete trace intervals. The 120 Hz target and long-session performance are still pending.
