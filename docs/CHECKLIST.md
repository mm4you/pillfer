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

---

## 3. Roadmap Nâng Cấp `v0.3.0` (Kế tiếp)

### 3.0. Tối Ưu Hiệu Năng Sâu (Zero-Idle CPU/GPU & 120Hz+ Mượt Mà)
- [ ] **Ưu tiên xử lý treo ứng dụng trước khi phát hành** — Windows Error Reporting ngày 13/12/2026 ghi nhận 4 lần treo Pillfer 0.2.0 và 1 lần AppHangTransient 0.3.0 lúc 15:48:28. Hai lỗi dwm.exe lúc 15:53:36 và 16:08:10 chưa xác định quan hệ nhân quả. Mã mới bỏ DwmFlush trên luồng giao diện, thử Present không chặn, giới hạn số sự kiện mỗi vòng và chỉ khởi tạo Magnification khi cần chụp nền. Đã biên dịch bản kiểm thử và chạy kiểm thử nhẹ. Chưa thay tệp phát hành đang có trên máy. Cần kiểm tra trên máy thử khi hàng đợi GPU đầy, ẩn/hiện, phát media và chuyển Obsidian/Liquid Glass. Không tự mở lại trên máy đang chẩn đoán.
  - Mở ảnh, file, thư mục, liên kết và ứng dụng gửi thông báo trên luồng OLE riêng. Giới hạn bốn lượt đồng thời, bỏ bấm trùng và bỏ phản hồi Camera cũ. Bài kiểm thử chặn ba luồng giả lập, nhận kết quả lượt thứ tư, từ chối lượt thứ năm và kiểm tra không đưa lỗi cũ trở lại màn hình. Chưa xác định đây có phải nguyên nhân sự cố WER.
  - Chuyển đọc thư mục Start Menu sang luồng nền. Chỉ cập nhật kết quả từ lần tìm tiếp theo để tránh đổi đích khi đang bấm. Đổi ngôn ngữ dùng lại danh sách đã quét.
  - `pillfer-responsiveness` lấy mẫu mỗi giây, ghi tên giai đoạn nếu qua hai khoảng lấy mẫu liên tiếp vẫn chưa có tiến triển, ghi một lần khi phục hồi. Không thu nội dung ghi chú hoặc Clipboard. Cảnh báo chưa xác định được nguyên nhân.
  - DXGI kiểm tra tín hiệu sẵn sàng với thời gian chờ 0 ms trước khi gửi lệnh vẽ. Tối đa một khung chờ, thử lại sau 8/32/100/500 ms khi bận kéo dài. Giảm tần suất chụp xuống 0 khi bị nghẽn. Luồng chụp ngừng yêu cầu mới nếu không nhận tín hiệu từ giao diện trong 500 ms. Giữ dấu phiên chụp cho tới khi đóng thay vì bỏ sau 15 khung.
  - Đọc hình nền trên luồng riêng. Giới hạn giải mã hình nền và ảnh bìa, tránh nhân đôi ảnh RGBA đầy đủ. Khi con trỏ đứng yên hoặc nhạc đang phát ở tab khác, chỉ vẽ lại nếu nội dung hiển thị thay đổi hoặc có chuyển động. Pomodoro chạy theo thời gian thực trôi qua thay vì thời lượng khung hình.
  - Giữ nhật ký phiên trước ở `%APPDATA%\Pillfer\pillfer.previous.log`. Khi bật `PILLFER_TRACE_FRAMES=1`, ghi số khung, số lượt chụp nền thành công, số lần bận, lỗi và trạng thái mỗi khoảng hai giây. Mẫu có chuyển trạng thái bị đánh dấu Mixed.
  - 13/12/2026 – `cargo test --offline --locked --workspace --quiet -- --skip pins_and_unpins_private_test_window --skip compile_all_hlsl_shaders` với `CARGO_BUILD_JOBS=1`, `RUST_TEST_THREADS=1`. Qua 67 bài, bỏ qua 8 bài có cờ ignore và loại 2 bài theo tên. Kiểm tra lệnh chờ trên Windows với luồng riêng, mô phỏng 1.000 lượt GPU bận, hồi phục sau nghẽn, dừng chụp khi mất tín hiệu và chuyển trạng thái hiển thị. Biên dịch debug toàn workspace thành công với một luồng.
  - 13/12/2026 – Chuyển truy vấn toàn màn hình qua Shell và DWM sang luồng riêng. Mô phỏng 10.000 lần kiểm tra trong lúc luồng phụ chưa trả lời. Chỉ giữ một yêu cầu đang xử lý, hết hạn trạng thái ẩn sau 2 giây và bỏ phản hồi cũ khi đổi màn hình.
  - 13/12/2026 – Chạy riêng hai bài WARP ngoài màn hình bằng `cargo test --offline --locked --workspace --quiet software_ -- --ignored --nocapture`. Đã trình bày 24 khung hình với 2 lần đổi kích thước trong 156 ms và 34 khung hình giao diện trong 895 ms. Thời gian này bao gồm chờ thử lại. Bài thử giữ tham chiếu vùng đệm để DXGI từ chối đổi kích thước, trả về DPI trước đó, rồi ép nhánh tái tạo thiết bị WARP trước khi vẽ. Chưa tái hiện mất thiết bị vật lý. Chưa mở Pillfer, chưa kiểm tra DirectComposition trên desktop hay GPU vật lý sau sửa.
  - 14/12/2026 – Build riêng chạy `cargo test --offline --locked --workspace --quiet`: 83 bài qua, 9 bài có cờ `ignore`. Chạy riêng hai bài WARP: 24 khung với 2 lần đổi kích thước trong 155 ms, và 54 khung giao diện trong 1,09 giây. Bài `render_quick_actions_at_125_percent` dùng DirectComposition với D3D11 hardware trình bày 54 khung trong 591 ms, gồm 100 lần thử lại và chân thông báo cập nhật. Bài này dùng cửa sổ kiểm thử, chụp nền tắt và chưa tạo tải GPU bão hòa.
  - [x] Đối chiếu Windows Error Reporting và hai nhật ký hiện có. Sự kiện AppHangTransient 0.3.0 lúc 15:48:28 ngày 13/12 không trùng khoảng nhật ký 15/12 và 17/12. Cả hai nhật ký đều không có cảnh báo mất tiến triển. Chưa đủ dữ liệu xác định nguyên nhân.
  - [x] Khi bật PILLFER_TRACE_FRAMES, từng mẫu ghi số sự kiện bàn phím, nút chuột và con lăn, thời gian chờ xử lý dài nhất (ms) và thời gian gọi render_frame dài nhất (µs). Không ghi nội dung phím. Độ trễ hàng đợi và thời gian dựng hình được đo riêng.
  - [x] Kiểm thử lại thiết bị WARP ngoài màn hình 24 khung, hai lần đổi kích thước. Hai bộ dựng WARP và DirectComposition trình bày 108 khung mỗi bộ. Thử đọc mẫu thời gian trong script đo với nhật ký giả lập.
  - Khi Windows khóa phiên, ngắt kết nối hoặc ngủ, ứng dụng tạm ẩn, dừng chụp nền, đóng Camera và QR. Khi mở lại, làm mới danh sách màn hình và kiểm tra thiết bị đồ họa. Đã đăng ký WTS thật trên cửa sổ ẩn và gửi sự kiện mô phỏng qua Win32. Đã thử khóa và ngủ chồng nhau, mất kết nối, phím âm lượng khi khóa và trường hợp ngắt rồi nối lại trong một vòng xử lý tin nhắn. Khi gửi khung thất bại, hạn thử lại tính từ thời điểm thất bại kể cả khi lần vẽ vừa rồi quá 8 ms.
  - [ ] Trên máy thử, thử chờ GPU, mất thiết bị, đổi màn hình, khóa/mở máy và bật/tắt chụp nền. Đo độ trễ đầu vào và tốc độ khung hình thực tế, kiểm tra không quay vòng khi GPU bận và không tăng bộ nhớ khi chạy lâu.
- [ ] **Khởi động cùng Windows** — Giữ tùy chọn trong Hệ thống và menu khay. Đọc trạng thái đăng ký khi mở app, chỉ lưu thay đổi sau khi Windows xác nhận, báo lỗi nếu thất bại. Kiểm tra bật/tắt, đăng nhập lại, mở trùng và bảo toàn nhật ký phiên chính. Đã xác nhận máy đang chẩn đoán đã tắt tự chạy và không còn tiến trình Pillfer.
  - [x] Đã thử bật, đọc lại đúng đường dẫn trong dấu ngoặc kép, tắt rồi đọc lại bằng khóa HKCU tạm ngoài Run. Mã bật khởi động đối chiếu nguyên lệnh Windows lưu. Đã thử cơ chế chống mở trùng bằng mutex Windows tên riêng và thư mục nhật ký tạm. Lần gọi thứ hai không thay đổi hai tệp log và sau khi thả mutex có thể khởi động lại. Đã chạy thêm tiến trình con bằng chương trình kiểm thử Windows. Khi mutex đang bị giữ, tiến trình con từ chối lần mở thứ hai, cả hai tệp log giữ nguyên. Khi thả mutex, tiến trình con mới nhận quyền và xoay log đúng. Còn thử đăng nhập và mở trùng ứng dụng đầy đủ trên máy thử.
  - Lưu config.toml bằng tệp tạm riêng cùng thư mục, thay trực tiếp để giữ bản cũ nếu thao tác thất bại. Đã khóa tệp thử trên Windows rồi mở khóa, kiểm tra lần ghi lỗi giữ nguyên từng byte và lần sau lưu được trạng thái mới. Có thông báo riêng khi Windows đổi chế độ tự chạy thành công nhưng lưu cấu hình lỗi.
  - 14/12/2026 – Chạy bản release cách ly từ tag v0.2.10 với tên khóa thử riêng. Lần mở trùng thoát với mã 0, phiên đầu tiếp tục chạy và nhật ký của nó giữ nguyên. Chưa kiểm chứng bật/tắt tự chạy hoặc đăng nhập lại trong phiên chính.
- [x] **Dirty-Frame Skipping & Idle Zero-Draw (`crates/island-platform/src/window.rs`)**: Thêm cờ `needs_render` — chỉ gọi `renderer.render_frame()` + `Present` khi có spring đang chạy, hover, media/marquee/FFT đang phát, animation hút file, Pomodoro/Toast hoạt động hoặc nhận `IslandEvent`/input mới. Khi Đảo ẩn hoàn toàn (`drop_opacity <= 0.01`) hoặc tĩnh hoàn toàn, dừng hẳn vòng render D3D11/D2D -> mục tiêu **~0% GPU, <0.2% CPU khi Idle**.
  - Giới hạn nhịp đổi độ sáng của biểu tượng Agent ở khoảng 30 khung/giây khi biểu tượng đứng yên. Giữ nhịp vẽ thông thường khi đổi bố cục hoặc nhận đầu vào. Bài kiểm thử mô phỏng một giây cho 29 khung do hiệu ứng này.
  - 14/12/2026 – TabGuard chỉ truy vấn cửa sổ dưới mép trên khi vùng con trỏ hoặc trạng thái né cần thông tin đó. Lấy lại kết quả ngay khi con trỏ quay vào vùng có thể kích hoạt. Thêm bài kiểm thử đi vào, rời mép và rời trạng thái né. Chưa đo phần CPU giảm trên phiên Pillfer thực tế.
  - So sánh trên máy thật ở Obsidian với biểu tượng Agent hiện, không phát nhạc và không chụp nền. Các khoảng mẫu lọc được ghi nhận 69,15 FPS trên EXE v0.2.9 đã phát hành (2 mẫu, 4,02 giây) và 32,35 FPS trên bản debug sau sửa (1 mẫu, 2,01 giây). Cả hai phản hồi khi đóng và không có cảnh báo UI hay lỗi vẽ trong các mẫu này. Không dùng kết quả ngắn này để so CPU/GPU hoặc kết luận độ ổn định dài hạn.
