# Skillhub v0.1.7

Bản Universal cho macOS Intel và Apple Silicon; tên ứng dụng là **Skill Manager**.

- Thêm kết nối GitHub tùy chọn theo phương án đã duyệt: đăng nhập qua trình duyệt, token được xử lý trong native backend và lưu trong Keychain của máy. Không cần đăng nhập để tiếp tục dùng danh mục công khai đã lưu.
- Điều chỉnh cập nhật Marketplace, cache và giới hạn API theo phiên GitHub; giữ danh mục sử dụng được khi kết nối lỗi. Sửa các phản hồi auth/readback đến muộn, giữ lý do lỗi và tránh cập nhật lặp chỉ vì trạng thái tài khoản thay đổi.
- Sửa timer Marketplace bị mất lượt cập nhật khi trạng thái GitHub phục hồi thành anonymous generation 0, gồm callback sát hạn hoặc chạy muộn. Giữ quota, throttle, single-flight và hàng rào phiên/Library hiện có.
- Gộp các bản sửa đã duyệt về tính nhất quán Thư viện, editor/bỏ bản nháp, nguồn Skill, quét Agent và đồng bộ thư mục; bảo toàn dữ liệu liên kết và các luồng quản lý hiện có.

## Cài đặt

Tải `Skillhub_0.1.7_universal.dmg` từ [Release v0.1.7](https://github.com/teakay1311/Skillhub/releases/tag/v0.1.7), mở DMG và kéo **Skill Manager** vào **Applications**. Đối chiếu SHA-256 với `SHA256SUMS` trong cùng Release.

Bản được ký ad-hoc và chưa được Apple notarize. Không cần tắt Gatekeeper; nếu macOS yêu cầu xác nhận mở, làm theo [README](../README.md).

## Kiểm chứng

Review R1 cuối: **203/203 frontend test**, TypeScript và production web build đạt. Reviewer viết thêm **12 probe độc lập**, đều đạt trên bản sửa; cùng probe trên bản trước sửa có 5 ca thất bại đúng lỗi mất timer. 28 snapshot dữ liệu liên kết giữ nguyên. Không phát hiện lỗi mới trong phạm vi review này.

Xem [báo cáo review R1](qa/marketplace-r1-timer-review/REPORT.md), [bằng chứng triển khai](qa/marketplace-r1-timer-implementation/REPORT.md) và [chính sách quyền riêng tư](privacy.md). File `verification.json` đính kèm Release ghi commit build, kết quả kiểm tra bản cài và các kiểm tra phát hành mới nhất.

Kết quả frontend dùng IPC giả lập; không được diễn giải thành đã kiểm chứng mọi chức năng trên máy thật. Vòng R1 cuối không chạy smoke native hoặc đăng nhập GitHub thật. Phiên GitHub có thể yêu cầu kết nối lại nếu Keychain không cho đọc/lưu; dữ liệu Thư viện vẫn được giữ.
