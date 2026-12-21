<p align="center"><img src="docs/assets/pillfer-logo.png" alt="Pillfer" width="420" /></p>

# Pillfer

Tiếng Việt · [English](README.md)

Pillfer là thanh điều khiển nhỏ ở giữa cạnh trên màn hình Windows 10 và 11. Đưa chuột lên giữa mép trên để hiện Đảo, bấm vào Đảo để mở rộng, rồi chọn **Công cụ**. Bấm ra ngoài để thu gọn.

> Hướng dẫn này mô tả bản thử nghiệm v0.3.0-alpha.1. Bản v0.2.0 chưa có chuyển ngôn ngữ, tìm kiếm tiếng Việt và phân trang. Một số phần của bản phát triển vẫn dùng tiếng Anh.

## Video giới thiệu

**Pillfer v0.2.13 · Bản xem trước** &nbsp; · &nbsp; 52 giây · Tiếng Việt · Có nhạc

[![Xem trailer Pillfer](docs/assets/demo-0.2.13/preview.gif)](https://raw.githubusercontent.com/mm4you/pillfer/main/docs/assets/demo-0.2.13/Pillfer-0.2.13-16x9.mp4)

[Xem bản ngang (16∶9)](https://raw.githubusercontent.com/mm4you/pillfer/main/docs/assets/demo-0.2.13/Pillfer-0.2.13-16x9.mp4) · [Xem bản dọc (9∶16)](https://raw.githubusercontent.com/mm4you/pillfer/main/docs/assets/demo-0.2.13/Pillfer-0.2.13-9x16.mp4)

Kéo tệp lên Đảo rồi thả vào thư mục khác, chỉnh âm lượng từng ứng dụng hoặc nhấn **Alt + Space** để tính nhanh. Cảnh Camera dùng ảnh mẫu.

| Âm lượng và độ sáng | Lịch sử sao chép |
| --- | --- |
| ![Mixer](docs/assets/demo-0.2.13/mixer.jpg) | ![Clipboard](docs/assets/demo-0.2.13/clipboard.jpg) |
| **Hẹn giờ tập trung** | **Tùy chỉnh giao diện** |
| ![Timer](docs/assets/demo-0.2.13/timer.jpg) | ![Themes](docs/assets/demo-0.2.13/themes.jpg) |

## Tải và mở lần đầu

1. Vào [trang phát hành Pillfer](https://github.com/mm4you/pillfer/releases), chọn phiên bản và tải `pillfer-win-x64.exe`. Nếu chọn gói ZIP, giải nén trước khi mở.
2. Nếu Windows SmartScreen hiện cảnh báo, kiểm tra lại nguồn tải và đối chiếu mã SHA-256 với bản phát hành. Nếu chưa xác minh được tệp, chọn **Không chạy**.
3. Mở Pillfer. Bấm chuột phải vào biểu tượng Pillfer ở khay hệ thống để đổi cài đặt hoặc thoát.
4. Trên bản phát triển, chọn **Language → Tiếng Việt**. Chế độ **Tự động** theo ngôn ngữ giao diện Windows. Bạn cũng có thể bấm nút ngôn ngữ ở góc phải tab **Hệ thống** để chuyển lần lượt giữa Tự động, Tiếng Việt và English.

## Dùng nhanh

| Bạn muốn | Cách làm |
|---|---|
| Tìm công cụ hoặc ứng dụng | Nhấn **Alt + Space**, gõ `ke file`, `tập trung` hoặc tên ứng dụng. Dùng ↑ ↓ để chọn, Enter để chạy, Esc để đóng. |
| Tính nhanh | Nhập `(12+8)*3` trong bảng lệnh và nhấn Enter để chép kết quả. |
| Lấy chữ từ màn hình | Nhấn **Ctrl + Shift + O** hoặc chọn **Quét chữ**. Kéo chọn vùng chứa chữ rồi nhấn Ctrl + V ở nơi cần dán. |
| Giữ file để dùng sau | Vào **Công cụ → Kệ file → Thêm file**. Chọn **Chép** rồi dán vào ứng dụng đích. Dọn kệ chỉ bỏ mục khỏi danh sách, file gốc vẫn còn. |
| Dùng lại ảnh hoặc văn bản vừa sao chép | Mở **Công cụ → Clipboard**, chọn dòng cần chép, sau đó dán bằng Ctrl + V. |
| Phần cứng | Trong **Hệ thống**, xem CPU, GPU, RAM, mạng và dung lượng từng ổ. Dấu — xuất hiện khi chưa có số đo. Đóng bảng để dừng lấy mẫu. |
| Photo Booth | Mở **Công cụ**, chọn biểu tượng máy ảnh bên cạnh **Tập trung**, chọn màu rồi bấm **Chụp ảnh**. Chọn **Chụp lại** hoặc **Lưu ảnh** để ghi PNG vào thư mục **Ảnh → Pillfer**. |
| Tập trung | Mở **Công cụ → Tập trung**, chọn 15, 25 hoặc 45 phút rồi bấm **Bắt đầu**. |

Khi mở Camera, Windows có thể hỏi quyền dùng webcam. Photo Booth chỉ yêu cầu hình ảnh. Khung xem trước được lật ngang như gương và ảnh lưu giữ đúng chiều cùng màu đã chọn. Chụp ảnh, rời Camera hoặc thu Đảo sẽ dừng phiên camera. Hãy lưu ảnh trước khi rời khung xem lại.

Kệ file giữ tối đa 12 mục và Clipboard giữ tối đa 18 mục trong RAM, gồm tối đa 6 ảnh với tổng dữ liệu ảnh gốc tối đa 64 MiB. Ảnh có hình xem trước và kích thước để dễ chọn. Dùng con lăn hoặc hai mũi tên ở cuối danh sách để lật trang. Cuộn trong **Công cụ** không đổi âm lượng. Nếu phím tắt đã được ứng dụng khác sử dụng, mở bảng lệnh hoặc quét chữ từ menu khay.

## Ghi chú và việc cần làm

Mở **Công cụ → Ghi chú**, hoặc tìm `ghi chu` trong **Alt + Space**. Nếu muốn dùng **Ctrl + Shift + N**, bật **Phím tắt → Ghi chú** trong menu khay. Phím mặc định tắt để không chiếm phím mở cửa sổ riêng tư của trình duyệt.

- Nhập tối đa 240 ký tự rồi nhấn **Enter**. Bấm nút **Ghi chú** cạnh ô nhập để chuyển sang **Việc làm** và tạo ô đánh dấu.
- Bấm vào một dòng để sửa. Dùng **←**, **→**, **Backspace**, **Delete** hoặc **Ctrl + V**. Nhấn **Esc** để hủy sửa. Rời bảng ghi chú sẽ tự lưu dòng đang nhập nếu có nội dung.
- Chọn **Ghim** để hiện một dòng trên Đảo thu gọn. Bấm dòng đã ghim để mở lại bảng. Chọn **Chép** để sao chép hoặc **×** để xóa. **Hoàn tác** khôi phục lần xóa gần nhất trong phiên.
- Pillfer lưu văn bản thuần tại `%APPDATA%\Pillfer\notes.md`. Không ghi thông tin nhạy cảm. Nếu tệp đã bị sửa bên ngoài, hãy sao chép nội dung chưa lưu trước khi thoát để tránh mất thay đổi.

## Chọn màn hình và ghim cửa sổ

- Bấm chuột phải biểu tượng Pillfer ở khay, mở **Màn hình** rồi chọn theo số và độ phân giải. Nếu màn hình đã chọn bị ngắt kết nối, Đảo tạm về màn hình chính.
- Chọn **Theo con trỏ chuột** để Đảo đi theo sau khi con trỏ ở màn hình mới khoảng 0,2 giây. Chọn một màn hình cụ thể để dừng theo chuột.
- Trong menu khay, mở **Phím tắt** rồi bật **Phím ghim cửa sổ (Ctrl+Shift+T)**. Chuyển sang cửa sổ muốn giữ trên cùng và nhấn **Ctrl + Shift + T**. Nhấn lại để bỏ ghim. Tùy chọn này mặc định tắt để bạn vẫn mở lại tab đã đóng trong trình duyệt.

## Micro và chống ngủ

Mở **Hệ thống** hoặc nhấn **Alt + Space**, tìm `tat mic`, `chống ngủ` hay `caffeine` rồi nhấn Enter.

- **Micro** — Bấm nút micro để bật hoặc tắt tiếng thiết bị đầu vào mặc định của Windows. Khi Windows báo có ứng dụng dùng micro, Đảo hiện **MIC** màu xanh nếu đang mở tiếng, **OFF** màu đỏ nếu tắt tiếng hoặc **?** khi chưa đọc được trạng thái. Bấm vào chỉ báo để chuyển trạng thái. Ứng dụng họp có thể dùng thiết bị khác hoặc có nút tắt tiếng riêng.
- **Phím tắt** — Trong menu khay, mở **Phím tắt** rồi bật **Phím micro (Ctrl+Shift+M)**. Phím mặc định tắt để tránh trùng với ứng dụng họp.
- **Chống ngủ** — Bấm **Chống ngủ** để giữ máy và màn hình hoạt động đến khi tắt hoặc thoát Pillfer. Bấm **30m**, **1h** hoặc **2h** để bắt đầu một khoảng mới. Bấm tách cà phê trên Đảo thu gọn để dừng sớm. Các lựa chọn này cũng có trong menu khay **Chống ngủ**.

## Âm thanh và thông báo

Trong **Âm lượng**, chọn tên loa hoặc tai nghe ở đầu bảng để đổi đầu ra mặc định của Windows. Nếu có nhiều thiết bị, dùng nút chuyển trang. Pin tai nghe chỉ hiện khi Pillfer xác định được thiết bị tương ứng.

Gói EXE và ZIP của bản alpha chưa hỗ trợ đọc thông báo Windows. Tính năng này mặc định tắt. Trên bản MSIX đã cài đặt, bấm chuột phải biểu tượng khay, chọn **Hiện thông báo Windows** và cho phép truy cập nếu muốn. Rê chuột lên thông báo để đọc lâu hơn. Bấm nội dung để mở ứng dụng gửi hoặc bấm dấu × để bỏ qua.

Có thể lọc theo tên ứng dụng trong `config.toml` rồi mở lại Pillfer. Đặt `notification_allow = ["Slack", "Outlook"]` để chỉ nhận từ hai ứng dụng này. Danh sách trống cho phép tất cả. Đặt `notification_mute = ["Slack"]` để ẩn Slack kể cả khi ứng dụng này nằm trong danh sách cho phép.

## Giữ và gửi nhiều file

1. Kéo file lên giữa mép trên màn hình. Khi thấy **Thả để giữ**, thả chuột để thêm vào kệ. Bạn cũng có thể dùng **Thêm file**.
2. Bấm tên từng file để chọn nhiều mục. Bấm lại để bỏ chọn. Kéo một tên đang được chọn ra ngoài để chép cả nhóm, hoặc bấm **Chép** trên dòng đó rồi dán vào ứng dụng đích.
3. Bấm huy hiệu số lượng trên Đảo thu gọn để mở lại Kệ file.

Mặc định, danh sách chỉ tồn tại trong phiên hiện tại. Bật **Ghi nhớ** ở cuối kệ để lưu đường dẫn vào `%APPDATA%\Pillfer\shelf.json`. Khi mở lại, Pillfer bỏ qua file không còn ở vị trí cũ. Tắt **Ghi nhớ** để xóa danh sách đã lưu. Thao tác này không xóa file gốc.

Chọn các tệp cần dùng rồi bấm **Chép đường dẫn** để sao chép mỗi đường dẫn trên một dòng. Khi chọn một tệp, **Mở thư mục** mở thư mục chứa tệp trong Explorer. **Nén ZIP** xử lý các tệp đã chọn ở chế độ nền, lưu ZIP cạnh tệp đứng đầu trong nhóm chọn và giữ nguyên các tệp gốc.

## Tab Hệ thống

- **Viên thuốc / Tai thỏ** chuyển giữa thanh nổi và thanh sát cạnh trên.
- **Kính lỏng / Obsidian** đổi giữa hiệu ứng kính và nền tối.
- **Trực tiếp / Hình nền** chọn nguồn nền cho kính. Khi không lấy được nền trực tiếp, Pillfer dùng nền dự phòng.
- **Đĩa than** bật hoặc tắt ảnh bìa xoay khi phát nhạc.
- **Tự ẩn** thu Đảo lên mép màn hình khi không có hoạt động.
- **Khởi động** cho phép Pillfer mở cùng Windows.

Cài đặt nằm trong `%APPDATA%\Pillfer\config.toml`. Để chỉnh bản dịch, đặt tệp `vi.toml` hoặc `en.toml` trong `%APPDATA%\Pillfer\locales`. Tham khảo [các chuỗi tiếng Việt](https://github.com/mm4you/pillfer/blob/main/locales/vi.toml) và giữ nguyên các tham số trong ngoặc nhọn. Chuyển ngôn ngữ rồi chuyển lại để nạp thay đổi.

## Cập nhật Pillfer

Mở **Hệ thống** hoặc menu khay để kiểm tra bản mới. Theo mặc định, bạn chọn **Cập nhật và khởi động lại** để áp dụng bản đã xác minh.

Nếu muốn tải sẵn và tự áp dụng ở lần mở tiếp theo, đóng Pillfer rồi đặt `download_updates_in_background = true` trong `%APPDATA%\Pillfer\config.toml`.

## Chạy bản phát triển từ mã nguồn

Sau khi cài Rust và công cụ biên dịch C++ cho Windows, chạy trong thư mục dự án bằng PowerShell.

```powershell
cargo build --release
.\target\release\pillfer.exe
```