- [x] **Adaptive `Magnification.dll` Backdrop Capture (`crates/island-render/src/backdrop.rs`)**: Tạm dừng hoàn toàn luồng capture khi Đảo ẩn/parked hoặc đang dùng `MaterialMode::Obsidian`; khi Đảo tĩnh (không hover/không animation) hạ tần số chụp nền thích ứng xuống **10–15 Hz**, tự tăng lại **30–60 Hz** khi đang mở rộng, kéo thả hoặc di chuột qua.
  - Live và Hình nền lưu ảnh riêng. Bật Live thủ công có thể thử lại một lần nếu lần tắt bất thường kích hoạt cơ chế dự phòng. Đã kiểm tra đổi nguồn ảnh bằng dữ liệu mẫu, chưa thử lại chụp nền trên GPU vật lý.
  - 14/12/2026 – Tách nhịp chụp Live khỏi trạng thái mở bảng. Khi bảng Công cụ đã đứng yên, đo trên hai bản release cách ly cho thấy nhịp chụp 38,87 → 11,84 lần/giây, CPU 1,078% → 0,429%, GPU của tiến trình 4,576% → 1,250%. Working set tăng từ 133,63 lên 144,25 MiB trong cặp đo này. Còn thử lặp lại, đổi nguồn Live/Hình nền và xác minh nhịp tăng lại khi tương tác.
- [x] **Cache tài nguyên Direct2D / DirectWrite & Zero-Alloc Frame Loop (`crates/island-render/src/ui_pass.rs`, `crates/island-platform/src/window.rs`)**:
  - [x] Cache `IDWriteTextLayout` cho tiêu đề Compact marquee và các nhãn cố định (chỉ tạo lại khi đổi nội dung hoặc kích thước hộp).
  - [x] Cache các `ID2D1SolidColorBrush` thường dùng và tái sử dụng `Vec<HitZone>` (`clear()` thay vì cấp phát heap mới mỗi frame).
  - [x] Giới hạn cache ảnh bìa và ảnh thu nhỏ Clipboard. Đã giới hạn một bìa theo phiên bản, tối đa 6 ảnh thu nhỏ theo thứ tự dùng gần nhất và loại ảnh khỏi cache ngay khi nhận lịch sử mới kể cả khi đóng tab. Kiểm thử vòng đời tham chiếu đã qua. Đã tạo 128 lượt bìa 256 × 256 và ảnh thu nhỏ 64 × 64 trên Direct2D WARP, kiểm tra số bitmap giữ lại qua từng lượt và xóa hết khi nguồn trống. Ảnh đục được tải thẳng, bỏ một bản sao RGBA.
  - [x] Chỉ giữ bản cập nhật mới nhất của 5 loại trạng thái gồm media, phổ âm thanh, phiên âm thanh, âm lượng tổng và lịch sử Clipboard. Mô phỏng 10.000 vòng gửi 40.000 sự kiện âm thanh khi giao diện chưa nhận, còn 3 trạng thái tương ứng 3 loại đã gửi. Xác nhận thứ tự phản hồi sao chép và giải phóng tham chiếu ảnh cũ.
- [ ] **Tối ưu luồng nền Providers & Cân chỉnh Build (`crates/island-providers/`, `Cargo.toml`)**:
  - Chuyển các vòng poll cố định sang chu kỳ thích ứng (giảm tần suất khi Idle/Parked; tự tạm dừng FFT WASAPI loopback khi không có nhạc phát).
  - [x] Kiểm tra thêm `panic = "abort"` trong `[profile.release]` (đã có `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`) và rà soát dọn feature thừa trong `windows` crate.
  - Giữ unwind vì callback Magnification dùng `catch_unwind`. Đã bỏ ba feature Windows thừa, giữ StructuredStorage và Variant cho `IMMDevice::Activate`.
  - [x] SMTC chờ sự kiện, FFT chờ khi không hiển thị phổ nhạc, CoreAudio giảm tần suất lúc nghỉ và chỉ lấy danh sách phiên khi mở Mixer. Theo dõi pin và quyền riêng tư theo trạng thái Đảo.
  - [x] Tối ưu quét Agent và đo Obsidian hiện tĩnh ở DPI 125%. CPU 2,082% → 0,117%, GPU 0%, RAM 69,32 → 79,49 MiB. Hai lần đo đơn, không đại diện cho toàn bộ chế độ. Chi tiết trong README.
  - [x] Rà soát vòng theo dõi Clipboard. Khi nhận được sự kiện từ Windows, chỉ đọc khi số thứ tự thay đổi, đóng Clipboard trước khi giải mã chữ, ngừng tạo bản xem trước sau 46 ký tự. Nếu Clipboard đang bận, tăng thời gian chờ từ 50 ms đến 1 giây và đặt lại khi có bản sao mới. Có kiểm thử Unicode và thời gian chờ bằng dữ liệu giả.
  - [ ] Đo Clipboard khi ẩn, phát nhạc và mở rộng Liquid Glass trên máy thử, bao gồm trường hợp sao chép liên tiếp khi ứng dụng khác giữ Clipboard.
- [x] Thêm 2 unit test cho vòng vẽ và 1 test cho chu kỳ chụp nền.
- [ ] Đo CPU/GPU khi ẩn và kiểm tra trực tiếp chế độ Liquid Glass. Đã triển khai bỏ qua khung tĩnh, vẽ khung cuối khi ẩn, dừng chụp khi ẩn/parked/Obsidian, đặt chu kỳ chụp 83 ms khi tĩnh và 25 ms khi tương tác.
- [x] **Agent tùy chọn** — Tắt mặc định cả tab, quét phiên và máy chủ duyệt quyền. Cấu hình cũ chỉ có `hook_port` vẫn tắt. Đặt `agent_enabled = true` rồi mở lại để dùng. Có bài kiểm thử cấu hình và vùng bấm ở cả hai trạng thái.
- [ ] **Alt + Space** — Đã dùng chung ô EDIT và lớp vẽ DirectWrite với Ghi chú, tách riêng chuỗi tìm kiếm. Bài Win32 thay “ảnh” bằng “nhạc” giữa câu và kiểm tra Ghi chú không bị ghi đè. [Ảnh chọn chữ](assets/checklist/palette-edit.png). Còn kiểm tra Telex/VNI trực tiếp, chọn kết quả và đóng/mở lại.
- [ ] **Tối ưu RAM cho bản kế tiếp** — Pillfer đang chạy trên máy người dùng có khoảng 149 MiB working set và 119 MiB private bytes trong một mẫu quan sát. Chưa xác minh trạng thái Đảo lúc lấy mẫu, nên đây chưa phải benchmark trước tối ưu.
  - [ ] Đã trì hoãn giải mã hình nền và cấp texture Kính lỏng đến khi cần vẽ. Khi chuyển hẳn sang Obsidian, giải phóng bốn texture nền và bộ đệm tải lên. WARP đã kiểm tra 38 khung gồm chuyển giữa hai vật liệu, đổi DPI và dựng lại thiết bị. Còn xác minh Trực tiếp, Hình nền và Obsidian trên GPU vật lý sau thay đổi.
  - [ ] Sau ba giây không chụp, luồng Live giải phóng cửa sổ Magnification và hai vùng đệm điểm ảnh. Khi quay lại, tạo mới bề mặt và dùng hình nền dự phòng đến khi có khung Live mới. Đã kiểm tra thời hạn, dung lượng vùng đệm sau giải phóng và đổi ảnh nguồn bằng dữ liệu mẫu. Còn đo RAM và thử lặp lại nhiều lần trên GPU vật lý.
  - Có thể chạy `./scripts/measure-pillfer-memory.ps1 -WaitForLaunch -Seconds 120 -IntervalMs 50 -Csv target/startup.csv` trước khi mở ứng dụng trên máy thử hoặc dùng `-PillferProcessId` với PID đang chạy. Script ghi thời gian UTC, working set, private bytes và đỉnh working set của tiến trình vào tệp mới. Đã thử với tiến trình kiểm thử WARP ngoài màn hình, 47 mẫu trong 3 giây, đỉnh working set đo được 59,24 MiB và private bytes 48,43 MiB. Đây là số đo của tiến trình test, chưa phải benchmark Pillfer.
  - [ ] Đo working set và private bytes trước/sau trên cùng kiểu build và cùng cấu hình Windows ở các trạng thái ẩn, Obsidian, Compact phát nhạc và Kính lỏng mở. Script đo đã ghi working set và private bytes trung bình lẫn đỉnh trong khoảng đo ổn định. Còn ghi đỉnh lúc khởi động hoặc đổi chế độ và chạy thêm một phiên dài để phát hiện RAM tăng dần.
  - Đã sửa trường hợp dữ liệu ảnh vừa giới hạn nhưng cộng hình thu nhỏ vượt ngân sách, khiến việc chèn ảnh mới xóa các ảnh cũ. Kiểm thử với lịch sử đầy và ngân sách thu nhỏ xác nhận tất cả ID và ảnh cũ vẫn còn nguyên.
  - [ ] Clipboard nén ảnh DIB trong RAM nếu giảm được dung lượng, giữ nguyên khi ảnh khó nén và giải nén khi sao chép lại. Ngân sách lịch sử tính theo dung lượng vùng đệm thực giữ, gồm cả ảnh thu nhỏ. Ảnh mẫu 1080p giảm từ 6.220.840 xuống 28.562 byte ở phần DIB và khôi phục trùng từng byte. Còn đo toàn bộ tiến trình khi sao chép ảnh thật.
  - [ ] Hình thu nhỏ của DIB RGB không nén 24/32-bit đọc từ dữ liệu gốc và chỉ cấp ảnh đích tối đa 64 × 64 pixel. Với ảnh RGB 1080p, bỏ vùng đệm giải mã toàn ảnh khoảng 5,9 MiB. Đã so từng pixel với bộ giải mã cũ trên các mẫu có đệm dòng, thứ tự hàng trên xuống/dưới lên và header DIB thường/V5. Còn đo đỉnh RAM khi sao chép bằng Clipboard Windows thật.
  - [ ] Ảnh bìa SMTC nhả vùng đệm WinRT trước lúc giải mã. Với ảnh RGB/RGBA 8-bit, cắt viền đen bằng vùng ảnh tham chiếu thay vì nhân bản vùng lớn trước khi thu xuống 256 × 256. Đã đối chiếu từng pixel với luồng cũ ở ảnh rộng, ảnh dọc và ảnh vuông. Giới hạn tỉ lệ vùng nguồn trước khi phóng là 8:1, thử cả ảnh 8192 × 1 và 1 × 8191. Chạy `powershell.exe -NoProfile -File scripts/test-windows.ps1 -ArtworkChanges 32` với tham số `-MediaPath video/out/pillfer-demo-16x9.mp4` đã đổi 32 cặp tiêu đề và ảnh mẫu qua Windows SMTC, kiểm tra nội dung điểm ảnh thay đổi và giải phóng ảnh cũ. Trong 280 mẫu trên 11,04 giây của tiến trình kiểm thử, đỉnh working set 27,50 MiB, đỉnh private bytes quan sát được 10,28 MiB. Còn đo toàn ứng dụng khi đổi bài thật.
  - [ ] Kiểm tra RAM sau khi chép nhiều ảnh lớn, chuyển ảnh bìa liên tục, bật/tắt Live nhiều lần. Đối chiếu nhật ký treo, lỗi vẽ, số khung hoãn, CPU/GPU và báo cáo lỗi Windows. Ghi rõ kịch bản nào chưa đo hoặc sai trạng thái.
