# Chính sách quyền riêng tư Skillhub

Cập nhật cho kết nối GitHub tùy chọn, ngày 19/12/2026.

Skillhub lưu thư viện Skill, nhóm, bản nháp, package, cấu hình Agent/Project và nhật ký thao tác trên Mac của bạn. Ứng dụng không gửi dữ liệu thư viện lên máy chủ của Skillhub, không quảng cáo hoặc phân tích hành vi.

## Đồng bộ tùy chọn

Khi bạn kết nối thư mục iCloud Drive, Skillhub ghi các gói Skill, metadata thư viện và hồ sơ cài đặt thiết bị vào kho riêng đã chọn. macOS và tài khoản iCloud của bạn đảm nhiệm chuyển tệp theo chính sách của Apple. Skillhub không nhận mật khẩu hay token Apple Account và không dùng CloudKit. SQLite, bản nháp đang làm việc và đường dẫn cài đặt trực tiếp của Agent không được đưa vào thư mục đồng bộ.

Đồng bộ iCloud chỉ đi qua thư mục do bạn chọn và không yêu cầu tài khoản Skillhub. Dữ liệu cục bộ và bản sao phục hồi cũ do bạn kiểm soát. Ngắt kết nối đồng bộ không xóa dữ liệu trên máy hoặc iCloud; chức năng đặt lại kho yêu cầu xác nhận trong ứng dụng.

## Kết nối khác và xóa dữ liệu

Marketplace có danh mục đi kèm ứng dụng, kiểm tra cập nhật GitHub ở nền khi đến hạn và tải gói khi bạn yêu cầu. Chỉ repository công khai được hỗ trợ; các kiểm tra an toàn hiện có vẫn được áp dụng.

Kết nối tài khoản GitHub là tùy chọn. Khi kết nối, ứng dụng mở trình duyệt GitHub và nhận mã qua địa chỉ loopback trên chính Mac. Dịch vụ đổi token riêng của Skillhub trên Cloudflare Workers chuyển mã/token làm mới tới endpoint OAuth cố định của GitHub qua HTTPS; dịch vụ không nhận Skill, đường dẫn Agent hoặc dữ liệu thư viện. GitHub và Cloudflare nhận thông tin mạng cần thiết để xử lý kết nối. Dịch vụ giữ trạng thái phiên, PKCE challenge và callback tối đa 10 phút; bộ đếm giới hạn sử dụng địa chỉ IP đã băm được dọn sau cửa sổ ngắn. Không lưu access token/refresh token trên dịch vụ và không bật nhật ký request/body của Worker.

Token trên Mac được lưu cùng nhau trong một mục Keychain không đồng bộ iCloud, riêng theo định danh ứng dụng. Tùy chọn kết nối, thời gian chờ quota và mã người dùng GitHub dạng số phục vụ phân tách quota được giữ trong dữ liệu cục bộ của ứng dụng, ngoài thư viện đã chọn. Token không đi vào giao diện, SQLite thư viện, backup ZIP hoặc kho iCloud. Các lời gọi lấy repository vẫn đi trực tiếp từ Mac tới GitHub; token không gửi tới raw/CDN hoặc host tùy chỉnh.

Ngắt GitHub trên máy này ngừng sử dụng token và xóa mục Keychain cục bộ; lỗi xóa được hiển thị để thử lại. Việc này không thu hồi quyền trên các Mac khác và không thay đổi tài khoản iCloud. Bạn có thể thu hồi toàn bộ quyền ứng dụng tại mục Authorized OAuth Apps của GitHub. Nội dung Skill có thể chứa dữ liệu riêng của bạn; kiểm tra trước khi nhập, xuất hoặc đồng bộ.

Bạn có thể sao lưu ZIP, gỡ thư mục kho trong Finder sau khi ngắt kết nối trên các máy, hoặc xóa thư viện cục bộ sau khi đóng ứng dụng và giữ bản sao cần thiết. Xóa một tệp trên iCloud có thể truyền việc xóa tới các Mac cùng tài khoản.

Skillhub không đăng ký dịch vụ trả phí và không tự nâng cấp iCloud+. Dung lượng dùng chung phụ thuộc tài khoản iCloud của bạn. Mã nguồn được cung cấp theo Apache 2.0; hỗ trợ qua [GitHub Issues](https://github.com/teakay1311/Skillhub/issues).
