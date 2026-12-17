# Chính sách quyền riêng tư Skillhub

Cập nhật cho v0.1.2, ngày 16/12/2026.

Skillhub lưu thư viện Skill, nhóm, bản nháp, package, cấu hình Agent/Project và nhật ký thao tác trên Mac của bạn. Ứng dụng không có máy chủ thu thập dữ liệu, quảng cáo hoặc phân tích hành vi.

## Đồng bộ tùy chọn

Khi bạn kết nối thư mục iCloud Drive, Skillhub ghi các gói Skill, metadata thư viện và hồ sơ cài đặt thiết bị vào kho riêng đã chọn. macOS và tài khoản iCloud của bạn đảm nhiệm chuyển tệp theo chính sách của Apple. Skillhub không nhận mật khẩu hay token Apple Account và không dùng CloudKit. SQLite, bản nháp đang làm việc và đường dẫn cài đặt trực tiếp của Agent không được đưa vào thư mục đồng bộ.

Skillhub chỉ đồng bộ qua thư mục do bạn chọn và không có tài khoản đăng nhập riêng. Dữ liệu cục bộ và bản sao phục hồi cũ do bạn kiểm soát. Ngắt kết nối đồng bộ không xóa dữ liệu trên máy hoặc iCloud; chức năng đặt lại kho yêu cầu xác nhận trong ứng dụng.

## Kết nối khác và xóa dữ liệu

Marketplace tải danh mục/gói từ GitHub khi bạn yêu cầu, giữ các kiểm tra an toàn hiện có. Nội dung Skill có thể chứa dữ liệu riêng của bạn; kiểm tra trước khi nhập, xuất hoặc đồng bộ.

Bạn có thể sao lưu ZIP, gỡ thư mục kho trong Finder sau khi ngắt kết nối trên các máy, hoặc xóa thư viện cục bộ sau khi đóng ứng dụng và giữ bản sao cần thiết. Xóa một tệp trên iCloud có thể truyền việc xóa tới các Mac cùng tài khoản.

Skillhub không đăng ký dịch vụ trả phí và không tự nâng cấp iCloud+. Dung lượng dùng chung phụ thuộc tài khoản iCloud của bạn. Mã nguồn được cung cấp theo Apache 2.0; hỗ trợ qua [GitHub Issues](https://github.com/teakay1311/Skillhub/issues).