- [x] **Benchmark & Kiểm chứng hiệu năng**: Ghi lại bảng đo CPU %, GPU %, Working Set RAM (MB) ở 3 trạng thái (**Ẩn/Idle**, **Compact phát nhạc**, **Expanded Liquid Glass**) trước và sau tối ưu để đưa vào `README.md`.
  - Script đo đối chiếu PID, trạng thái và thời gian bao phủ từ nhật ký. Từ chối mẫu có chuyển trạng thái hoặc mất khoảng. Bài thử dữ liệu mẫu xác nhận trạng thái ổn định được nhận, trạng thái Mixed và khoảng trống bị từ chối. Hai lượt Windows với Đảo đang được tương tác bị từ chối đúng vì chuyển tab, con trỏ vào Đảo và có thông báo. Chưa có hàng CPU/GPU/RAM hợp lệ từ hai lượt này.
  - 14/12/2026 – Tách bộ đếm GPU khỏi vòng lấy mẫu CPU/RAM. Lấy mẫu working set và private bytes khoảng 250 ms/lần, ghi số khoảng GPU hợp lệ và để trống GPU khi không có dữ liệu cho PID. Thử bằng tiến trình PowerShell thật và nhật ký khung giả lập: 20 mẫu RAM trong 5,03 giây, ba khoảng bộ đếm GPU, không có mẫu GPU cho PID và trạng thái sai bị từ chối. Chưa dùng bài thử này để kết luận hiệu năng Pillfer.
  - 14/12/2026 – Đã đo trước/sau bằng hai EXE release cách ly ở Kính lỏng mở và Compact phát nhạc, mỗi lượt 10 giây sau 10 giây ổn định. Bản đối chứng từ tag v0.2.10, bản mới từ mã hiện tại. Compact dùng phiên SMTC chạy im lặng và Obsidian, đạt khoảng 64 khung/giây ở cả hai bản. Chưa xác minh 120 Hz. Xem bảng CPU/GPU/RAM trong README.
  - Lượt Ẩn/Idle đầu tiên trên bản mới bị từ chối vì phiên Windows Media đang tạm dừng vẫn giữ Đảo ở Compact. Nhật ký ghi `visible=true`, `media=true` và `playing=false`. Không đưa lượt này vào bảng.
  - [x] 14/12/2026 – Đo lại HiddenIdle bằng phiên media cục bộ tạm dừng với tiêu đề trống. Hai bản Obsidian cách ly từ v0.2.10 và bản có timer trước khi sửa menu, cùng chờ 16 giây rồi đo 10,02 giây. Mỗi bản có 39 mẫu RAM, 9 mẫu GPU, CPU 0,013%, GPU 0%, không vẽ hay chụp nền trong 4 khoảng nhật ký đầy đủ. Working set trung bình tăng 61,43 → 71,13 MiB, private bytes tăng 42,20 → 43,61 MiB. Còn đo dài với Clipboard và Agent hoạt động.
  - Đo riêng API chờ Win32 trên cùng máy, 64 lần với thời hạn yêu cầu 8 ms. Timeout `MsgWaitForMultipleObjectsEx` có trung vị 22,77 ms và p95 23,38 ms. Dùng [waitable timer độ phân giải cao](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw) làm tín hiệu kết thúc có trung vị 8,50 ms và p95 8,70 ms. Bài đo không chạy trong vòng UI, nên chưa quy kết tốc độ 64 FPS cho timeout này.
  - Đã dùng timer độ phân giải cao ở vòng chờ khi Đảo chuyển động và GPU chưa báo bận. Đo Compact ở hai bản release cách ly trước/sau thay đổi: 64,28 → 114,87 khung/giây, CPU 0,078% → 0,494%, GPU 4,138% → 8,091%. Bản mới có 17 lượt hoãn và 0 lỗi trình bày trong các khoảng nhật ký đầy đủ. Chưa đạt mốc 120 Hz trong lượt này. Còn đo lại và thử chạy dài.

### 3.1. Ưu Tiên Cao — Kéo File Thả Vào Đảo (Animation Hút Vào) & Tiện Ích Hằng Ngày

- [ ] **Tối ưu RAM và hiệu năng v0.3.0** — So sánh cùng máy, DPI, chất liệu và thời lượng trước/sau khi Đảo nghỉ, rê mở/đóng thanh tiện ích, phát nhạc, kéo độ sáng liên tục và bật/tắt Agent. Đo working set, private bytes, CPU/GPU, độ trễ khung hình và số lần ghi độ sáng. Lặp thao tác để phát hiện RAM tăng dần, kiểm tra bộ lấy mẫu dừng khi ẩn và không còn lệnh cũ sau khi thả chuột.
- [ ] **Độ sáng và tên ứng dụng** — Kéo nhanh, đảo chiều và thả ở mép trên màn hình thật. Kiểm tra mức cuối, tên Microsoft Edge và Google Chrome, đúng PID khi đổi âm lượng.
  - [x] Đã tách lệnh chỉnh độ sáng khỏi Clipboard, gộp mức chờ, giới hạn khoảng cách giữa hai lần ghi ít nhất 80 ms và bỏ phản hồi cũ. Thử mô phỏng 1.000 mức liên tiếp. [Ảnh bộ trộn](assets/checklist/outputs.png).
- [ ] **Thanh tiện ích khi rê chuột** — Giữ nguyên Đảo lúc rảnh. Rê chuột để hiện một hàng dưới Đảo, có biểu đồ CPU, GPU, RAM và lối tắt Âm thanh, Camera, Clipboard, Cài đặt. Mở trực tiếp từng bảng bằng một lần bấm. Cho phép ghim, bỏ ghim và sắp xếp, nhớ lựa chọn sau khi mở lại. Kiểm tra Pill và Notch, khi có nhạc, báo âm lượng, kéo thả, rời chuột và dừng lấy mẫu khi ẩn.
  - [x] Đã dựng [khi rảnh](assets/checklist/quick-bar.png), [khi phát nhạc](assets/checklist/quick-music.png) và [chỉnh thứ tự](assets/checklist/quick-editor.png). Đã kiểm tra ưu tiên kéo thả, âm lượng và đọc CPU, GPU, RAM thật. Còn kiểm tra chuột và ghim qua phiên chạy thực tế.


#### A. Kéo File Thả Vào Dynamic Island Giữ Đó + Animation Hút File Vào + Kéo Ngược Ra 2 Chiều
- [x] **COM OLE `IDropTarget` (`RegisterDragDrop`) + Phối hợp thông minh với `TabGuard` (`crates/island-platform/src/drop_target.rs`, `window.rs`, `tab_guard.rs`, `Cargo.toml`)**:
  - [x] Thêm feature `Win32_System_Ole` trong `Cargo.toml`, khởi tạo `OleInitialize` trên UI thread và đăng ký `RegisterDragDrop(hwnd, drop_target)`.
  - Khi người dùng đang kéo file (`CF_HDROP` từ Explorer/Desktop/Browser) tiến gần vùng đỉnh màn hình: phát hiện trạng thái drag file, **tạm tắt `TabGuard` né** (phân biệt rõ kéo *file* với kéo tab trình duyệt) và **tự hạ `WS_EX_TRANSPARENT`** để cửa sổ nhận được `DragEnter` / `DragOver` / `Drop` ngay cả lúc Đảo đang ẩn hoặc Idle.
- [x] **Trạng thái chờ nhận thả (Drop-Ready Magnetic Halo — `crates/island-core/src/state.rs`, `ui_pass.rs`, `liquid_glass.hlsl`)**:
  - Ngay khi `DragEnter` / `DragOver`, Đảo tự bật rơi xuống (nếu đang ẩn), phình rộng mượt thành khay nhận thả (*"Thả để giữ · N file"*), viền kính phát sáng theo màu nhấn (`accent rim glow`) + lực kéo từ tính bám nhẹ theo vị trí con trỏ đang cầm file.
  - Nếu người dùng kéo file ra ngoài không thả (`DragLeave`), Đảo tự thu hồi êm về trạng thái cũ.
- [x] **Animation hút file vào ("Suction / Swallow Vortex" — `crates/island-core/src/spring.rs`, `liquid_glass.hlsl`, `ui_pass.rs`)**:
  - Khi `Drop` xảy ra tại tọa độ `(drop_x, drop_y)`: sinh trạng thái `SuctionAnimState` (`sp_suction` spring + danh sách hạt/thẻ biểu tượng file).
  - Các thẻ/hạt file bay cong và co rút nhanh vào tâm Đảo; vỏ Đảo co nén rồi nảy đàn hồi (`volume-preserving squash & stretch` kiểu giọt nước nuốt trọn vật thể); shader `liquid_glass.hlsl` phát xung gợn sóng khúc xạ ánh sáng lan từ tâm ra viền (`suction_ripple_t`).
