# Pillfer v0.2.9

Bản phát hành dành cho Windows 10/11 x64. Nếu đang dùng v0.2.0, thoát Pillfer từ khay hệ thống và sao lưu thư mục `%APPDATA%\Pillfer` trước khi thử.

## Điểm mới

- Đảo giảm tải khi đứng yên và thử phục hồi khi vùng vẽ hoặc thiết bị đồ họa gặp lỗi.
- Chuyển giữa nền Trực tiếp và Hình nền trong **Hệ thống**. Nếu Live đang dùng nền dự phòng sau lần tắt máy bất thường, chuyển sang Hình nền rồi bật lại Trực tiếp để thử lại.
- Gõ trực tiếp trong Ghi chú, thêm đồng hồ thế giới, bộ hẹn giờ và chuyển đổi đơn vị.
- Kiểm tra bản mới từ **Hệ thống** hoặc menu khay. Khi có bản mới, Pillfer có thể tải, kiểm tra SHA-256 và khởi động lại. Nếu tiến trình mới thoát trước khung hình đầu tiên, trình cập nhật sẽ thử khôi phục EXE cũ.

- Chuyển giao diện giữa tiếng Việt và tiếng Anh. Nhấn **Alt + Space** và tìm `ghi chu`, `ke file` hoặc `chong ngu`.
- Ghi chú, việc cần làm và một dòng nhắc ghim lên Đảo. Lịch sử Clipboard hỗ trợ ảnh thu nhỏ.
- Kệ file hỗ trợ kéo thả nhiều file, phân trang và tùy chọn giữ danh sách sau khi mở lại.
- Chọn màn hình cố định hoặc để Đảo đi theo chuột. Mở **Hệ thống** để điều khiển micro và chống ngủ. Mở **Âm lượng** để chọn đầu ra.
- Giảm số lần vẽ và chụp nền khi Đảo đứng yên.

## Tải và kiểm tra

Nếu dùng v0.3.0-alpha.2 và muốn chuyển sang kênh chính, hãy thoát Pillfer rồi cài v0.2.9 thủ công. Bộ cập nhật trong alpha.2 xem v0.2.9 là phiên bản thấp hơn.

Chọn `pillfer-setup-x64.exe` để cài, `pillfer-win-x64.exe` để chạy trực tiếp hoặc `pillfer-win-x64.zip` để tải kèm hướng dẫn. Các gói chưa ký số. Dùng `Get-FileHash .\pillfer-win-x64.exe -Algorithm SHA256` trong PowerShell và đối chiếu với `SHA256SUMS.txt` trước khi chạy.

## Giới hạn đã biết

- Giảm nguy cơ treo đồ họa đã được thử ngoài màn hình. Cần xác minh thêm Live trên GPU vật lý và thử cập nhật từ một bản Pillfer đã cài.

- Chưa có gói MSIX đã ký để đọc thông báo Windows. Tính năng này tắt mặc định.
- Cần thử thêm chuyển đầu ra âm thanh, thiết bị Bluetooth, nhiều màn hình khác DPI, micro trong cuộc gọi và kéo thả giữa ứng dụng.
- Phím tắt mới phải bật ở menu khay **Phím tắt**. Ghi chú lưu dạng văn bản thuần trên máy. Lịch sử Clipboard nằm trong RAM.

---

## English

Windows 10/11 x64 release. Exit the previous version and back up `%APPDATA%\Pillfer` before testing. Choose the installer, standalone EXE, or ZIP with documentation. These packages are unsigned. Compare the download against `SHA256SUMS.txt` before running.

The System tab can switch between live and wallpaper backdrops, with a manual retry after fallback. The System tab and tray can check for updates, verify the download and restart into the new build. Rendering recovery has been tested offscreen. Live capture on physical GPUs and an upgrade between installed builds need further testing.

To switch from v0.3.0-alpha.2 to v0.2.9, exit Pillfer and install v0.2.9 manually. The updater in alpha.2 treats v0.2.9 as a downgrade.

Try Vietnamese and English search, pinned notes and tasks, clipboard thumbnails, multi-file drag and drop, monitor selection, the output picker, microphone and keep-awake controls. New global shortcuts are opt-in under **Shortcuts**. Notes are plain text. Clipboard history stays in memory.

The portable build lacks a signed Windows notification package. Mixed-DPI displays, Bluetooth, switching audio devices, live meeting controls and cross-app drag and drop need further testing.
