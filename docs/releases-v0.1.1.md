# Skillhub v0.1.1

Bản DMG Universal cho macOS 11 trở lên, hỗ trợ Intel và Apple Silicon.

## Thay đổi

- Kèm cấu hình Google OAuth Desktop chính thức; người dùng không cần nhập Client ID hoặc thiết lập biến môi trường.
- Bổ sung cấu hình cần thiết cho bước đổi mã đăng nhập và làm mới phiên Google.
- Giữ nguyên cách lưu token trong macOS Keychain và cơ chế đồng bộ thư viện hiện có. Không đổi schema hoặc di chuyển dữ liệu người dùng.

OAuth dùng project Skillhub ở chế độ Production, chỉ xin quyền hồ sơ cơ bản và dữ liệu riêng của ứng dụng trên Drive. Project không liên kết billing; website dùng Firebase Hosting Spark. Không bật dịch vụ trả phí.

## Cài đặt

1. Mở `Skillhub_0.1.1_universal.dmg`.
2. Kéo **Skill Manager** vào **Applications**, thay bản cũ nếu macOS hỏi. Đóng ứng dụng trước khi thay.
3. Mở ứng dụng, chọn chức năng đăng nhập Google và cấp quyền nếu muốn dùng đồng bộ. Chỉ chọn phương án tải lên/tải xuống/thay thế thư viện sau khi đọc mô tả trong ứng dụng.

Bản cài ký ad-hoc, chưa được Apple notarize. Nếu macOS chặn mở, vào **Cài đặt hệ thống → Quyền riêng tư & Bảo mật → Vẫn mở** sau khi đã thử mở ứng dụng; xem [hướng dẫn Apple](https://support.apple.com/102445). Không cần tắt Gatekeeper.

Đối chiếu SHA256SUMS đi kèm để kiểm tra tệp tải về.

## Phạm vi kiểm chứng

Đã kiểm tra hồi quy 100 bài Rust (1 bài bỏ qua từ trước), 38 bài giao diện và typecheck. Kiểm tra Google token endpoint bằng token giả phát hiện yêu cầu Desktop client secret; khi có secret, endpoint chuyển sang lỗi `invalid_grant` đúng với token giả. Kiểm tra này không phải đăng nhập hoặc đồng bộ thật. Không chạy lại luồng QA đồng bộ và không thay đổi thư viện người dùng.

Trạng thái Production khác với xác minh thương hiệu Google. Tại thời điểm đóng gói, Google chưa duyệt Branding vì chưa xác nhận quyền sở hữu trang chủ; phần Data Access xác nhận không cần xác minh quyền nhạy cảm/hạn chế. Còn cần xác minh URL trong Search Console và chờ 24 giờ theo thông báo Google trước khi gửi lại Branding. Chưa kiểm chứng đăng nhập và đồng bộ thật trong bản cài này.