- [x] **Giữ file trên Đảo & Kéo ngược ra 2 chiều (`DoDragDrop`) + Lưu bền vững (`island-core`, `island-platform`, `island-providers`)**:
  - Giữ nguyên danh sách file đã thả trong `File Shelf` (hiển thị icon/tên/dung lượng, hỗ trợ kéo nhiều file cùng lúc, xóa từng file hoặc xóa tất cả); hiển thị badge gọn số lượng file đang giữ (ví dụ chấm nhỏ / pill `N files`) khi thu nhỏ để người dùng biết Đảo đang giữ file.
  - Kiểm tra đường dẫn Kệ trên luồng nền. Mỗi lượt có dải mã hàng riêng để danh sách cũ tải chậm không đẩy file mới xuống dưới. Đã thử thả file cục bộ trong lúc chặn luồng khôi phục, xóa, giữ nhóm chọn, tránh trùng và lưu lại danh sách khi luồng cũ chưa trả kết quả. Chưa đo khi mất kết nối ổ mạng thật.
  - [x] Tùy chọn lưu danh sách `shelf.json` trong `%APPDATA%\Pillfer\` để giữ lại file sau khi khởi động lại app (tự lọc bỏ path không còn tồn tại).
  - Triển khai COM OLE `IDataObject` + `IDropSource` + `DoDragDrop` khi người dùng kéo một mục *từ* `Tools -> Shelf` ra ngoài -> thả trực tiếp vào **Discord, Chrome, Zalo, Slack, Explorer** như NotchNook trên Mac (giữ song song nút `Copy` -> `CF_HDROP` để `Ctrl+V`).

**Tiến độ kiểm chứng Kệ file**
- [x] Kiểm tra COM trên Windows với cửa sổ thử nghiệm. Đăng ký, thu hồi và đăng ký lại thành công. Test `IDataObject` thật qua `DragEnter`, `DragOver`, `DragLeave` và `Drop` với hai file từ hai thư mục, chỉ chấp nhận sao chép.
- [x] Test TabGuard khi kéo file, chọn nhiều mục, khôi phục đường dẫn Unicode, lọc file đã mất và chuyển động hút file trong `island-core/src/shelf.rs`. Shader biên dịch thành công.
- [x] Kiểm thử chuyển động hút file theo thời điểm chạm ở 24, 60, 120 và 144 FPS mô phỏng, từ 1 tới 500 file. Tối đa 6 thẻ bay lệch nhịp, khay giữ kích thước đích 244 × 46 đến khi thẻ cuối vào tâm. Đảo nhận xung đàn hồi từng lần chạm, gợn kính bắt đầu từ lần đầu. Đã kiểm tra không còn vùng bấm của bảng cũ khi nhận file trên Pill và Notch ở DPI 125%.
  - Theo dõi vị trí chuột khi kéo khỏi mép Đảo. Chỉ mở, xóa hoặc chọn khi nhấn và nhả đúng mục. Đường dự phòng WM_DROPFILES cũng lấy vị trí thả để bắt đầu hiệu ứng. Đã kiểm tra ngưỡng kéo ở tọa độ âm, DPI 150% mô phỏng và nhả trên nút khác.
  - File trùng tên hiện thêm phần đường dẫn đủ để phân biệt. Kiểm tra hai Cargo.toml từ hai thư mục thật qua IDataObject giữ đúng cả hai đường dẫn. Đã xem ảnh Kệ với hai tên trùng ở 125% và kiểm tra vùng bấm trên cả Pill và Notch.
- [x] Kiểm tra viền nhận file, thẻ bay, gợn sóng và số lượng file sau khi thu trên Pill và Notch. Các ảnh dưới đây dùng shader của ứng dụng, nền thử và dữ liệu mẫu.

| Giai đoạn | Viên thuốc | Tai thỏ |
| --- | --- | --- |
| Chờ thả | ![Chờ nhận file](assets/checklist/file-ready.png) | ![Chờ nhận file](assets/checklist/file-ready-notch.png) |
| Thẻ đang bay | ![Hút file](assets/checklist/file-flight.png) | ![Hút file](assets/checklist/file-flight-notch.png) |
| Gợn sóng | ![Chạm tâm](assets/checklist/file-impact.png) | ![Chạm tâm](assets/checklist/file-impact-notch.png) |
| Đã giữ 4 file | ![Số file](assets/checklist/file-badge.png) | ![Số file](assets/checklist/file-badge-notch.png) |

- [x] Dùng cửa sổ Win32 ẩn để kiểm tra WM_NCHITTEST, kể cả tọa độ màn hình âm và dải thăm dò khi Đảo ẩn. Đã sửa sai lệch vùng bấm khi Đảo hút theo chuột, chuyển hình dạng hoặc GPU hoãn trình bày. Đối chiếu 11.385.750 tâm pixel với alpha từ shader D3D11 chạy WARP ở 100%, 125%, 150%, 200%, bỏ qua sai số làm tròn trong 0,0001 DIP sát biên.
- [ ] Kiểm tra khi Đảo ẩn bằng cách kéo file thật từ Explorer, kéo ngược ra bằng chuột và thử từng ứng dụng đích.

#### B. Chuyển Nhanh Thiết Bị Đầu Ra Âm Thanh (Audio Output Switcher)
- [x] **Thiết kế lại Đảo khi rảnh** — Khi không có trình phát hay hoạt động khác, Đảo trước đây chỉ hiện phần trăm pin, khiến bố cục trống và mất cân đối. Hiện giờ địa phương cùng mức pin và biểu tượng sạc, hoặc ngày/tháng trên máy bàn. Đã dựng sáu khung kiểm thử Pill và Notch với pin yếu, sạc đầy và không có pin.
- [ ] **Báo âm lượng khi dùng phím tăng, giảm, tắt tiếng**. Theo dõi thay đổi âm lượng tổng qua Core Audio, kể cả thay đổi từ Quick Settings. Hiện loa đơn sắc, thanh mức âm và phần trăm trong 1,4 giây từ lần thay đổi cuối. Khi mở bảng, tạm nhường vị trí banner cập nhật ở đáy cho âm lượng. Mixer dùng thanh âm lượng sẵn có. Giữ nguyên thông báo gốc của Windows.
  - [x] Đã đăng ký, đọc và hủy đăng ký theo dõi ba lần với thiết bị mặc định thật, giữ nguyên âm lượng máy. Mô phỏng 128 lần gọi liên tiếp chỉ xếp một yêu cầu đọc lại. Thử 80 khung trên mỗi bộ dựng WARP và DirectComposition ở DPI 125%, gồm các trạng thái loa 0%, 22%, 56%, 100% và tắt tiếng.
  - [x] Khi đang phát nhạc, tạm dùng toàn bộ Đảo thu gọn để hiện mức âm, sau đó trả lại nội dung và các nút. Cho phép hiện mức âm khi né thanh tab hoặc đang ẩn vì toàn màn hình. Khi toàn màn hình, thao tác chuột đi xuyên qua Đảo.
  - Hai trạng thái mẫu đã kiểm tra ở DPI 125% khi đang phát nhạc và khi Đảo rảnh đang sạc.

    ![Âm lượng trong lúc phát nhạc](assets/checklist/volume-playing.png) ![Giờ và trạng thái sạc](assets/checklist/idle-charging.png)

  - [ ] Kiểm tra nhấn và giữ phím vật lý, đổi đầu ra khi đang phát, chuyển từ ẩn sang hiện rồi tự thu lại trên bản chạy thật.
- [x] **Liệt kê & chuyển đổi thiết bị đầu ra mặc định (`crates/island-providers/src/audio.rs`, `crates/island-core/src/state.rs`, `bus.rs`)**:
  - Liệt kê các endpoint `eRender` đang hoạt động (`IMMDeviceEnumerator::EnumAudioEndpoints`) gồm tên hiển thị, loại thiết bị (Loa / Tai nghe / Bluetooth / HDMI) và trạng thái default.
  - Gọi COM `IPolicyConfig::SetDefaultEndpoint(device_id, eConsole / eMultimedia / eCommunications)` để chuyển đổi **Loa ↔ Tai nghe / Bluetooth** chỉ với 1 click, không cần mở Windows Settings.
- [x] **UI chọn thiết bị 1 click trong tab `Mixer` (`crates/island-render/src/ui_pass.rs`, `crates/island-platform/src/window.rs`)**:
  - Thêm dải chọn thiết bị gọn ngay trên đầu tab `Mixer`, đánh dấu thiết bị đang phát và ghép trực tiếp **% pin thiết bị Bluetooth** (từ SetupAPI đã có) cạnh tên tai nghe tương ứng.
  - Hiện Toast gọn trên Đảo khi chuyển thiết bị thành công.

- [x] Vẽ biểu tượng riêng cho loa, tai nghe, Bluetooth, màn hình và thiết bị khác. Khi Windows báo thay đổi đầu ra, đọc lại endpoint và mở lại luồng phổ nhạc nếu thiết bị đã đổi. Đã thử đăng ký callback thật, mô phỏng 128 tín hiệu liên tiếp, kiểm tra chuyển trang và loại bỏ thao tác trên danh sách thiết bị đã thay đổi. Chưa đổi thiết bị vật lý.

![Đầu ra và pin Bluetooth mẫu](assets/checklist/outputs-wireless.png)

- [ ] Thử chuyển giữa hai đầu ra vật lý và kiểm tra pin Bluetooth sau khi chuyển. Máy thử hiện có một đầu ra.

> **Tiến độ** — Đã thêm dải chọn đầu ra trong Mixer, phân trang, hiển thị pin Bluetooth khi ghép được thiết bị và phản hồi sau khi chọn. Đã đọc được một đầu ra mặc định trên máy thật và kiểm tra khôi phục bằng mô phỏng. Cần thử chuyển giữa hai đầu ra thật, kiểm tra pin và trạng thái sau khi chuyển.

#### C. Thông Báo Windows Trực Tiếp Trên Đảo (Live Notifications)
- [x] **Provider đọc thông báo hệ thống (`crates/island-providers/src/notifications.rs`, `Cargo.toml`)**:
  - Thêm feature `UI_Notifications_Management` + `UI_Notifications` trong `Cargo.toml`.
  - Tích hợp `Windows.UI.Notifications.Management.UserNotificationListener` (có xử lý kiểm tra quyền truy cập thông báo + hướng dẫn bật gọn nếu Windows chưa cấp quyền).
  - Đón thông báo mới theo thời gian thực từ **Zalo, Messenger, Slack, Teams, Outlook / Lịch họp** và trích xuất tên app, tiêu đề, nội dung ngắn, thời gian; hỗ trợ bộ lọc danh sách app (allow/mute list) trong `config.toml`.
- [x] **Hiển thị Banner Live Notification kiểu iOS trên Đảo (`crates/island-render/src/ui_pass.rs`, `crates/island-platform/src/window.rs`)**:
  - Khi có thông báo đến, Đảo tự mở rộng thành banner gọn hiển thị badge app + tiêu đề + 1 dòng nội dung (chạy chữ nếu dài), giữ trong ~4 giây (tạm dừng đếm ngược khi hover) rồi tự thu gọn mượt mà sau vài giây.
  - Click vào banner để mở/focus nhanh ứng dụng gửi thông báo hoặc bỏ qua (dismiss).

- [ ] Xác minh cấp và từ chối quyền trên gói MSIX đã cài, nhận và mở thông báo thật.

> **Tiến độ** — Đã thêm tùy chọn ở khay, bộ lọc theo ứng dụng và banner 4 giây. Test bộ lọc, đếm giờ khi rê chuột và bỏ qua đã qua. Đã đóng gói bằng `installer/build-msix.ps1` và kiểm tra tệp thực thi cùng quyền `userNotificationListener` trong MSIX. Gói chưa ký, chưa cài. Còn kiểm tra cấp hoặc từ chối quyền, nhận tin thật và mở ứng dụng gửi.

- Kiểm tra quyền định kỳ mỗi 10 giây khi theo dõi bằng sự kiện, ưu tiên dừng hoặc thu hồi quyền trước khi đọc tin tiếp theo. Dành một vị trí trong hàng đợi để báo mất quyền khi tin đến dồn dập. Hai bài thử mô phỏng đã qua. Nhấn trên banner cũ rồi nhả trên banner khác sẽ không mở tin mới.

#### D. Clipboard Ảnh (`CF_DIB`) Kèm Thumbnail
- [x] **Bắt & lưu lịch sử ảnh Clipboard (`crates/island-providers/src/clipboard.rs`, `crates/island-core/src/state.rs`)**:
  - Mở rộng watcher `GetClipboardSequenceNumber()` để nhận cả `CF_DIB` / `CF_DIBV5` bên cạnh `CF_UNICODETEXT` (bao gồm ảnh chụp Snipping Tool / `Win+Shift+S` và ảnh copy từ trình duyệt).
  - Chuyển đổi DIB sang BGRA/PNG thumbnail gọn (giới hạn kích thước & tối đa 6–8 ảnh trong RAM để tiết kiệm bộ nhớ) và hỗ trợ `write_clipboard_image` để paste lại chỉ với 1 click.
- [x] **Hiển thị thumbnail trong `Tools -> Clips` (`crates/island-render/src/ui_pass.rs`)**:
  - Render `ID2D1Bitmap` thumbnail bo góc sắc nét kèm kích thước ảnh (`WxH`) bên cạnh các mục text; click để nạp lại vào clipboard kèm Toast xác nhận.

- [ ] Thử dán ảnh từ Snipping Tool và trình duyệt vào ứng dụng khác qua lịch sử.

> **Tiến độ** — Đã nối `WM_CLIPBOARDUPDATE`, dự phòng bằng số thứ tự, hiển thị ảnh thu nhỏ và kích thước, bấm để chép lại DIB gốc. Tối đa 18 mục gồm 6 ảnh và 64 MiB dữ liệu ảnh gốc. Đã kiểm tra DIB và DIBV5 mẫu, màu, ảnh trùng, giới hạn số ảnh và dữ liệu lỗi. Cần thử ảnh từ Snipping Tool và trình duyệt, xem trực tiếp thumbnail rồi dán sang ứng dụng khác.

#### E. Đa Màn Hình Tự Bám Theo Chuột (Multi-Monitor Follow-Mouse)
- [x] **Nối `config.follow_mouse_monitor` vào vòng lặp cửa sổ (`crates/island-platform/src/window.rs`, `tray.rs`, `crates/island-core/src/config.rs`)**:
  - Thêm hàm liệt kê màn hình (`EnumDisplayMonitors`) và lấy `HMONITOR` theo `MonitorFromPoint(cursor_pos)`.
  - Khi `follow_mouse_monitor = true`: theo dõi màn hình chứa con trỏ (có debounce ~180–250ms tránh giật khi rà sát viền màn hình), tự tính lại `stage_left`, `stage_top`, `dpi_scale` theo đúng Per-Monitor DPI V2, gọi `SetWindowPos` + `renderer.update_stage_screen_rect(...)` và chạy hiệu ứng rơi xuống mượt trên màn hình đang thao tác.
  - Thêm mục **Follow Mouse Monitor** và danh sách **chọn màn hình cố định** (`Monitor 1`, `Monitor 2`, ...) trong menu khay hệ thống (`tray.rs`) + lưu `preferred_monitor` trong `config.toml`.

- [ ] Kiểm tra chuyển giữa hai màn hình khác DPI và cắm lại thiết bị khi ứng dụng đang chạy.

> **Tiến độ** — Đã thêm menu Màn hình, lưu tên thiết bị Windows, xử lý ngắt kết nối, chuyển sau 200 ms và cập nhật vị trí, DPI, vùng chụp nền, hiệu ứng rơi. Đã kiểm tra trên một màn hình 1920 × 1080 ở 125%, mô phỏng tọa độ âm ở 150%, đổi hướng sát mép và lưu cấu hình. Cần thử chuyển thật giữa hai màn hình khác DPI, rút và cắm lại khi đang chạy.

### 3.2. Bộ Tiện Ích Đa Dụng Mở Rộng (Power Utilities)

#### Điều hướng Công cụ
- [x] Kệ file và Clipboard có nút chuyển trang, con lăn không làm đổi âm lượng trong Công cụ. Giữ vị trí riêng cho từng danh sách và hiện kết quả Lệnh đang chọn.
- [x] Tìm kiếm tiện ích bằng tiếng Việt có dấu hoặc không dấu. Hiển thị kết quả ghi Clipboard sau khi Windows phản hồi.
- [x] Gọn hóa menu trong Đảo. Giữ bánh răng cho Hệ thống và nhãn chữ cho Âm lượng. Dùng một thanh bo tròn chung cho sáu biểu tượng SVG đơn sắc trong Công cụ, làm nổi mục được chọn hoặc đang rê chuột. Giữ thứ tự thao tác cũ.
  - Đã xem ảnh thử tab Công cụ và Hệ thống ở DPI 125%. Kiểm thử WARP và DirectComposition đi qua cả hai kiểu Đảo và kiểm tra vùng bấm Công cụ không chồng nhau. Còn thử điều hướng trực tiếp trên bản cài.
- [ ] Kiểm tra thao tác chuột, bàn phím và đọc chữ trên cả hai kiểu Đảo khi có thêm các tiện ích mới.

#### A. Tiện Ích Thao Tác Nhanh Hệ Thống (System Quick Actions — 1 Chạm)
- [x] **Global Mic Mute (`Ctrl+Shift+M` & 1 chạm trên Đảo — `crates/island-providers/src/audio.rs`, `ui_pass.rs`)**: Bật/tắt tiếng micro mặc định toàn hệ thống qua CoreAudio `eCapture` (`IAudioEndpointVolume::SetMute`), đồng bộ chấm đỏ/xanh trạng thái Mic trực tiếp trên Compact Pill khi đang họp Zoom/Meet/Teams/Discord.
- [x] **Caffeine — Chống Ngủ / Tắt Màn Hình (`crates/island-providers/src/system.rs`, `ui_pass.rs`, `tray.rs`)**: Bật/tắt 1 chạm bằng `SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)` (tùy chọn tự tắt sau 30m/1h/2h), hiện icon tách cà phê gọn trên Đảo khi đang kích hoạt.
- [x] **Ghim Cửa Sổ Luôn Nổi Trên Cùng (`Ctrl+Shift+T` — `crates/island-platform/src/window.rs`)**: Toggle `HWND_TOPMOST` / `HWND_NOTOPMOST` cho cửa sổ đang focus (`GetForegroundWindow`) kèm Toast xác nhận tên app đang ghim.

> **Kiểm chứng chống ngủ** — Đã đọc lại cờ thực thi trên Windows sau khi bật và tắt. Kiểm tra thời điểm hết hạn bằng đồng hồ mô phỏng cho 30, 60 và 120 phút, chưa chờ hết thời gian thực. DirectComposition đã vẽ thành công tám trường hợp ở 125% cho Pill và Notch, thu gọn và mở rộng, micro bật và tắt. Đã sửa vùng bấm tách cà phê chồng 3 DIP lên Kệ file. Chạy lại bằng `cargo test --workspace --locked -- --include-ignored` trên máy có màn hình, micro và đầu ra âm thanh.

- [ ] Kiểm tra phím tắt mic trong cuộc gọi và phím ghim với một ứng dụng khác.

> **Tiến độ micro** — Đã đọc micro mặc định thật qua CoreAudio. Test mô phỏng xác minh bật, tắt, lỗi đọc, trạng thái thay đổi bên ngoài và đọc lại sau khi ghi. Phím tắt bật theo lựa chọn ở khay. Chưa thay đổi micro thật hoặc thử trong cuộc gọi.

> **Tiến độ ghim cửa sổ** — Bật phím trong menu khay để tránh chiếm Ctrl+Shift+T của trình duyệt theo mặc định. Đã kiểm tra bật và bỏ cờ topmost trên cửa sổ Win32 thử nghiệm. Cần xác minh phím tắt và thông báo tên ứng dụng khi thao tác trong ứng dụng khác.

#### B. Ghi Chú Nhanh, Hẹn Giờ & Công Cụ Thông Minh (`Tools`)
- [x] **Quick Notes & Mini Todo (`Ctrl+Shift+N` — `crates/island-core/src/state.rs`, `ui_pass.rs`, `window.rs`)**: Mở khung ghi chú nhanh ngay trên Đảo (`Tools -> Notes`), hỗ trợ tạo/sửa nhiều ghi chú ngắn & checklist việc cần làm trong ngày, tự động lưu cục bộ `%APPDATA%\Pillfer\notes.md`, copy 1 click và ghim 1 dòng nhắc việc quan trọng trực tiếp lên Compact Pill.
  - [x] **Nhập trực tiếp vào ô Ghi chú** — Trong Công cụ → Ghi chú, bấm một lần vào ô nhập để đặt con trỏ ngay tại vị trí bấm. Gõ tiếng Việt, dán, chọn và sửa văn bản ngay trong ô. Chữ đang ghép dấu phải hiện ở con trỏ ngay từ phím đầu tiên, không qua popup nhập trung gian. Nhấn Enter hoặc bấm Thêm/Lưu để lưu nội dung.
- [x] **Bấm giờ và chỉnh phút Tập trung** — Giữ đồng hồ bấm giờ trên Đảo và trong Tập trung. Nút −/+ thay đổi một phút, kể cả khi Pomodoro đang chạy, và giữ phần thời gian đã trôi. Đã bỏ hẹn giờ rời, giờ thế giới và điểm vào Lệnh trong hàng Công cụ theo yêu cầu. Còn thử click qua các bước trên bản cài Windows.
- [x] **Command Palette Thông Minh: Đổi Đơn Vị, Tiền Tệ & Dịch Nhanh (`crates/island-core/src/palette.rs`, `crates/island-providers/`)**: Gõ trực tiếp trên `Alt+Space` để quy đổi đơn vị (`12 km to mi`, `32 c to f`, `500 mb to gb`), quy đổi tiền tệ (`100 usd to vnd`, cache tỷ giá nền), hoặc dịch nhanh cụm từ (`tr ...`) không cần mở trình duyệt.

- [ ] Kiểm tra nhập tiếng Việt bằng bộ gõ thật, lưu ghi chú và chỉnh phút trên bản cài.

> **Tiến độ ghi chú** — Bản cục bộ dùng ô nhập Windows. Đã xác nhận ô nhận bàn phím trên Pillfer đang chạy ở 125%. Kiểm thử riêng đã qua các bước chuyển phím thành chữ, xóa, nhập tiếng Việt, di chuyển con trỏ, lưu và đọc lại tệp Markdown tạm. Đã kiểm tra vùng bấm trên cả hai kiểu Đảo. Đã kiểm thử riêng việc hiển thị từng bước ghép dấu và chỉ ghi từ đã chốt. Còn thử bộ gõ tiếng Việt thực tế để xác nhận hết popup, dán, lưu qua Enter và nút Thêm rồi mở lại ứng dụng với dữ liệu thử.
>
> **Tập trung và tra cứu** — Phạm vi cập nhật theo yêu cầu người dùng. Bỏ hẹn giờ rời và hàng UTC, Mumbai, Tokyo. Giữ Pomodoro với nút −/+ chỉnh mỗi lần một phút và đồng hồ bấm giờ trong Tập trung. Bỏ nút Lệnh khỏi hàng Công cụ, giữ Alt + Space để tìm nhanh. Tỷ giá và dịch vẫn dùng qua ô tìm nhanh.

#### C. Xử Lý File & Chia Sẻ Nhanh Sang Điện Thoại (Mở Rộng `File Shelf`)
- [x] **Quick File Actions trên `File Shelf` (`crates/island-providers/`, `ui_pass.rs`)**: Nút thao tác nhanh trên file đang giữ trên Đảo: **Chuyển đổi / nén / resize ảnh (`PNG ↔ JPG ↔ WebP`)** tận dụng ngay crate `image` có sẵn, **Nén nhanh `.zip`** nhiều file đang giữ, **Copy Path** hoặc mở thư mục chứa file.
  - Đã thêm Chép đường dẫn cho một hoặc nhiều tệp và Mở thư mục khi chọn một tệp. Bài thử kiểm tra nhóm chọn, thư mục cha và vùng bấm trong 46 khung WARP. Đã thêm Nén ZIP cho các tệp đã chọn. Gói được ghi ở thư mục của tệp đứng đầu trong nhóm chọn, không ghi đè tệp đích. ZIP được thêm vào Kệ sau khi tạo. Bài thử kiểm tra nội dung sau giải nén, tên thành viên trùng nhau và dọn tệp tạm nếu thiếu tệp nguồn. Chọn một PNG, JPG hoặc WebP để xuất PNG, JPG chất lượng 82, WebP hoặc PNG 50% kích thước. Tệp mới được thêm vào Kệ. Đã kiểm tra tên Unicode, xung đột tên, kích thước và độ trong suốt.
  - [x] Hiện kết quả xuất ảnh và nén ZIP ở cuối Kệ file khi bảng còn mở.
  - [ ] Thử trực tiếp các thao tác xuất ảnh và ZIP trên bản cài.
- [x] **QR Share & Local LAN File Drop (Gửi File/Link Sang iPhone/Android — `crates/island-providers/`, `ui_pass.rs`)**: Tạo **QR Code tức thì** ngay trên Đảo cho text/URL trong Clipboard hoặc bật **link tải tạm thời qua mạng LAN Wi-Fi** (tận dụng `tiny_http` có sẵn, tự đóng sau 5 phút & kèm mã phiên ngẫu nhiên) để quét mã từ điện thoại nhận ngay file đang giữ trên `File Shelf`.

  - [x] Clipboard tạo mã cho văn bản tối đa 512 byte. Khi chọn một file, Kệ file tạo đường dẫn HTTP trên IPv4 riêng với mã phiên ngẫu nhiên 16 byte. Đóng bảng hoặc hết 5 phút sẽ dừng nhận yêu cầu. Đã thử hai lượt tải và đường dẫn sai qua loopback.
  - [x] Kiểm thử QR qua loopback với đường dẫn sai, hai lần tải đúng và thay đổi mạng mô phỏng. Kiểm tra lại IPv4 của đường mặc định mỗi giây khi chờ hoặc đọc file. Dừng đọc khối tiếp theo khi phiên bị hủy hoặc hết hạn.
  - [ ] Quét bằng điện thoại trên cùng mạng Wi-Fi và kiểm tra khi chuyển mạng.

#### D. Photo Booth, Telemetry & Thời Tiết / Lịch Họp
- [x] **Photo Booth Mini trên Đảo**
  - [x] Sau khi lưu PNG, chọn **Mở ảnh** để xem bằng ứng dụng mặc định hoặc **Chép file** để dán trực tiếp. Kiểm thử đường dẫn trả về sau khi lưu và vùng bấm của ba nút sau khi chụp.
  - [x] **Chép ảnh** ngay từ [màn xem lại](assets/checklist/camera-Review.png). Đã giải mã lại DIB với sáu bộ lọc và bốn độ rộng để kiểm tra màu, chiều và phần đệm.
  - [x] [Quay lại ảnh vừa lưu](assets/checklist/camera-recent.png) sau khi thu Đảo, kể cả thu trong lúc lưu. Chỉ giữ đường dẫn trong phiên. Đã thử cả lưu thất bại và quay lại trước khi lưu xong, không bật webcam.
  - [ ] Thử chụp bằng webcam thật, mở PNG và dán file vào ứng dụng chat.
  - **Soi gương webcam** · Mở bản xem trực tiếp lật ngang và tắt webcam khi đóng khung.
  - **Chụp ảnh đơn** · Bấm chụp, xem lại và lưu ảnh vào máy.
  - **LUT màu có sẵn** · Noir (đen trắng tương phản), Lạnh (ánh xanh), Ấm (ánh vàng), Trắng sáng (tông sáng trung tính) và Hồng (ánh hồng nhẹ). Có tùy chọn Màu gốc. Xem trước trực tiếp và áp dụng màu đang chọn vào ảnh chụp.
  - 14/12/2026 – Bản 0.2.11 có **Công cụ → Camera**, mở video khi người dùng chọn Camera, dừng khi chụp hoặc rời bảng. Xem lại, chụp lại hoặc lưu PNG vào thư mục Ảnh/Pillfer. Mở từ biểu tượng máy ảnh [Lucide](https://lucide.dev/icons/camera) ở bên cạnh Tập trung. Sáu nút màu dùng ảnh thu nhỏ từ cùng khung gốc, viền sáng cho màu hiện tại. Ẩn cột màu khi xem lại ảnh. Lưu tối đa một khung chờ xử lý và dùng lại bitmap Direct2D.
  - Đã thử bằng ảnh mẫu qua SoftwareBitmap Windows, xác minh thứ tự kênh màu, chiều lật, kết quả sáu LUT, nội dung PNG sau khi mở lại và tín hiệu dừng khi đóng lúc khởi tạo. WARP và DirectComposition đã chạy 102 khung mỗi bộ ở DPI 125%, gồm Phần cứng và Camera đang xem, chụp, lưu và báo lỗi thiết bị trên Pill và Notch.
  - Chưa bật webcam thật theo yêu cầu. Còn xác minh cấp quyền, camera vật lý, độ trễ, mức dùng CPU/GPU/RAM và đèn camera tắt sau khi chụp hoặc rời tab. Windows SDK đã đóng gói MSIX thử thành công. Đã xác minh EXE khớp từng byte, có quyền webcam và không yêu cầu microphone. Gói chưa ký, chưa cài.
- [x] **Theo dõi phần cứng và tốc độ mạng** trong Hệ thống → Phần cứng (`crates/island-providers/src/hardware.rs`). Hiện cảnh báo khi pin còn tối đa 15% và đang dùng pin hoặc RAM từ 90%.
  - [x] Đọc tải CPU, GPU, RAM đã dùng/tổng, tốc độ mạng và dung lượng theo ổ. Nhiệt độ phụ thuộc cảm biến, dấu — khi chưa có số đo. Chỉ lấy mẫu khi mở bảng.
  - 14/12/2026 – Kiểm tra trực tiếp trên Windows đọc được tải CPU/GPU, RAM, mạng, dung lượng ba ổ, nhiệt độ GPU và SSD. Máy thử chưa cấp nhiệt độ CPU. Đã xác nhận luồng lấy mẫu dừng khi đóng. Hai bộ thử giao diện 125% mỗi bộ qua 102 khung, gồm phân trang ổ đĩa với dữ liệu mẫu.
  - [ ] Kiểm tra thêm nguồn nhiệt độ CPU trên máy chạy LibreHardwareMonitor, máy nhiều GPU và thời gian mở lâu.
- [x] **Weather & Lịch Họp Sắp Tới (Upcoming Event Mini-Card — `crates/island-providers/src/weather.rs`, `ui_pass.rs`)**: Hiện thời tiết & nhiệt độ hiện tại (Open-Meteo miễn phí không cần API key, cache 30 phút) và nhắc lịch họp sắp diễn ra trong 15 phút tới (đọc lịch `.ics` / Windows Calendar) kèm nút mở link họp 1 click.

  - Đặt weather_coordinates và calendar_file trong config.toml. Đã thử UTC, múi giờ IANA, sự kiện hủy, dòng bị ngắt và khoảng nhắc 15 phút. Hỗ trợ sự kiện có DTSTART cụ thể, chưa mở rộng quy tắc lặp RRULE.
  - [x] Đọc nhiệt độ và mã thời tiết qua kết nối thật với tọa độ mẫu.
  - [ ] Thử mở liên kết từ lịch của người dùng.

### 3.3. Ưu Tiên Trung Bình — Hoàn Thiện Sản Phẩm Mở Cho Cộng Đồng GitHub

#### A. Preset Giao Diện 1 Chạm & Bảng Cài Đặt Ngay Trong App
- [x] **Hệ thống Theme Presets (`crates/island-core/src/config.rs`, `crates/island-render/src/shaders/liquid_glass.hlsl`, `ui_pass.rs`)**:
  - Định nghĩa 4 bộ theme chọn 1 chạm: **iOS 26 Crystal** (kính trong khúc xạ sáng), **Midnight Obsidian** (đen sâu OLED chuẩn iPhone), **Frosted Light** (kính mờ tông sáng thanh thoát), **Warm Amber** (kính ấm dịu mắt ban đêm).
  - Mỗi preset tự đồng bộ các thông số vật liệu (`material_mode`, `glass_refraction_strength`, `glass_chromatic_aberration`, `glass_bevel_px`, `glass_thickness`, tint màu nền & viền).
- [x] **Bảng Cài Đặt trực tiếp trên UI (`ui_pass.rs`, `window.rs`, `config.rs`)**:
  - Bổ sung ngăn/chế độ Cài đặt trong tab `System` (hoặc mở từ khay hệ thống) cho phép chỉnh trực tiếp bằng `JellySlider` & nút gạt: chọn Theme Preset, độ khúc xạ kính, độ rộng đảo, thời lượng Pomodoro (`15/25/45/60m`), bật/tắt Follow-Mouse, và tùy chỉnh phím tắt toàn cục (Palette / OCR) với đăng ký lại `RegisterHotKey` ngay không cần khởi động lại app hay sửa tay `%APPDATA%\Pillfer\config.toml`.

  - Hệ thống → Tùy chỉnh có bốn preset, hai thanh kéo, bốn thời lượng, theo chuột và hai lựa chọn cho mỗi phím tắt. Đăng ký tổ hợp mới trước khi gỡ tổ hợp cũ. Đã chạy 126 khung mỗi bộ WARP và DirectComposition, kiểm tra vùng bấm và ảnh bảng cài đặt.
  - [x] Bảng lệnh hiển thị Ctrl+Alt+O khi chuyển sang tổ hợp OCR thay thế.
  - [ ] Kiểm tra chuyển phím nóng trực tiếp và xung đột với ứng dụng khác trên bản cài.

#### B. Tự Cập Nhật 1 Click (In-App Self-Update) & Đóng Gói Cài Đặt (`winget` / Installer)
> **Tiến độ** — Kiểm tra nền sau khi mở và mỗi 8 giờ. Menu khay có nút kiểm tra và mở trang bản phát hành. Đã kiểm tra SemVer theo kênh đang dùng và xác minh tải EXE v0.2.0 từ GitHub khớp SHA-256 (7.160.320 byte). Menu khay có thao tác cập nhật và khởi động lại, tải và kiểm tra gói trong luồng nền, giữ EXE cũ theo phiên bản và trả lại nếu không khởi chạy được bản mới. Đã thử thay một EXE Windows đang chạy trong thư mục tạm và mô phỏng lỗi khởi chạy. Tab Hệ thống có nút kiểm tra rồi chuyển sang nút cài khi có phiên bản mới. Hiện phần trăm tải và trạng thái xác minh trên Đảo. Hai bài WARP ngoài màn hình đã qua, trong đó bài giao diện vẽ 38 khung gồm nút cập nhật và trạng thái đang tải. Tải lại gói GitHub thật xác nhận tiến độ tăng đến 100% và khớp SHA-256. Đã thêm nút Để sau đến lần mở tiếp theo và Bỏ qua bản này lưu theo tag. Kiểm tra thủ công hiện lại bản đã ẩn. Đã kiểm tra vùng bấm bằng WARP và tương thích cấu hình cũ. Đã thêm cấu hình download_updates_in_background, mặc định tắt. Khi bật, bản hợp lệ được tải sẵn rồi kiểm tra lại SHA-256 và kênh phiên bản ở lần mở kế tiếp. Có bài thử từ chối tệp hỏng, bản đã bỏ qua và bản thử nghiệm trên kênh chính. Đã thêm dọn EXE cũ ở lần mở tiếp theo sau khi bản mới trình bày khung hình đầu tiên và xác nhận đúng phiên bản. Bài thử kiểm tra giữ bản chưa xác nhận, giữ tệp sao lưu khác và chỉ xóa EXE cũ tương ứng. Còn bộ cài cho thư mục cần quyền quản trị và kiểm thử cập nhật bằng hai bản Pillfer thực. Sau alpha.2, bản mới xác nhận sau khung hình đầu. Nếu tiến trình mới thoát trước đó, bản cũ được đặt lại. Bài thử với tiến trình Windows thoát ngay đã qua. Nếu bản mới vẫn chạy quá 15 giây mà chưa vẽ, giữ bản sao cũ để tránh ngắt một phiên còn đang khởi động.

- [x] **In-App Self-Update 1 Click (`crates/island-providers/src/updater.rs`, `ui_pass.rs`, `tray.rs`, `config.rs`)**:
  - Kiểm tra ngầm `https://api.github.com/repos/mm4you/pillfer/releases/latest` khi mở app và định kỳ 6–12 giờ (so sánh semver với `env!("CARGO_PKG_VERSION")`), kèm nút **Check for Updates** trong tab `System` và menu khay hệ thống.
  - Hiện chấm nhỏ / banner gọn trên Đảo (*"Có Pillfer vX.Y.Z — Cập nhật ngay"*) kèm tóm tắt changelog ngắn, nút **Cập nhật** / **Để sau** / **Bỏ qua bản này**; hỗ trợ tùy chọn trong `config.toml`: **Hỏi trước khi cập nhật** (mặc định) hoặc **Tự tải ngầm sẵn** để áp dụng ở lần mở app kế tiếp.
  - Banner cập nhật nội bộ dùng logo Pillfer có sẵn, hiển thị phiên bản và mở tab Hệ thống khi bấm. Đã xem ảnh thử WARP trên hai vật liệu.
  - Cơ chế tự thay thế `.exe` an toàn 1 click trên Windows: tải `pillfer-win-x64.exe` + `SHA256SUMS.txt` kèm thanh tiến trình ngay trên viên thuốc -> xác thực khớp **100% SHA-256** -> đổi tên bản đang chạy thành `pillfer.exe.old`, đặt bản mới vào `pillfer.exe`, tự khởi chạy lại bản mới và dọn `.old` ở lần mở tiếp theo (nếu cài trong thư mục cần quyền Admin như `Program Files`, tự chạy bộ cài `pillfer-setup-x64.exe`).
  - [ ] Thử cài đặt thật từ thư mục bị giới hạn ghi và cập nhật hai bản đã cài. Nhánh cập nhật thủ công đã chọn gói Setup khi không có quyền ghi và kiểm tra SHA-256 riêng cho gói.
