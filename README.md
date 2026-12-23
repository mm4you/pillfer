<p align="center">
  <img src="docs/assets/pillfer-logo.png" alt="Pillfer" width="330">
</p>

<p align="center">
  <strong>Control music, move files and take notes from the top of your Windows desktop.</strong>
</p>

<p align="center">
  <a href="https://github.com/mm4you/pillfer/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/mm4you/pillfer?style=flat-square&color=34577d"></a>
  <img alt="Windows 10 / 11 x64" src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-263448?style=flat-square">
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-455365?style=flat-square"></a>
</p>

<p align="center">
  <a href="https://github.com/mm4you/pillfer/releases"><strong>Download Pillfer</strong></a> &nbsp; · &nbsp;
  <a href="#quick-start">Quick start</a> &nbsp; · &nbsp;
  <a href="README.vi.md">Tiếng Việt</a>
</p>

## Trailer & feature tour

[![Pillfer product film — hover, work and personalize](docs/assets/demo-0.2.15/preview.png)](https://raw.githubusercontent.com/mm4you/pillfer/main/docs/assets/demo-0.2.15/Pillfer-0.2.15-16x9.mp4)

**[Watch in landscape ↗](https://raw.githubusercontent.com/mm4you/pillfer/main/docs/assets/demo-0.2.15/Pillfer-0.2.15-16x9.mp4)** &nbsp; · &nbsp; **[Watch in portrait ↗](https://raw.githubusercontent.com/mm4you/pillfer/main/docs/assets/demo-0.2.15/Pillfer-0.2.15-9x16.mp4)** &nbsp; · &nbsp; 42 seconds · Full HD · 60 fps

Captured in v0.2.15 at native HiDPI and edited around real interactions. The hardware edge, notes and Camera samples use Pillfer's native renderer at 400% DPI.

| Edge droplets | Quick tools |
| --- | --- |
| ![Hover at the left edge to see brightness](docs/assets/demo-0.2.15/edge.png) | ![Pinned quick tools with hardware statistics](docs/assets/demo-0.2.15/quick.png) |
| **Audio mixer** | **Clipboard and QR** |
| ![Audio output and brightness controls](docs/assets/demo-0.2.15/mixer.png) | ![Reuse clipboard content and share QR codes](docs/assets/demo-0.2.15/clipboard.png) |
| **Focus** | **Appearance presets** |
| ![Focus timer and stopwatch](docs/assets/demo-0.2.15/timer.png) | ![Four preset styles with consistent scaling](docs/assets/demo-0.2.15/themes.png) |

## Quick start

[Vietnamese user guide](docs/HUONG-DAN-PILLFER.vi.md) covers the edge droplets, tools, shortcuts and settings.

1. Open [Releases](https://github.com/mm4you/pillfer/releases) and choose the Windows x64 installer (`pillfer-setup-x64.exe`) or the portable app (`pillfer-win-x64.exe`).
2. Launch Pillfer. Move the pointer to the top center of the screen, click the island to expand it and click outside to collapse it.
3. Press **Alt + Space**, type `(12+8)*3` and press **Enter** to copy the result. Left-click or right-click the tray icon to change settings or quit.

| To… | Use… |
| --- | --- |
| Move a file between windows | Drop it on the island. In **Tools → File Shelf**, choose **Copy** and paste it into the destination. |
| Recover a copied image or text | Open **Tools → Clipboard** and select an entry to copy it again. |
| Control audio | Scroll over the compact island for master volume. Open **Mixer** for per-app volume and display brightness. |
| Save a reminder | Open **Tools → Notes**, press **Enter** to save and pin a line to the compact island. |
| Start a focus session | Choose **Tools → Focus** and select 15, 25 or 45 minutes. |
| Check hardware | Open **System → Hardware** for CPU, GPU, memory, network and drive readings. |
| Take a photo | Open **Tools → Camera** and save the preview before leaving the panel. Photos go to **Pictures → Pillfer**. |

### Using the preview

- In v0.2.14, click an app name in Mixer to mute or unmute it. If you collapse the island while a photo is saving, click **Open photo** on the confirmation.
- **Edge droplets** — Pause at the left edge for brightness or the right edge for volume. Scroll to adjust in 5-point steps. Hover over the bottom centre to check CPU, GPU and RAM usage.
- Hover over the island to see CPU, GPU and memory usage. Open the mixer, camera, clipboard or settings in one click. Under **Settings → Quick tools**, drag rows to reorder or unpin all to hide the bar.
- Press **Alt+Space**, type `CPU`, `brightness`, `webcam` or `Pillfer settings`, then press **Enter** to open the panel even if you unpinned it. You can select and edit text in the search field.
- With Pillfer focused, use **Tab** or **Shift+Tab** to move the focus outline. Press **Enter** or **Space** to activate a button. In Mixer, use the arrow keys to adjust the selected slider in steps of five percentage points. **Esc** cancels a note edit or closes the panel.
- In **Mixer**, the green dot marks your default output. Icons distinguish speakers, headphones, Bluetooth, displays and other audio devices. A Bluetooth battery reading appears when a device can be matched.
- After saving a camera photo, choose **Open photo** or **Copy file**. During playback, a volume change briefly replaces track details and then restores them.
- Export a shelf image as PNG, JPEG, WebP or at half size. Select files and choose **Zip files** to save a ZIP next to the first selected file. The archive appears on the shelf for dragging, copying or sharing. To send a file to a phone, select **QR** on a trusted private network. Anyone with the HTTP link and network access can download it while the panel is open, for up to five minutes. A change to the default route’s IPv4 address ends the share. Clipboard QR codes encode text directly.
- Optional settings in `config.toml` include `weather_coordinates` (latitude and longitude sent to [Open-Meteo](https://open-meteo.com/en/docs)) and `calendar_file` (an absolute path to a local ICS file). Reminders use explicit start times within 15 minutes. Recurrence rules are not expanded.

### Shortcuts

| Keys | Action | Availability |
| --- | --- | --- |
| **Alt + Space** | Find apps, launch tools or calculate | Default |
| **Ctrl + Shift + O** | Select a screen region and copy recognized text | Default |
| **Ctrl + Shift + N** | Open notes | Enable in tray settings |
| **Ctrl + Shift + M** | Toggle the default microphone | Enable in tray settings |
| **Ctrl + Shift + T** | Keep the active window on top | Enable in tray settings |

If another app uses a shortcut, open the command palette or screen capture tool from the tray menu.

## Settings and privacy

- **Displays** — Select a monitor in the tray menu or let the island follow the pointer. Use **Alt** near the top edge to reach tabs behind the island.
- **Camera and mic** — Camera preview uses video only. Taking a photo or leaving the panel stops the camera. A meeting app may use a different microphone from the Windows default.
- **Storage** — Notes are plain text in `%APPDATA%\Pillfer\notes.md`. Clipboard history keeps up to 18 entries in memory, including up to six images.
- **Updates** — Check for updates from **System** or the tray. By default, Pillfer asks before applying a verified update.
- **Configuration** — Close Pillfer before editing `%APPDATA%\Pillfer\config.toml`.

<details><summary>Configuration example</summary>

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
vinyl_artwork = false
magnetic_reach = true
run_at_startup = false
pomodoro_minutes = 25
```

</details>

## Build from source
On Windows 10 or 11, install the [Rust toolchain](https://rustup.rs/) with the MSVC target and the C++ build tools.

```powershell
git clone https://github.com/mm4you/pillfer.git
cd pillfer
cargo test --workspace
cargo build --release
.\target\release\pillfer.exe
```

<details><summary>Architecture and implementation notes</summary>

### Architecture

The Rust workspace contains five crates.

```mermaid
flowchart LR
    P["island-providers<br/>SMTC · WASAPI FFT · CoreAudio · LRCLIB<br/>Clipboard/CF_HDROP · Native OCR · DDC/CI Brightness<br/>BT Battery · Privacy · Agent HMAC + Toasts"] -->|IslandEvent channel| W
    C["island-core<br/>Config · 240Hz Springs · Analytical SDF<br/>Pomodoro · Palette Math & App Index"] --> W["island-platform<br/>Win32 Stage · 1:1 Click-Through · TabGuard<br/>RegionPicker · WM_DROPFILES · Hotkeys · Tray"]
    W -->|IslandCommand channel| P
    W -->|UiSnapshot + PillLayout| R["island-render<br/>D3D11 + DirectComposition · Magnifier Capture<br/>HLSL Glass · JellySlider · Vinyl Art · D2D UI"]
    A["island-app (pillfer.exe)<br/>Embedded Icon · DPI-V2 · SingleInstance · Log"] --> W
```

See [docs/CHECKLIST.md](docs/CHECKLIST.md) for the live feature & implementation tracker.

### Implementation notes

### 1. Real-Time GPU Liquid Glass & Tactile UI Physics
- **Direct3D 11 + DirectComposition (`DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL` + `DXGI_ALPHA_MODE_PREMULTIPLIED`)** + **Direct2D / DirectWrite (`Segoe UI Variable Text`)** on a fixed `760×340` DIP logical stage with `32px` overscan.
- **Snell's Law Chromatic Glass (`liquid_glass.hlsl`, `ps_5_0`)**: 2-pass separable GPU Gaussian frost blur (`blur.hlsl`) over live `Magnification.dll` screen capture behind the island, clean `10:30 / 4:30` optical hairline, cursor proximity glow, and zero muddy outer black shadow (`shadow_alpha = 0`).
- **Tactile Controls**: Spring-animated **JellySlider** (velocity stretch + floating `%`/`mm:ss` value pill on hover/drag), optional **Spinning Vinyl Artwork** with concentric track ring, and subtle **Magnetic Reach** (`±2.5px` edge pull when hovering nearby outside the pill).
- **Idle island** shows local time on the left and the date (DD/MM) on the right. On laptops, hover to see battery level and charging status in the quick tools bar.

### 2. Smart 4-Signal `TabGuard` Auto-Dodge + 1:1 SDF Click-Through
- **Pixel-Exact Click-Through**: Dynamic `WS_EX_LAYERED | WS_EX_TRANSPARENT` synchronized 1:1 with the analytical Signed Distance Function (`sdf_island` in `geometry.rs` & `liquid_glass.hlsl`), `WM_NCHITTEST`, and `MA_NOACTIVATE` (focus-stealing disabled outside Palette input).
- **Tab avoidance (`TabGuard`)**: Monitors foreground window bounds (ignoring Desktop `Progman`/`WorkerW` and Taskbar `Shell_TrayWnd`) and retracts + yields clicks on frame 0 upon any of 4 signals:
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
- **Pomodoro Focus Timer**: Pin Focus from **Settings → Quick tools**. Choose a 15, 25, 45 or 60 minute preset with live countdown on the Compact pill and completion toast banner.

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

</details>

<details><summary>Development performance measurements</summary>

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

</details>

## License and music

Pillfer is released under the [MIT License](LICENSE) © 2026 [Nhựt Khang](https://github.com/mm4you).

Music: “VOGUE” by Don Toliver featuring Tame Impala and FKA twigs. Public trailer use was confirmed by the project owner.
