# Pillfer Implementation & Release Checklist

> Tài liệu theo dõi tiến độ **Pillfer** (`E:\aether-island` · [mm4you/pillfer](https://github.com/mm4you/pillfer)) giúp mọi agent / phiên làm việc tiếp theo đọc nhanh trạng thái hiện tại, các file liên quan và bước kế tiếp.

## 1. Nền tảng `v0.1.0` (Đã hoàn thành)
- [x] **Core D3D11 + DirectComposition + Direct2D/DirectWrite**: Fixed logical stage `760×340` DIPs, `DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL` + `DXGI_ALPHA_MODE_PREMULTIPLIED`, 240 Hz spring physics (`crates/island-core`, `crates/island-render`).
- [x] **Liquid Glass & Obsidian Shader (`ps_5_0`)**: Khúc xạ Snell RGB, 2-pass GPU Gaussian frost (`blur.hlsl`), `Magnification.dll` STA live capture, bỏ hoàn toàn quầng đen mờ (`shadow_alpha = 0`), MacBook Notch $C^1$ không rẽ nhánh (`liquid_glass.hlsl`, `geometry.rs`).
- [x] **Compact Marquee & 1:1 Click-Through + `TabGuard`**: Ticker dual-copy vô tận, né thanh tab 4 tín hiệu (`tab_guard.rs`), `WS_EX_LAYERED | WS_EX_TRANSPARENT` theo SDF 1:1.
- [x] **Providers v0.1**: WinRT SMTC + WASAPI loopback FFT + LRCLIB synced lyrics + CoreAudio master/app mixer + ConsentStore Cam/Mic + HMAC agent hook server (`crates/island-providers`).
- [x] **Repo & Release v0.1.0**: `https://github.com/mm4you/pillfer` (`main` + tag `v0.1.0`), GitHub Actions workflow `.github/workflows/release.yml`, MIT `LICENSE`, `README.md`.

---

## 2. Roadmap Nâng Cấp Toàn Diện `v0.2.0`

### Bước 1 — Flat Logo, Icon `.ico` & Core Types (`island-core`, `island-app`)
- [x] Lưu logo phẳng vào `docs/assets/pillfer-logo.png`, tạo `crates/island-app/assets/pillfer.ico` (multi-res 32×32 + 256×256) và nhúng qua `build.rs` (`winresource`).
- [x] Cập nhật `build_pill_icon()` khay hệ thống (`tray.rs`) sang viên thuốc đen + chấm trắng.
- [x] Nâng workspace `version = "0.2.0"`, thêm Windows features (`Graphics_Imaging`, `Media_Ocr`, SetupAPI, Dxva2, Clipboard) trong `Cargo.toml`.
- [x] Mở rộng `island-core`: `config.rs`, `state.rs`, `palette.rs` (`eval_math` + `PaletteIndex` + unit tests), `geometry.rs` (`reach_x`, `reach_y`, `HitZoneId`), `bus.rs` (`IslandEvent`/`IslandCommand`).

### Bước 2 — Native Windows Providers (`island-providers`)
- [x] `clipboard.rs`: Theo dõi `GetClipboardSequenceNumber()` (350ms), lịch sử 18 mục + `write_clipboard_text` + `write_clipboard_files` (`CF_HDROP`) + unit tests.
- [x] `ocr.rs`: Chụp GDI vùng chọn + `Windows.Media.Ocr` (`SoftwareBitmap`) -> copy text vào clipboard + Toast.
- [x] `brightness.rs`: DDC/CI (`Dxva2`) + fallback WMI laptop (`WmiMonitorBrightness`).
- [x] `system.rs`: Đọc pin thiết bị Bluetooth qua SetupAPI (`DEVPKEY_Bluetooth_Battery`) + `set_run_at_startup` (`HKCU\...\Run`).
- [x] `agents.rs`: Phát `IslandEvent::Toast` khi phiên AI chuyển `Working -> Done`.

### Bước 3 — Thẩm Mỹ V0.2 & Giao Diện 5 Tab (`island-render`)
- [x] `liquid_glass.hlsl` & `glass_pass.rs`: Áp dụng độ nghiêng từ tính `reach_x/reach_y`, giữ nguyên `shadow_alpha = 0.0`.
- [x] `ui_pass.rs`: `draw_jelly_slider` (giọt số nhô lên khi hover/kéo), `draw_vinyl_artwork` (đĩa than xoay + vòng tiến độ), thiết kế lại Idle Battery Pill cân đối 2 đầu (`%` trái + icon iOS phải), Compact Toast & Pomodoro countdown.
- [x] `ui_pass.rs`: Thanh 5 tab (`Media | Tools | Mixer | Agents | System`), đầy đủ sub-tab `Tools` (`Shelf | Clips | Focus | Cmd` + `OCR`), thanh Brightness, vòng context `%` cho AI Agents, pill pin Bluetooth + lưới 2×3 System.

### Bước 4 — Platform Wiring (`island-platform`)
- [x] `region_picker.rs`: Overlay toàn màn hình kéo chọn vùng OCR (`IDC_CROSS`, `Esc`/chuột phải hủy).
- [x] `window.rs`: `DragAcceptFiles` + `WM_DROPFILES`, hotkey `Alt+Space` (Palette) & `Ctrl+Shift+O` (OCR), bắt phím `WM_CHAR`/`WM_KEYDOWN` khi mở Palette, Magnetic Reach spring, Pomodoro tick, `+ Add File` picker, kích thước Expanded `392×174` / `404×178` & Idle Pill `94×26`.
- [x] `tray.rs`: Menu khay hệ thống mới (`Command Palette`, `Screenshot + OCR`, `Vinyl Artwork`, `Run at Windows Startup`).

### Bước 5 — Kiểm Chứng, Chụp Demo & Phát Hành GitHub `v0.2.0`
- [x] Chạy `cargo test --workspace` (**16/16** pass, **0** fail) & `cargo build --release` (`7,157,760` bytes, SHA-256 `a80f7b9ba2cbdb680b95004357fbe7b0ebe3b43539154b92b15c7378d36e797e`).
- [x] Chụp & kiểm tra trực quan 4 ảnh studio cho README (`compact-pill.png`, `expanded-glass.png`, `tools-panel.png`, `macbook-notch.png`).
- [x] Khởi chạy `target\release\pillfer.exe` live (`PID=5116`) & xác thực `WindowFromPoint` (`CLICKTHROUGH_OK=True`).
- [x] Cập nhật `README.md` v0.2.0, đồng bộ checklist, commit + tag `v0.2.0` & push lên `https://github.com/mm4you/pillfer.git`.