- [ ] **Bộ cài đặt Inno Setup & Manifest `winget` (`installer/pillfer.iss`, `.github/workflows/release.yml`)**:
  - Viết script Inno Setup tạo `pillfer-setup-x64.exe` (tùy chọn tạo shortcut, bật Run at Startup, gỡ cài đặt sạch), tích hợp tự build trong GitHub Actions release workflow.
  - Đã biên dịch thử bộ cài x64 bằng Inno Setup 6.7.3 và tạo đủ ba gói EXE, ZIP, Setup kèm SHA-256. Lượt thử dùng EXE alpha.1 có sẵn và kiểm tra bước đóng gói. GitHub Actions đã cấu hình để tạo bộ cài khi build release. Đã thử cài và gỡ bản sao vào thư mục riêng với shortcut, tự chạy và mở app đều tắt. Xác minh EXE cài khớp SHA-256 và mục tự chạy giữ nguyên. Còn dựng bản mới trên GitHub và thử tuỳ chọn tự chạy, shortcut, nâng cấp giữa hai bản đã cài.
  - Đã chạy lại `winget validate` thành công với manifest 0.2.9 trong kho.
  - Chuẩn bị bộ manifest `winget` (`mm4you.pillfer`) để người dùng không rành tải file rời cài chỉ bằng 1 lệnh `winget install mm4you.pillfer`. Manifest v0.2.9 đã qua winget validate và SHA-256 khớp bộ cài đã phát hành. Còn gửi và được duyệt vào kho WinGet công khai.

