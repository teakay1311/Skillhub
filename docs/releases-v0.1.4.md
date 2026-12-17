# Skillhub v0.1.4

Bản Universal cho macOS Intel và Apple Silicon. Ứng dụng hiển thị tên **Skill Manager**.

- Marketplace có sẵn danh mục 643 Skill từ bốn nguồn GitHub hiện có; mở để duyệt, tìm kiếm và xem chi tiết khi chưa có mạng, không cần cấu hình hoặc đăng nhập GitHub.
- Tự kiểm tra cập nhật khi mở Marketplace và có kết nối, làm mới ở nền; giữ danh mục, bộ lọc, modal và bản nháp đang dùng.
- Sửa R1: tuổi cache theo lần GitHub xác nhận thành công; dọn cache reset metadata đúng và giữ rate limit còn hiệu lực.
- Sửa R2: đối chiếu cache trong transaction trước công bố, thử lại riêng nguồn tối đa một lần khi cache bị dọn/thay thế; không báo thành công giả.
- Phục hồi metadata cache cũ một lần, giữ UUID/hash/nhóm/nguồn của Skill local. Không đổi schema, định dạng backup/iCloud hoặc cài Skill tự động lên Agent.

## Cài đặt

Tải `Skillhub_0.1.4_universal.dmg` từ [Release](https://github.com/teakay1311/Skillhub/releases/tag/v0.1.4), kéo **Skill Manager** vào **Applications**. Đối chiếu SHA-256 với `SHA256SUMS` trong cùng Release.

Bản được ký ad-hoc, chưa được Apple notarize. Xem [README](../README.md) nếu macOS yêu cầu xác nhận mở ứng dụng.

## Kiểm chứng

Review sau sửa: 19 kiểm thử catalog, 55 frontend và 8 hồi quy liên quan đạt, cùng probe R1/R2 qua API backend thật và ngưỡng prune 100 MiB. DB QA giữ UUID/hash/nhóm/nguồn; integrity đạt, không lỗi khóa ngoại. Chi tiết sửa tại [R1/R2](cache-fixes-r1-r2.md) và [Marketplace](marketplace-ready.md).

Tiêu chí native cold start ≤5 giây còn chưa xác minh do observer không ghi được timing hợp lệ; không tính tiêu chí này là đạt. Đây không phải lỗi startup đã được xác nhận. Không kéo dài smoke test.

Kết quả kiểm tra gói Universal, commit phát hành, kiến trúc và checksum nằm trong `verification.json` của Release. Bản cũ vẫn được lưu trong lịch sử GitHub Releases.
