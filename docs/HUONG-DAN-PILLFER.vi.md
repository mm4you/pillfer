# Hướng dẫn sử dụng Pillfer v0.2.15

Pillfer là Đảo tiện ích trên mép màn hình Windows 10/11 x64, giúp bạn điều khiển nhạc, âm thanh, độ sáng, quản lý tệp, ghi chú và dùng các công cụ nhanh.

## 1. Bắt đầu

- Tải bản cài hoặc bản chạy trực tiếp từ [GitHub Releases](https://github.com/mm4you/pillfer/releases).
- Mở Pillfer. Đảo xuất hiện ở giữa mép trên màn hình. Khi rảnh, Đảo hiển thị giờ và ngày/tháng. Khi phát nhạc, Đảo hiển thị thông tin bài đang phát.
- Bấm vào Đảo để mở bảng đầy đủ. Bấm ra ngoài hoặc nhấn Esc khi đang thao tác trên bảng để thu gọn.
- Bấm chuột trái hoặc chuột phải vào biểu tượng Pillfer trong khay hệ thống để mở menu nhanh. Chọn Tiếng Việt ở nhóm Ngôn ngữ.

## 2. Thao tác ở ba mép Đảo

Dừng chuột khoảng 0,2 giây tại mép cần dùng khi Đảo đang thu gọn. Một giọt nhỏ tách ra từ mép và hòa trở lại khi bạn rời chuột. Nội dung chính như giờ hoặc bài hát vẫn hiện trên Đảo.

| Vị trí | Chức năng | Cách thao tác |
| --- | --- | --- |
| Mép trái | Độ sáng | Lăn chuột lên hoặc xuống để chỉnh mỗi nấc 5 điểm phần trăm. |
| Mép phải | Âm lượng tổng | Lăn chuột lên hoặc xuống để chỉnh mỗi nấc 5 điểm phần trăm. |
| Giữa mép dưới | CPU, GPU, RAM | Xem mức sử dụng phần cứng theo phần trăm. |
| Giữa Đảo | Thanh tiện ích | Dừng chuột khoảng 0,28 giây để mở các công cụ đã ghim. |

<table>
<tr><td><img src="assets/checklist/edge-brightness.png" alt="Giọt độ sáng ở bên trái"></td><td><img src="assets/checklist/edge-volume.png" alt="Giọt âm lượng ở bên phải"></td></tr>
<tr><td colspan="2"><img src="assets/checklist/edge-hardware.png" alt="Giọt hiển thị CPU, GPU và RAM phía dưới"></td></tr>
</table>

Hai góc dưới ưu tiên mép bên. Phần giọt dùng làm thông tin xem nhanh nên hãy giữ chuột ở mép gốc để điều chỉnh. Độ sáng cần màn hình hỗ trợ DDC/CI hoặc WMI. Dấu … thể hiện đang đọc, dấu — thể hiện chưa có dữ liệu.

## 3. Thanh tiện ích và bảng lệnh nhanh

- Rê giữa Đảo để xem pin, phần cứng và các lối tắt. Bấm biểu tượng để đi thẳng đến Âm lượng, Camera, Clipboard, Cài đặt hoặc công cụ đã ghim.
- Vào **Cài đặt → Thanh tiện ích** để kéo đổi thứ tự, ghim hoặc bỏ ghim từng mục. Bỏ ghim tất cả để ẩn thanh.
- Nhấn **Alt + Space** để tìm công cụ, chương trình hoặc thực hiện phép tính. Gõ `CPU`, `độ sáng`, `ghi chú`, `chụp ảnh` hoặc `tập trung`. Chọn kết quả bằng chuột hoặc ↑ ↓ rồi nhấn Enter.
- Nhập `(12+8)*3` rồi Enter để chép kết quả 60. Dán kết quả bằng Ctrl + V.

![Thanh tiện ích](assets/checklist/quick-bar.png)

## 4. Nhạc và âm lượng

- Trong tab **Nhạc**, phát/tạm dừng, chuyển bài trước/sau và kéo thanh tiến độ nếu ứng dụng phát hỗ trợ điều khiển của Windows.
- Trong **Âm lượng**, bấm đầu ra đang dùng để chọn loa, tai nghe, Bluetooth hay thiết bị HDMI. Dùng mũi tên chuyển trang nếu có nhiều thiết bị. Pin Bluetooth hiện khi Windows cung cấp dữ liệu phù hợp.
- Kéo hoặc cuộn trên thanh **Tổng**, **Độ sáng** hoặc thanh âm lượng riêng của một ứng dụng. Bấm tên hoặc biểu tượng loa để tắt/bật tiếng riêng.
- Nhấn phím media hoặc phím âm lượng của máy để điều khiển. Đảo hiện mức âm lượng trong thời gian ngắn rồi trở về bài đang phát.

## 5. Camera (Photo Booth)

1. Mở **Công cụ → Camera** hoặc chọn Camera trên thanh tiện ích.
2. Bấm **Mở camera**. Cấp quyền camera cho ứng dụng máy tính trong Windows nếu được yêu cầu.
3. Chọn bộ lọc màu, rồi bấm nút chụp tròn.
4. Chọn **Chép ảnh** để dán vào ứng dụng chat hoặc **Lưu ảnh** để lưu PNG vào thư mục **Ảnh → Pillfer**.
5. Sau khi lưu, bấm **Mở ảnh** để mở ngay hoặc **Chép file** rồi Ctrl + V để gửi. Nếu đã thu Đảo trong lúc lưu, bấm thông báo **Mở ảnh**.
6. Chọn **Chụp lại** để bật lại webcam. Nếu lưu lỗi, có thể mở lại Camera để thử lưu trong thời gian phục hồi tối đa hai phút.

Camera dừng khi chụp hoặc rời bảng. Khung xem trực tiếp lật ngang như gương. Pillfer chỉ giữ đường dẫn ảnh đã lưu trong phiên, ngoại trừ khung phục hồi khi đang lưu hoặc lưu lỗi.

![Màn hình xem ảnh đã lưu](assets/checklist/camera-Saved.png)

## 6. Kệ file và Clipboard

### Kệ file

- Kéo một hoặc nhiều tệp từ Explorer vào Đảo, đợi hiện **Thả để giữ** rồi thả chuột. Có thể dùng **Công cụ → Kệ file → Thêm file**.
- Chọn các tệp bằng cách bấm tên, kéo ra ứng dụng đích hoặc chọn **Chép** rồi dán. Bấm huy hiệu số lượng trên Đảo để mở kệ.
- **Chép đường dẫn** chép danh sách đường dẫn. **Mở thư mục** mở nơi chứa tệp. **Nén ZIP** tạo tệp ZIP cạnh tệp đầu tiên đã chọn rồi đưa vào kệ.
- Với một ảnh PNG, JPG hoặc WebP, chọn định dạng xuất hoặc **Thu 50%** để tạo bản giảm một nửa chiều dài và chiều rộng.
- Chọn tệp rồi bấm **QR** để gửi qua mạng LAN. Điện thoại và PC cần cùng mạng đáng tin cậy. Liên kết truyền qua HTTP, hết hạn tối đa 5 phút, khi rời bảng hoặc đổi mạng.
- Bật **Ghi nhớ** để lưu đường dẫn kệ qua các lần mở Pillfer. Dọn kệ chỉ bỏ mục khỏi danh sách, file gốc vẫn còn. Kệ tối đa 12 mục.

### Clipboard

- Mở **Công cụ → Clipboard** để xem văn bản và ảnh đã sao chép. Chọn mục cần dùng, rồi Ctrl + V vào nơi muốn dán.
- Cuộn trong danh sách hoặc bấm mũi tên để chuyển trang. Có tối đa 18 mục trong RAM gồm tối đa 6 ảnh, tổng vùng đệm ảnh và thumbnail tối đa 64 MiB.
- Nút QR cạnh văn bản hoặc URL tạo mã để quét trực tiếp với nội dung tối đa 512 byte. Lịch sử Clipboard tồn tại trong phiên.

## 7. Ghi chú, việc làm và quản lý thời gian

- **Công cụ → Ghi chú** nhập một dòng tối đa 240 ký tự, Enter để thêm. Chuyển sang **Việc làm** để tạo mục cần hoàn thành rồi bấm ô kiểm khi xong.
- Chọn **Ghim** trên ghi chú muốn hiện trong Đảo thu gọn. Bấm dòng đã ghim để mở lại. Có thể chép, sửa, xóa và hoàn tác lần xóa gần nhất trong phiên. Ghi chú tự lưu trong `%APPDATA%\Pillfer\notes.md`.
- **Công cụ → Tập trung** chọn 15, 25, 45 hoặc 60 phút, có thể tăng/giảm rồi bấm Bắt đầu. Tạm dừng, tiếp tục hoặc đặt lại tùy nhu cầu. Đảo báo khi hết giờ.
- Trong Tập trung, dùng **Bấm giờ** để đếm thời gian đã trôi qua.
- Trong **Cài đặt**, chọn **Chống ngủ** để giữ màn hình và máy hoạt động. Chọn 30 phút, 1 giờ hoặc 2 giờ nếu muốn tự kết thúc. Bấm biểu tượng tách cà phê trên Đảo để dừng sớm.

## 8. Phần cứng, micro và thông báo

- Mở **Cài đặt → Phần cứng** để xem CPU, GPU, RAM, mạng, dung lượng ổ và nhiệt độ khi có dữ liệu. Giọt mép dưới dành cho xem CPU/GPU/RAM nhanh. Đóng bảng để dừng lấy mẫu chi tiết.
- Bấm Micro trong Cài đặt để bật/tắt tiếng thiết bị đầu vào mặc định Windows. Khi ứng dụng đang dùng micro, Đảo có chỉ báo trạng thái, bấm chỉ báo để đổi trạng thái. Ứng dụng gọi họp có thể có nút micro riêng.
- Thông báo Pillfer hiện phản hồi lưu ảnh, hết hẹn giờ, đổi âm lượng và các thao tác liên quan. Bấm nội dung khi có hành động mở kèm hoặc bấm × để đóng.
- Đọc thông báo Windows cần gói MSIX và quyền thông báo. Mặc định tắt. Bật từ menu khay nếu dùng MSIX, rồi cấp quyền Windows. Bản EXE/ZIP hiện chưa hỗ trợ nguồn thông báo Windows.

## 9. Quét chữ và phím tắt

Bấm **Ctrl + Shift + O** hoặc chọn Quét chữ trong Công cụ/menu khay. Kéo chọn vùng văn bản cần nhận dạng rồi Ctrl + V để dán. Có thể đổi sang Ctrl + Alt + O trong Cài đặt chung.

| Phím | Tác dụng |
| --- | --- |
| Alt + Space | Bảng lệnh nhanh. Có thể đổi sang Ctrl + Alt + Space. |
| Ctrl + Shift + O | Quét chữ màn hình. |
| Ctrl + Shift + N | Mở ghi chú, cần bật trong Phím tắt. |
| Ctrl + Shift + M | Tắt/bật micro, cần bật trong Phím tắt. |
| Ctrl + Shift + T | Ghim/bỏ ghim cửa sổ đang dùng trên cùng, cần bật trong Phím tắt. |
| Tab / Shift + Tab | Chuyển vùng chọn khi Pillfer nhận bàn phím. |
| Enter / Space | Kích hoạt nút đang chọn. |
| Mũi tên | Chọn kết quả hoặc chỉnh thanh đang chọn trong Âm lượng. |
| Esc | Đóng bảng hoặc hủy lượt sửa. |

## 10. Cài đặt

Bấm bánh răng ở Đảo hoặc chọn Cài đặt trên thanh tiện ích để mở tổng quan.

- **Giao diện** chọn Viên thuốc hoặc Tai thỏ, Kính lỏng hoặc Obsidian, nền Trực tiếp hoặc Hình nền. Có bốn chủ đề Pha lê, Đêm, Sương và Hổ phách, cùng thanh Khúc xạ và Độ rộng. Bật Đĩa than để ảnh bìa xoay khi phát nhạc.
- **Cài đặt chung** chọn Tiếng Việt, English hoặc Tự động, phím tắt, khởi động cùng Windows, tự ẩn, tự né thao tác tab và ẩn khi toàn màn hình.
- **Thanh tiện ích** chọn công cụ ghim và sắp thứ tự.
- Trong menu khay **Màn hình**, chọn màn hình cố định hoặc **Theo con trỏ chuột** để Đảo chuyển theo vị trí chuột.
- Bấm một lần chuột trái hoặc phải ở biểu tượng khay để mở cùng bảng, chọn **Tất cả tùy chọn** cho các nhóm cấu hình khác hoặc **Thoát Pillfer**.

![Trang tổng quan Cài đặt](assets/checklist/settings-home.png)

## 11. Tính năng nâng cao

Thoát Pillfer trước khi sửa `%APPDATA%\Pillfer\config.toml` và mở lại để áp dụng.

- **Agent** theo dõi Claude Code, Codex và Antigravity, hiển thị trạng thái hoặc yêu cầu duyệt quyền khi đã cấu hình tích hợp. Mặc định tắt cả giao diện lẫn tác vụ nền. Muốn sử dụng, đặt `agent_enabled = true`.
- **Thời tiết** đặt `weather_coordinates = [10.78, 106.70]` (vĩ độ, kinh độ) để nhận thông tin Open-Meteo mỗi 30 phút.
- **Lịch họp** đặt `calendar_file = 'C:\Calendar\work.ics'` để đọc lịch cục bộ và mở liên kết HTTPS trong thông báo trước cuộc họp.
- **Ngôn ngữ tùy chỉnh** đặt `vi.toml` hoặc `en.toml` trong `%APPDATA%\Pillfer\locales`. Có thể tham khảo chuỗi gốc trong thư mục `locales` của dự án.
- **Cập nhật** chọn Kiểm tra cập nhật rồi Cập nhật và khởi động lại từ Cài đặt hoặc menu khay. Tùy chọn `download_updates_in_background = true` cho phép tải sẵn và áp dụng lần mở tiếp theo.

## 12. Khi thao tác gặp vấn đề

| Hiện tượng | Cách xử lý |
| --- | --- |
| Không hiện giọt | Kiểm tra Đảo đang thu gọn, giữ chuột ở đúng mép và đợi khoảng 0,2 giây. |
| Độ sáng hiện — | Kiểm tra màn hình hỗ trợ DDC/CI hoặc WMI. Có thể chỉnh trực tiếp bằng Windows nếu Pillfer chưa đọc được. |
| Không hiện CPU/GPU | Chờ bộ lấy mẫu thêm một lúc. Một số phần cứng không cung cấp bộ đếm. |
| Camera không mở | Bật quyền camera cho ứng dụng máy tính trong Windows, kiểm tra ứng dụng khác đang dùng camera. |
| Phím tắt trùng | Đổi tổ hợp trong Cài đặt chung hoặc dùng lệnh tương ứng ở menu khay. |
| Nhạc không điều khiển được | Kiểm tra ứng dụng phát có hỗ trợ điều khiển media hệ thống Windows. |
| Không tìm thấy ảnh đã lưu | Mở thư mục Ảnh/Pillfer hoặc vào lại Camera và chọn Mở ảnh nếu đường dẫn còn tồn tại. |

Hướng dẫn này dành cho v0.2.15. Chuyển động giọt, các vùng thao tác và đường đọc độ sáng đã được kiểm tra tự động hoặc bằng mô phỏng. Trải nghiệm trực tiếp với webcam, ghi độ sáng vật lý và các tình huống nhiều màn hình vẫn cần kiểm chứng thêm.