#### C. Thiết Kế Lại Menu Khay Hệ Thống Cho Đẹp (Tray Menu Redesign)

- [ ] **Thiết kế lại toàn bộ menu chuột phải ở khay hệ thống theo ảnh góp ý Pillfer v0.2.12** — Cả mục mở thêm lệnh cũng dùng giao diện Pillfer. Chia nhóm rõ, icon đồng bộ, phím tắt căn phải, trạng thái bật/tắt và menu con dễ nhận biết. Giữ đủ Bảng lệnh, OCR, hình dạng, chất liệu, nền, đĩa than, tự ẩn, né tab, toàn màn hình, thông báo, tự khởi động, phím tắt, chống ngủ, màn hình, ngôn ngữ, cập nhật, bản phát hành, tệp cài đặt và Thoát. Giữ menu Windows dự phòng khi lỗi đồ họa. Kiểm tra bàn phím, DPI, mép màn hình và cả hai ngôn ngữ.

- [x] **Giai đoạn 1 — Menu native gọn gàng, có icon & dấu tick (`crates/island-platform/src/tray.rs`, dùng `muda` của `tray-icon`)**:
  - Đổi các dòng `...: ON / OFF` thành **`CheckMenuItem` có dấu ✓** (chỉ ghi tên, ví dụ `✓ Tự ẩn kiểu giọt nước`), bỏ chữ `(Switch to ...)` rườm rà.
  - Lựa chọn nhiều trạng thái chuyển thành **menu con có chấm chọn**: `Hình dạng ▸ Viên thuốc · Tai thỏ`, `Chất liệu ▸ Kính lỏng · Obsidian`, `Nền kính ▸ Trực tiếp · Hình nền`, `Ngôn ngữ ▸ Tự động · Tiếng Việt · English`.
  - Thêm **icon nhỏ đơn sắc** (`IconMenuItem`, vẽ từ cùng bộ icon với Đảo) trước từng mục; phím tắt căn phải bằng `Accelerator` (`Alt+Space`, `Ctrl+Shift+O`, `Ctrl+Shift+N`, `Ctrl+Shift+B`).
  - Sắp xếp lại theo nhóm, có đường kẻ phân cách:
    1. Dòng tiêu đề mờ `Pillfer v0.3.0` (+ chấm `Có bản cập nhật` nếu có).
    2. **Hành động nhanh**: Bảng lệnh nhanh · Chụp + Nhận dạng chữ · Ghi chú nhanh · Photo Booth.
    3. **Giao diện**: Hình dạng ▸ · Chất liệu ▸ · Nền kính ▸ · Theme ▸ · Ảnh bìa đĩa than ✓.
    4. **Hành vi**: Tự ẩn kiểu giọt nước ✓ · Tự né khi thao tác tab ✓ · Ẩn khi toàn màn hình ✓ · Theo màn hình con trỏ ✓ · Khởi động cùng Windows ✓.
    5. **Khác**: Ngôn ngữ ▸ · Kiểm tra cập nhật · Mở file cài đặt · Giới thiệu / GitHub.
    6. `Thoát Pillfer`.
  - Ẩn mục `Demo:` ở bản phát hành; toàn bộ chữ đi qua i18n (`t("tray.*")`).
