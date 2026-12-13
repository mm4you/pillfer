# Pillfer v0.3.0-alpha.1

Bản thử nghiệm dành cho Windows 10/11 x64. Nếu đang dùng v0.2.0, thoát Pillfer từ khay hệ thống và sao lưu thư mục `%APPDATA%\Pillfer` trước khi thử.

## Điểm mới

- Chuyển giao diện giữa tiếng Việt và tiếng Anh. Nhấn **Alt + Space** và tìm `ghi chu`, `ke file` hoặc `chong ngu`.
- Ghi chú, việc cần làm và một dòng nhắc ghim lên Đảo. Lịch sử Clipboard hỗ trợ ảnh thu nhỏ.
- Kệ file hỗ trợ kéo thả nhiều file, phân trang và tùy chọn giữ danh sách sau khi mở lại.
- Chọn màn hình cố định hoặc để Đảo đi theo chuột. Mở **Hệ thống** để điều khiển micro và chống ngủ. Mở **Âm lượng** để chọn đầu ra.
- Giảm số lần vẽ và chụp nền khi Đảo đứng yên.

## Tải và kiểm tra

Chọn `pillfer-win-x64.exe` để chạy trực tiếp hoặc giải nén `pillfer-win-x64.zip` để có thêm hướng dẫn. Hai gói chưa ký số. Dùng `Get-FileHash .\pillfer-win-x64.exe -Algorithm SHA256` trong PowerShell và đối chiếu với `SHA256SUMS.txt` trước khi chạy.

## Giới hạn của bản thử nghiệm

- Chưa có gói MSIX đã ký để đọc thông báo Windows. Tính năng này tắt mặc định.
- Cần thử thêm chuyển đầu ra âm thanh, thiết bị Bluetooth, nhiều màn hình khác DPI, micro trong cuộc gọi và kéo thả giữa ứng dụng.
- Phím tắt mới phải bật ở menu khay **Phím tắt**. Ghi chú lưu dạng văn bản thuần trên máy. Lịch sử Clipboard nằm trong RAM.

---

## English

Windows 10/11 x64 preview. Exit the previous version and back up `%APPDATA%\Pillfer` before testing. Choose the standalone EXE or the ZIP with documentation. Both are unsigned. Compare the download against `SHA256SUMS.txt` before running.

Try Vietnamese and English search, pinned notes and tasks, clipboard thumbnails, multi-file drag and drop, monitor selection, the output picker, microphone and keep-awake controls. New global shortcuts are opt-in under **Shortcuts**. Notes are plain text. Clipboard history stays in memory.

The portable preview lacks a signed Windows notification package. Mixed-DPI displays, Bluetooth, switching audio devices, live meeting controls and cross-app drag and drop need further testing.
