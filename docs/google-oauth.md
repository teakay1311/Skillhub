# Cấu hình Google OAuth cho bản phân phối

Người dùng cuối không cần nhập client ID hoặc đặt biến môi trường. Bản phân phối dùng Desktop OAuth client ID công khai tại `src-tauri/google-oauth-client-id.txt`.

File này chỉ chứa một client ID dạng `...apps.googleusercontent.com`, không chứa access token, refresh token, khóa tài khoản dịch vụ hoặc mật khẩu. Project `skillhub-desktop-1311` đã được tạo ngày 16/12/2026, không liên kết tài khoản billing và đã bật Google Drive API. Chủ dự án đã đồng ý Google API Services: User Data Policy. Đã đọc lại Console xác nhận **In production / External** và 4 quyền không nhạy cảm được khai báo. Kiểm tra hồi quy đạt 100 bài Rust (1 bài bỏ qua), 38 bài frontend và typecheck. Chưa ghi nhận đăng nhập/đồng bộ thật thành công vì chủ dự án yêu cầu không tiếp tục luồng QA đồng bộ.

Drive API sử dụng Standard Tier mặc định; không đăng ký Scaled Tier hoặc liên kết billing. [Google mô tả Standard Tier không tạo phí Google Cloud](https://developers.google.com/workspace/drive/api/guides/quotas#usage_tiers).

Ứng dụng giữ thứ tự ưu tiên cấu hình:

1. `SKILL_MANAGER_GOOGLE_CLIENT_ID` lúc chạy.
2. `SKILL_MANAGER_GOOGLE_CLIENT_ID` lúc biên dịch.
3. Client ID công khai đi kèm bản phân phối.

Các giá trị trống được bỏ qua. Những bản fork có thể dùng client ID của riêng mình mà không ảnh hưởng cấu hình chính thức.

## Build DMG có đầy đủ cấu hình

Client ID chưa đủ cho Desktop client chính thức này: kiểm tra Google token endpoint bằng refresh token giả trả `invalid_request: client_secret is missing` khi không có secret; khi cung cấp đúng Desktop secret, phản hồi là `invalid_grant` cho token giả. Đây chỉ là kiểm tra cấu hình, không phải bằng chứng đăng nhập hoặc làm mới phiên người dùng thành công.

Tải JSON của **Desktop app** từ Google Console, giữ ngoài Git, rồi chạy:

```sh
python3 scripts/build-macos-release.py /duong/dan/client.json
```

Script xác nhận JSON có đúng Client ID/project, đặt `SKILL_MANAGER_GOOGLE_CLIENT_ID` và `SKILL_MANAGER_GOOGLE_CLIENT_SECRET` chỉ trong môi trường tiến trình build, rồi build DMG Universal có khóa dependency. Cơ chế `option_env!` hiện có đóng gói cấu hình vào binary, nên người dùng cài DMG không cần tự thiết lập. Thứ tự secret vẫn là môi trường lúc chạy > môi trường lúc build. Không đưa JSON hoặc giá trị secret vào mã nguồn, tham số shell hay log; không ghi token người dùng vào gói cài.

Desktop client là public client: secret đóng gói trong binary có thể trích xuất và không phải bí mật bảo mật trên thiết bị người dùng. Google vẫn yêu cầu giá trị đó cho client này; PKCE và kiểm tra state/nonce tiếp tục được giữ nguyên. Các bản fork phải sử dụng cặp Client ID/secret riêng. Tham khảo [OAuth Desktop của Google](https://developers.google.com/identity/protocols/oauth2/native-app).

OAuth dùng trình duyệt hệ thống, PKCE S256, cổng loopback ngẫu nhiên và các scope `openid email profile drive.appdata`. Token của người dùng tiếp tục lưu trong macOS Keychain; dữ liệu thư viện và schema không thay đổi.

## Triển khai Production

Chủ dự án yêu cầu triển khai thật, không tiếp tục luồng kiểm thử. Phiên đăng nhập trước đã bị Google chặn với `403 access_denied` vì ứng dụng ở chế độ Testing; chưa có bằng chứng đăng nhập hoặc đồng bộ thật thành công. Không khởi chạy lại công cụ QA hoặc tự đồng bộ dữ liệu người dùng.

Các bước cấu hình Console cho project `skillhub-desktop-1311`:

1. **Audience**: đã xác nhận **External / In production** bằng cách đọc lại Console. Không cần thêm người dùng vào danh sách Test users cho chế độ này.
2. **Data Access**: đã đối chiếu 4 quyền không nhạy cảm: `openid`, `https://www.googleapis.com/auth/userinfo.email`, `https://www.googleapis.com/auth/userinfo.profile`, `https://www.googleapis.com/auth/drive.appdata`. Hai quyền userinfo tương ứng với alias `email profile` trong code. Không mở rộng quyền toàn Drive.
3. **Branding**: tên Skillhub, email hỗ trợ/liên hệ `teakay1311@gmail.com`, trang chủ công khai `https://skillhub-desktop-1311.web.app/` và chính sách `https://skillhub-desktop-1311.web.app/privacy.html`. Hai URL đã được triển khai qua Firebase Hosting Spark và kiểm tra HTTPS. Chủ dự án xác nhận đã lưu Branding. Google báo **Your branding is not being shown to users**; ảnh View issues do chủ dự án cung cấp xác nhận nguyên nhân: website trang chủ **is not registered to you**. Google yêu cầu xác minh quyền sở hữu trang chủ và chờ **24 giờ** trước khi gửi lại để hệ thống cập nhật. Chưa ghi nhận đã xác minh thương hiệu.
4. Hoàn tất xác minh thương hiệu nếu Google yêu cầu để hiển thị tên/logo. Trạng thái **In production** và trạng thái xác minh thương hiệu là hai việc khác nhau; không tự ghi nhận đã được Google xác minh.
5. Đã build DMG Universal v0.1.1 bằng script trên; xác nhận cả Intel và Apple Silicon có cấu hình Google, chữ ký ad-hoc hợp lệ, nội dung DMG/license/icon đúng và có SHA256SUMS. Bản cài ở `src-tauri/target/releases/v0.1.1/`. DMG công khai v0.1.0 trên GitHub Releases chưa chứa cấu hình Google; không thay đổi tệp phát hành lịch sử đó.

Verification Center xác nhận **Verification is not required since your app is not requesting any sensitive or restricted scopes** cho phần Data Access. Thông báo này không đồng nghĩa Google đã xác minh thương hiệu hoặc đăng nhập/đồng bộ thật đã được kiểm chứng.

Để xử lý lỗi quyền sở hữu: dùng Google Search Console bằng tài khoản chủ project, thêm URL-prefix property `https://skillhub-desktop-1311.web.app/`, lấy HTML tag hoặc HTML file do Google cấp, công bố đúng mã trên trang chủ/root website rồi xác nhận Verify. Giữ mã xác minh trên website sau khi thành công. Chỉ gửi lại Branding sau thời gian 24 giờ Google yêu cầu; không gửi khi chưa hoàn tất hoặc tự khẳng định Google đã chấp nhận tên miền hosting chung.

Không đổi Client ID/project khi chuyển từ Testing sang Production, không liên kết billing và không đăng ký Drive Scaled Tier. Không sửa schema, quy tắc đồng bộ hoặc dữ liệu lịch sử cho thao tác chuyển trạng thái này. Website miễn phí đã triển khai trên chính project; chưa xác nhận Google duyệt xác minh thương hiệu và chưa đăng DMG mới lên GitHub Releases. Chi tiết tại [cấu hình Hosting](../hosting/README.md).

Tham khảo: [trạng thái Audience](https://support.google.com/cloud/answer/15549945?hl=en), [phân loại quyền Drive](https://developers.google.com/workspace/drive/api/guides/api-specific-auth), [yêu cầu Production và tên miền](https://developers.google.com/identity/protocols/oauth2/production-readiness/policy-compliance).