- [x] **Giai đoạn 2 — Menu tự vẽ kiểu Liquid Glass đồng bộ với Đảo (`crates/island-platform/src/tray_flyout.rs`, `island-render`)**:
  - Thay menu chuột phải mặc định của Windows bằng **flyout tự vẽ** (cửa sổ popup DirectComposition + D2D, dùng chung shader `liquid_glass.hlsl` / Obsidian theo theme đang chọn), bo góc 14–16 DIP, **không quầng đen bao quanh** đúng như Đảo.
  - Hàng **nút gạt (toggle switch)** bo tròn có animation lò xo thay cho dấu ✓; lựa chọn nhiều trạng thái dùng **segmented control** (ví dụ `[ Viên thuốc | Tai thỏ ]`), có preview nhỏ hình dạng/chất liệu.
  - Hiệu ứng mở: bung từ vị trí icon khay với lò xo nhẹ + fade, hover từng dòng có highlight kính mờ, đóng khi click ra ngoài / `Esc`; hỗ trợ điều hướng bàn phím (↑ ↓ Enter) và Per-Monitor DPI.
  - Tự đặt vị trí đúng góc theo taskbar (dưới/trên/trái/phải) và theme sáng/tối của Windows.
  - Giữ menu native ở Giai đoạn 1 làm **dự phòng** nếu GPU/DirectComposition lỗi.

  - [x] Flyout đã qua bài dựng WARP với nền sáng và tối. Nhấn [Tất cả tùy chọn](assets/checklist/tray-more-dark.png) để mở các nhóm trong giao diện Pillfer. Chỉ dùng menu Windows khi không dựng được giao diện.
  - [ ] Kiểm tra phím mũi tên, Enter, Esc và chuột với thanh tác vụ ở cạnh màn hình, đổi DPI và GPU thật.

#### D. Đa Ngôn Ngữ — Tiếng Việt / English (i18n)
- [x] Dịch thanh tab, Công cụ, Hệ thống, bảng lệnh và menu khay. Test hai bộ key, tham số và độ rộng nhãn điều hướng bằng DirectWrite.
- [ ] Kiểm tra đổi ngôn ngữ trực tiếp qua menu khay và Hệ thống, rà phần Nhạc, Mixer, Agent và thông báo khi đang chạy.
- [ ] **Hệ thống i18n không hardcode (`crates/island-core/src/i18n.rs`, `locales/vi.toml`, `locales/en.toml`)**:
  - **Không viết cứng chuỗi trong code**: Mọi chữ hiển thị (~57 chuỗi trong `ui_pass.rs`, ~23 chuỗi trong `tray.rs`, Toast trong `window.rs`, câu trả lời Palette) đều gọi qua key, ví dụ `t("tab.media")`, `t("system.battery_ac", pct)`; code chỉ biết key, không biết nội dung chữ.
  - [x] **Chuỗi nằm trong file ngôn ngữ riêng**: `locales/vi.toml` và `locales/en.toml` (dạng `key = "chuỗi"`, hỗ trợ tham số `{pct}`, `{name}`), nhúng sẵn vào `.exe` bằng `include_str!`; thêm ngôn ngữ mới chỉ cần thêm 1 file `.toml`, không sửa code.
  - [x] **Cho phép ghi đè / dịch thêm không cần build lại**: Nếu có file trong `%APPDATA%\Pillfer\locales\*.toml` thì ưu tiên dùng (người dùng/cộng đồng tự sửa bản dịch hoặc thêm ngôn ngữ).
  - [x] **Fallback an toàn**: Thiếu key ở ngôn ngữ hiện tại -> lấy bản `en`; thiếu cả 2 -> hiện chính key (dễ phát hiện khi test), không crash.
  - **Hiệu năng**: Nạp bảng chuỗi 1 lần khi khởi động / khi đổi ngôn ngữ vào `HashMap<&str, String>`, không đọc file hay cấp phát lại mỗi frame; khi đổi ngôn ngữ thì xóa cache `IDWriteTextLayout` để vẽ lại chữ mới.
  - [x] **Unit test**: Kiểm tra `vi.toml` và `en.toml` có **đủ cùng một bộ key**, không thừa / thiếu, tham số `{...}` khớp nhau; phát hiện nhãn chữ viết trực tiếp ở đối số thứ hai của `draw_text` và khóa dịch trực tiếp bị thiếu trong các tệp đã kiểm tra.
- [x] **Tự nhận ngôn ngữ hệ thống + tùy chọn đổi tay (`config.rs`, `tray.rs`, tab `System`)**: Thêm `language = "auto" | "vi" | "en"` trong `config.toml`; chế độ `auto` đọc `GetUserDefaultUILanguage()` (máy tiếng Việt -> hiện tiếng Việt); thêm mục **Ngôn ngữ / Language** trong menu khay và nút gạt trong tab `System`, đổi xong áp dụng ngay không cần khởi động lại.
- [ ] **Bản dịch tiếng Việt tự nhiên, gọn vừa viên thuốc**:
  - Tab mặc định gồm `Nhạc · Công cụ · Âm lượng · Hệ thống`; sub-tab `Tools`: `Kệ file · Clipboard · Ghi chú · Tập trung · Quét chữ`. Tìm nhanh bằng Alt + Space.
  - System: `Pin: 100% (Đang sạc)`, `Mic: Tắt · Cam: Tắt`, `Hình dạng: Viên thuốc / Tai thỏ`, `Chất liệu: Kính lỏng / Obsidian`, `Nền: Trực tiếp / Hình nền`, `Đĩa than`, `Tự ẩn`, `Khởi động cùng Windows`.
  - Toast & thông báo: `Đã copy`, `Tập trung xong!`, `Đã chuyển sang Tai nghe`, `Có bản cập nhật mới`...
  - **Menu khay hệ thống (`tray.rs`) — dịch toàn bộ qua key, cập nhật nhãn ngay khi đổi ngôn ngữ (`tray.sync_labels`)**:
    - `Command Palette (Alt+Space)` -> `Bảng lệnh nhanh (Alt+Space)`
    - `Screenshot + OCR (Ctrl+Shift+O)` -> `Chụp màn hình + Nhận dạng chữ (Ctrl+Shift+O)`
    - `Shape: Floating Pill (Switch to Notch)` -> `Hình dạng: Viên thuốc (Chuyển sang Tai thỏ)`
    - `Material: Obsidian Black (Switch to Glass)` -> `Chất liệu: Đen Obsidian (Chuyển sang Kính lỏng)`
    - `Vinyl Record Art: ON` -> `Ảnh bìa đĩa than: Bật`
    - `Live Optical Refraction: OFF (Wallpaper)` -> `Khúc xạ nền trực tiếp: Tắt (Dùng hình nền)`
    - `Auto-Hide Liquid Drop: ON` -> `Tự ẩn kiểu giọt nước: Bật`
    - `Tab Auto-Dodge: ON` -> `Tự né khi thao tác tab: Bật`
    - `Hide in Fullscreen: ON` -> `Ẩn khi toàn màn hình: Bật`
    - `Run at Windows Startup: ON` -> `Khởi động cùng Windows: Bật`
    - `Open config.toml` -> `Mở file cài đặt (config.toml)`; `Quit Pillfer` -> `Thoát Pillfer`
    - Thêm mục mới `Ngôn ngữ / Language ▸ Tự động · Tiếng Việt · English`.
    - Ẩn 2 mục `Demo: Toggle Metaball Split` / `Demo: Trigger AI Agent Permission` khỏi bản phát hành (chỉ hiện khi build debug hoặc bật `dev_mode = true` trong `config.toml`).
  - Kiểm tra độ dài chữ tiếng Việt (thường dài hơn tiếng Anh) để không tràn nút / viên thuốc; dùng font hỗ trợ đầy đủ dấu tiếng Việt (`Segoe UI Variable`) và kiểm tra hiển thị dấu sắc nét trên nền kính.
