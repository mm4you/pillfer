<p align="center">
  <img src="docs/assets/pillfer-logo.png" alt="Pillfer Logo" width="420" />
</p>

# Pillfer

> **A native Rust Dynamic Island overlay for Windows 10/11 featuring real-time GPU Liquid Glass refraction, 240 Hz Apple-grade spring physics, 1:1 SDF click-through, and intelligent tab-strip auto-dodge.**

[![Release Workflow](https://img.shields.io/github/actions/workflow/status/mm4you/pillfer/release.yml?branch=main&style=flat-square&label=Windows%20Release)](https://github.com/mm4you/pillfer/actions/workflows/release.yml)
[![Rust Edition 2024](https://img.shields.io/badge/Rust-2024%20Pure%20Native-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Binary Size](https://img.shields.io/badge/Binary-6.50%20MiB%20Single%20EXE-0ea5e9?style=flat-square)](https://github.com/mm4you/pillfer/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=flat-square)](LICENSE)

---

## Live Demo

### Compact Pill (`Floating Pill` · `Liquid Glass`)
Concentric `18×18` rounded artwork, seamlessly scrolling ticker title (**dual-copy marquee** when longer than the capsule), real-time 5-band audio spectrum, zero outer black smudge halo, and real desktop pixel refraction along the curved bevel.

![Pillfer Compact Pill](docs/assets/compact-pill.png)

### Expanded Card (`Media` · `Mixer` · `Agents` · `System`)
Snell's Law chromatic dispersion across the optical glass edge (`ps_5_0`), segmented glass tabs, interactive drag-scrubbing seek bar, borderless Apple vector glyphs, live synced lyrics via LRCLIB, per-app CoreAudio mixer, and local AI coding agent monitor.

![Pillfer Expanded Liquid Glass](docs/assets/expanded-glass.png)

### MacBook Pro Notch (`Shape: MacBook Notch`)
Flush top-bezel docking (`y = 0`) with branchless $C^1$-continuous concave ears, crisp `10px` / `18px` bottom corners, suppressed top-edge specular seam, and integrated right-wing `AI` indicator.

![Pillfer MacBook Notch](docs/assets/macbook-notch.png)

---

## Key Features

### 1. Real-Time GPU Liquid Glass & Obsidian Modes
- **Direct3D 11 + DirectComposition (`DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL` + `DXGI_ALPHA_MODE_PREMULTIPLIED`)** + **Direct2D / DirectWrite (`Segoe UI Variable Text`)** on a fixed logical stage (`760×340` DIPs with `32px` overscan — zero Win32 HWND resizing jitter mid-animation).
- **Live Backdrop Capture (`Magnification.dll` STA thread + crash-guard fallback)** grabs pixels *behind* the island (excluding the overlay itself), runs a 2-pass separable GPU Gaussian frost blur (`blur.hlsl`), and applies **Snell's Law RGB chromatic refraction** (`liquid_glass.hlsl`, `ps_5_0`) with a diagonal `10:30 / 4:30` optical specular hairline and dynamic cursor proximity highlight.
- Toggle anytime between **Liquid Glass** (iOS 26 style neutral crystal) and **Obsidian Black** (iPhone Pro pitch-black pill), or between **Floating Pill** and **MacBook Notch**.

### 2. Smart 4-Signal `TabGuard` Auto-Dodge + 1:1 SDF Click-Through
- **Zero wasted screen space**: Win32 `WS_EX_LAYERED | WS_EX_TRANSPARENT` toggles dynamically against the **exact analytical Signed Distance Function (`sdf_island`)** mirrored 1:1 between CPU hit-testing (`geometry.rs`) and GPU rendering (`liquid_glass.hlsl`). Moving outside the visible pill or notch immediately yields mouse input to apps underneath (`WM_NCHITTEST` + `MA_NOACTIVATE` — never steals focus).
- **Never blocks browser or IDE tabs (`TabGuard`)**: Monitors foreground window geometry (ignoring empty Desktop `Progman`/`WorkerW` and Taskbar `Shell_TrayWnd`) and smoothly retracts the island + turns click-through **instantly on frame 0** upon any of 4 signals:
  1. **Tab-Corridor Glide**: sliding horizontally along top-row tabs from either side toward the island (`>= 40ms` inside `half_w + 56px`).
  2. **Fast Sweep**: sweeping the cursor rapidly (`>= 900 px/s`) across the pill toward top tabs.
  3. **External Drag**: dragging a browser tab or window titlebar across the upper bar (`ly <= 62px`).
  4. **Manual Ghost Key**: holding `Alt` while hovering the tab strip (`ly <= 56px`).
- **No accidental pop-back over close (`×`) buttons**: stays retracted while the cursor remains in the tab strip (`ly <= 56px`), and smoothly returns only when moving down into content (`ly > 56px`) or holding still at the very top bezel center (`ly <= 2px` for `>= 0.22s`).

### 3. Liquid Drop-In Auto-Hide ("Water-Drop Summon")
- When `auto_hide_when_idle` is enabled and no media/sensor/AI activity is present, the island retracts cleanly out of sight into the top bezel.
- Moving the cursor to the top-center zone drops the pill back down with volume-preserving squash-and-stretch spring kinematics and a smooth polynomial ceiling meniscus bridge.

### 4. Rich Native Providers (Zero Electron / WebView Overhead)
- **Media (`WinRT SMTC` + `WASAPI` Loopback FFT + `LRCLIB`)**: Event-driven album art (automatic letterbox trimming + Lanczos3 `256×256` resize), dominant accent color extraction, 24-bin FFT visualizer (suspended automatically when paused), interactive seek-bar scrubbing, and synced `.lrc` lyrics via `lrclib.net`.
- **Audio Mixer (`CoreAudio`)**: Master volume & mute plus live per-application `ISimpleAudioVolume` sliders (`Chrome`, `Spotify`, `Edge`, games, etc.), plus quick scroll-wheel volume HUD directly over the pill.
- **Privacy & Power Sensors**: Real-time Windows `ConsentStore` camera/microphone usage dots (`Cam` green / `Mic` amber with active app name) and battery percentage / AC charging status (`GetSystemPowerStatus`), plus automatic parking during borderless fullscreen apps/games (`SHQueryUserNotificationState`).
- **AI Coding Agent Bridge**: Tail-watches local agent sessions (`Claude Code`, `Codex`, `Antigravity`) and runs a local `tiny_http` HMAC-SHA256 hook server (`http://127.0.0.1:47329/hook`) supporting live Allow/Deny tool approval prompts right from the island.

---

## Architecture

Pillfer is structured as a clean 5-crate Rust workspace (`edition = "2024"`, `windows = "0.62.2"`):

```mermaid
flowchart LR
    P["island-providers<br/>SMTC · WASAPI FFT · CoreAudio<br/>LRCLIB · Privacy · Battery · Agent HMAC"] -->|IslandEvent channel| W
    C["island-core<br/>Config · 240Hz Springs<br/>Analytical SDF · State"] --> W["island-platform<br/>Win32 Stage · 1:1 Click-Through<br/>TabGuard · Fullscreen · Tray"]
    W -->|Command channel| P
    W -->|UiSnapshot + PillLayout| R["island-render<br/>D3D11 + DirectComposition<br/>Magnifier Capture · HLSL Glass · D2D/DWrite"]
    A["island-app (pillfer.exe)<br/>DPI-Aware Entry · SingleInstance · Log"] --> W
```

| Crate | Responsibility |
|---|---|
| `crates/island-core` | Atomic TOML config (`%APPDATA%\Pillfer\config.toml`), 240 Hz sub-stepped spring physics, shared analytical SDF (`sdf_island`, branchless $C^1$ MacBook Notch, metaball polynomial blend), IPC event/command enums. |
| `crates/island-render` | D3D11 device & swapchain (`FLIP_SEQUENTIAL`), DirectComposition visual tree, `Magnification.dll` STA backdrop capture, HLSL runtime compiler + `fullscreen.hlsl` / `blur.hlsl` / `liquid_glass.hlsl`, Direct2D/DirectWrite UI pass (`dual-copy` marquee, squircle image layers). |
| `crates/island-providers` | WinRT SMTC controller, `lrclib.net` async lyric client, CoreAudio master & per-session volume, WASAPI loopback `rustfft` analyzer, Windows `ConsentStore` Cam/Mic monitor, `GetSystemPowerStatus`, HMAC-SHA256 agent hook server. |
| `crates/island-platform` | Per-monitor DPI-v2 `WS_EX_NOREDIRECTIONBITMAP` overlay loop, `TabGuard` 4-signal auto-dodge state machine, dynamic `WS_EX_LAYERED \| WS_EX_TRANSPARENT` click-through, fullscreen detector, `tray-icon` menu controller. |
| `crates/island-app` | Lightweight binary entry point (`pillfer.exe`), `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`, single-instance lock, rotating log (`%APPDATA%\Pillfer\pillfer.log`). |

---

## Footprint Comparison

Measured on Windows x64 release binaries:

| Project | Stack / Runtime | Shipped Footprint | Glass Refraction | Tab-Strip Protection |
|---|---|---|---|---|
| **Pillfer** (`v0.1.0`) | **Pure Rust + D3D11 / DComp / HLSL** | **1 standalone EXE (`~6.50 MiB` / `6,816,256` bytes)** | Real-time HLSL `ps_5_0` Snell RGB refraction over live backdrop | **4-signal `TabGuard`** (corridor glide, `>=900 px/s` sweep, drag, `Alt`) + 1:1 SDF click-through |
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

> All 13 workspace unit tests (physics springs, analytical SDF geometry, config roundtrip, LRC parser, HMAC verification, HLSL shader compilation, and 6 `TabGuard` tests) run cleanly with `cargo test --workspace`.

---

## Controls & Configuration

Right-click the **Pillfer** tray icon in the Windows notification area to toggle options live:
- **Left Click Pill / Notch**: Expand card (`Media` / `Mixer` / `Agents` / `System`)
- **Click Outside Expanded Card / `×` Button**: Collapse cleanly back to Compact / Idle
- **Scroll Wheel over Pill**: Quick-adjust Master Volume HUD
- **Drag Seek / Volume Bars**: Live scrub track position or app volume
- **Tray Menu**: Switch `Floating Pill` ↔ `MacBook Notch`, `Liquid Glass` ↔ `Obsidian Black`, `Live Optical Refraction`, `Auto-Hide Liquid Drop`, `Tab Auto-Dodge`, `Hide in Fullscreen`, plus demo triggers for metaball split and AI permission cards.

Settings are stored atomically at `%APPDATA%\Pillfer\config.toml`:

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
hook_port = 47329
```

---

## Roadmap (`v0.2`+)

Planned modular capabilities while preserving Pillfer's ~6.5 MiB single-EXE native Rust footprint:

- **Productivity & Quick Drop**: Drag-and-drop **File Shelf** (hold & drop files between windows), lightweight **Clipboard History** (recent text/image snippets), and inline **Pomodoro / Focus Timer** on the compact pill.
- **Windows Utilities**: **Region Screenshot + Windows Native OCR** (`Windows.Media.Ocr`), **Bluetooth Device Battery** (headsets/mice/controllers), display brightness control (DDC/CI / WMI), and a Tray **Run at Startup** toggle.
- **Power User & AI Coding**: Keyboard **Command Palette** (`Alt+Space` launcher & calculator) and expanded multi-session AI context/quota progress rings.
- **Liquid Glass V0.2 Polish**: Spring-driven **JellySlider** (fluid thumb + lifted value drop), subtle cursor **Magnetic Reach** along the pill edge, and optional spinning vinyl album art.

---

## License

Licensed under the [MIT License](LICENSE) © 2026 [Nhựt Khang (mm4you)](https://github.com/mm4you).