- [x] **README tiếng Việt**: Thêm `README.vi.md` (hướng dẫn tải, mở lần đầu qua SmartScreen, phím tắt, giải thích các nút trong tab `System`) và link chuyển ngôn ngữ ở đầu `README.md`.

> Đã thử đổi ngôn ngữ, ghi đè từng khóa, tệp TOML lỗi và tiếng Pháp tùy chỉnh trong thư mục tạm. Đã đo nhãn Camera tiếng Việt và Anh bằng DirectWrite. Kiểm thử đối chiếu các khóa gọi trực tiếp trong giao diện, Camera, Palette, menu khay, bảng nổi và cửa sổ với tệp tiếng Anh. Đã so khớp tham số và khóa giữa hai ngôn ngữ. Còn rà chuỗi tạo động và độ dài bản dịch trong phiên sử dụng thật.

### 3.4. Nâng Cấp Thẩm Mỹ & Chuyển Động Tinh Tế (Micro-Motion)
- [x] **Soft Edge Fade Mask cho chữ chạy Compact (`crates/island-render/src/ui_pass.rs`)**:
  - Thay việc cắt cứng (`PushAxisAlignedClip`) ở 2 mép ticker chữ chạy trên Compact bằng `ID2D1Layer` kết hợp `ID2D1LinearGradientBrush` opacity mask (mờ dần tự nhiên ~12–16 DIP ở mép trái & phải như iPhone).
- [x] **Stateful Velocity-Driven Spring `JellySlider` (`crates/island-core/src/spring.rs`, `ui_pass.rs`, `window.rs`)**:
  - Gắn spring có trạng thái (`stretch_spring`, `bulge_spring`) điều khiển theo vận tốc kéo chuột thực tế (`drag_vel_x`): kéo nhanh làm thanh trượt và giọt giá trị nghiêng/giãn dẻo theo chiều kéo, thả tay bật nảy đàn hồi rồi ổn định mượt.
- [x] **`WeightWaveText` Hover Micro-Motion (`crates/island-render/src/ui_pass.rs`)**:
  - Khi rê chuột lên tiêu đề bài hát / tiêu đề thẻ trong Expanded, tạo hiệu ứng lượn nét chữ nhẹ (`DWRITE_FONT_WEIGHT` hoặc độ sáng biến thiên êm theo khoảng cách X tới con trỏ) mà không gây rung giật bố cục.

### 3.5. Kiểm Chứng & Phát Hành `v0.3.0`

> **Bản kiểm thử cục bộ** — `cargo build --release --offline --locked` thành công. EXE có SHA-256 `7b9b7aca92fd02bf871857337195193893fbd516d4ea276e8ec3ed2ff7b28175`. Trong `target/pre-final-0.2.13`, SHA-256 của EXE, ZIP và Setup khớp danh sách. EXE trong ZIP và MSIX khớp từng byte với bản Release. Bộ cài và EXE mang số 0.2.13. Đã đối chiếu 13 ảnh biểu tượng trong EXE với bộ pillfer-island. MSIX chưa ký có quyền webcam và đọc thông báo, không khai báo microphone. Đã sao lưu bản 0.2.12 và cấu hình theo yêu cầu, thay EXE tại chỗ rồi mở lại 0.2.13. Cửa sổ phản hồi và không mở cổng Agent. Chưa tạo tag.
>
> **Lượt kiểm tra tiếp theo** — Bắt đầu từ 3.0 trên máy thử riêng do máy chẩn đoán có lịch sử treo. Theo dõi GPU, độ trễ và bộ nhớ trước khi kiểm tra đăng nhập, màn hình và âm thanh. Máy hiện tại chỉ có một màn hình 1920 × 1080 ở 125% và một đầu ra âm thanh. Sau đó kiểm tra tương tác ở 3.1–3.4, quay lại các cảnh dùng dữ liệu mẫu và kiểm tra lại gói trước khi phát hành.

> Dùng phiên bản dạng số cho các đợt phát hành mới, bắt đầu từ v0.2.9. Dành v0.3.0 cho khi hoàn thành và kiểm chứng toàn bộ checklist.

> Đã đẩy [commit 81ae38b](https://github.com/mm4you/pillfer/commit/81ae38b) trên main và tag v0.2.10 để thử luồng cập nhật từ v0.2.9. Phạm vi đợt này gồm chỉnh Công cụ và Tập trung, dùng logo Pillfer cho banner cập nhật, nén ZIP từ Kệ file và các tối ưu RAM đã kiểm thử.

> **v0.2.9** — Đã phát hành [bản chính](https://github.com/mm4you/pillfer/releases/tag/v0.2.9) từ commit [256b15f](https://github.com/mm4you/pillfer/commit/256b15f) trên main. Các gói tải lại khớp SHA-256. EXE và bộ cài cùng báo Product Version 0.2.9. Đã chạy EXE tải từ GitHub trên máy Windows thật và quan sát chuyển từ Hình nền sang Live. Khoảng 24 giây đo trong lúc tương tác ghi nhận 385 lượt chụp Live, 1.385 lượt trình bày, 141 lượt hoãn do bận, 0 lỗi trình bày, 0 cảnh báo UI treo và 0 báo cáo lỗi Windows liên quan. Đã đóng bản thử, khôi phục cấu hình và giữ tự khởi động tắt. Chưa đo tải khi chạy lâu hoặc với nhiều màn hình khác DPI.

> **Đợt thử nghiệm v0.3.0-alpha.1** — [Commit af28c8f](https://github.com/mm4you/pillfer/commit/af28c8f3e1d14163cc2ce3faa79ba72f4dfeec8a) trên main và [bản nháp GitHub](https://github.com/mm4you/pillfer/releases/tag/untagged-f3251b8557f355974bed) của mm4you. Đã qua 49 test gồm test phần cứng, build release, mở và đóng EXE thành công. Đã xác minh SHA-256 cho EXE, ZIP và SHA256SUMS.txt trên GitHub. Chưa đẩy tag, chưa công bố, chưa ký số. Bản công khai gần nhất vẫn là v0.2.0.

> **Đợt thử nghiệm v0.3.0-alpha.2** — Đã phát hành [bản thử trên GitHub](https://github.com/mm4you/pillfer/releases/tag/v0.3.0-alpha.2) từ commit [2802e62](https://github.com/mm4you/pillfer/commit/2802e62) trên main. [GitHub Actions](https://github.com/mm4you/pillfer/actions/runs/49106937718) đã qua kiểm thử và đóng gói. Tải lại EXE, ZIP và Setup đều khớp SHA-256. Product version trong cả hai EXE là 0.3.0-alpha.2. Còn xác nhận Live trên GPU thật và nâng cấp giữa hai bản đã cài.

- [x] Bổ sung unit test mới cho: Dirty-Frame state machine, `TabGuard` khi đang kéo file (`CF_HDROP`), `SuctionAnimState`, Audio Output Switcher model, Multi-Monitor placement, Theme Presets & semver updater.
- [x] Chạy lại toàn bộ kiểm thử Windows với phiên media có ảnh bìa. Bộ mặc định qua 127/127. [Script Windows](../scripts/test-windows.ps1) chạy đủ 145/145 (1 app, 36 core, 39 platform, 55 providers, 14 render). Chạy trực tiếp với `cargo test --workspace --offline --locked -- --include-ignored --test-threads=1` vì Edge đang phát media. Ảnh bìa PNG 27.378 byte. WARP và DComp mỗi bộ qua 186 khung ở 125%.
- [ ] Kiểm chứng thực tế click-through 1:1, kéo thả file 2 chiều, chuyển loa/tai nghe, đa màn hình và bảng đo hiệu năng CPU/GPU/RAM.
- [x] Đã cập nhật hai README và [GIF demo](assets/pillfer-demo.gif) từ cảnh thả file và ảnh dựng giao diện với dữ liệu mẫu.
- [ ] Chụp bộ ảnh studio thực tế gồm hiệu ứng hút file, đổi loa, thông báo thật và bốn giao diện. Sau khi kiểm chứng toàn bộ, phát hành tag `v0.3.0` lên `https://github.com/mm4you/pillfer`.

### 3.6. Sản Xuất Video Demo Trailer Bằng Remotion (Sau Cùng)

> Nguồn Remotion cục bộ (`video/README.md`) dùng cảnh quay có sẵn và ảnh dựng thử. Đã kiểm tra TypeScript, hai luồng hình H.264 60 fps (1.310 khung), âm thanh AAC, GIF 768 × 432 (79 khung). Đã có cảnh chuyển 3D, phím tắt, nhạc, hiệu ứng âm và logo cuối. Logo thu thành viên thuốc ở mép trên khung hình. Còn thay cảnh mẫu bằng cảnh quay thật.

- [ ] **Trau chuốt hình và nhịp dựng ở cả hai tỉ lệ.** Bản 21,83 giây còn lộ nền hồng, cảnh Tập trung thu quá sớm, bốn giao diện chỉ có khoảng 0,48 giây mỗi kiểu. Giữ kết quả thao tác đủ lâu để đọc, tăng cỡ chữ ở bản dọc, rà nền, con trỏ, khung cắt và đoạn kết. Xem hướng dẫn cục bộ `video/ANTI.md`.
- [ ] **Làm lại phần nhạc và tiếng thao tác.** Thử hai phương án nhạc có nguồn rõ ràng, đặt điểm nhấn theo lúc thả file, đổi loa, chụp ảnh và thu Đảo. Hạ nhạc cục bộ dưới tiếng bấm, nối đoạn kết theo nhịp. Đối chiếu hai bản bằng loa và tai nghe, kiểm tra âm lượng sau mã hóa. Bản hiện tại đo được −10,88 LUFS, −3,14 dBTP, LRA 1,5 LU.
- [ ] **Bổ sung cảnh tính năng còn thiếu.** Quay Đảo rảnh, âm lượng xuất hiện rồi trả lại bài hát, Camera → Chép ảnh và Lưu → Mở ảnh, ZIP/QR và Clipboard. Phân biệt minh họa với thao tác thật. Đối chiếu các mục 3.1–3.4 và ghi danh sách tính năng dành cho video hướng dẫn riêng.
- [ ] **Quay footage thực tế 60fps của Pillfer**: Thu hình sắc nét toàn bộ các cảnh điểm nhấn (giọt nước rơi xuống, Liquid Glass khúc xạ nền thật, **kéo file thả vào Đảo với animation hút vào** & kéo ngược ra, Audio Output Switcher, Live Notifications, Quick Notes & Command Palette, MacBook Notch & 4 Theme Presets).
- [x] **Khởi tạo project Remotion (`video/` — React + TypeScript + `@remotion/cli`)**: Thiết lập composition 60fps hỗ trợ 2 khung hình **16:9 (`1920×1080` / `4K`)** và **9:16 (`1080×1920` cho TikTok/Reels/Shorts)**.
- [x] **Dựng hiệu ứng & chỉnh sửa trailer trong Remotion**:
  - Intro logo phẳng **Pillfer** bung theo vật lý `spring()`, morph mượt thành viên thuốc ở mép trên màn hình.
  - Camera zoom/pan 3D (`perspective` + `rotateX/Y`), spotlight làm dịu nền xung quanh Đảo, motion blur, whip-pan / morph transitions theo từng nhóm tính năng.
  - Kinetic typography kiểu Apple / Linear, gắn callout phím tắt (`Alt+Space`, `Ctrl+Shift+O`, `Ctrl+Shift+M`, `Ctrl+Shift+N`), ghép nhạc nền & UI sound effects (*pop / whoosh / glass tap*).
  - Outro hiển thị logo **Pillfer**, `github.com/mm4you/pillfer`, badge `Native Rust · Windows 10/11 · MIT`.
- [x] **Render & xuất bản phẩm**: Xuất `pillfer-demo-16x9.mp4`, `pillfer-demo-9x16.mp4` và bản cắt gọn `.gif`/`.webp` để gắn lên `README.md` và trang GitHub Release.
