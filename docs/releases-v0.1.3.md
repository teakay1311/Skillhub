# Skillhub v0.1.3

Bản Universal cho macOS Intel và Apple Silicon. Ứng dụng hiển thị tên **Skill Manager**.

- Gộp đồng bộ iCloud/thư mục với toàn bộ sửa lỗi đã review: nguồn quét, quyền đọc symlink, tiếp quản Skill, consumer và cảnh báo quét lại.
- Bảo toàn UUID, package hash, nhóm, bản nháp, bản sao xung đột và các liên kết Agent. Giữ migration thư viện cũ sang schema 2; không tự áp dụng công cụ bảo trì lên dữ liệu người dùng.
- Bổ sung các sửa lỗi đã có trên nhánh iCloud: chờ phiên bản chưa tải đủ, chống lùi epoch, sao lưu trước thay thế, khôi phục offline và giới hạn gói khi đồng bộ.
- Gỡ triển khai đồng bộ dịch vụ cũ, luồng đăng nhập, token, cấu hình khóa dịch vụ và website cũ khỏi sản phẩm. Marketplace GitHub, nhập/xuất ZIP, Editor và sao lưu cục bộ được giữ.

## Cài đặt

Tải `Skillhub_0.1.3_universal.dmg` từ [Release](https://github.com/teakay1311/Skillhub/releases/tag/v0.1.3), kéo **Skill Manager** vào **Applications**. Đối chiếu SHA-256 với `SHA256SUMS` trong cùng Release.

Bản được ký ad-hoc, chưa được Apple notarize. Xem [README](../README.md) nếu macOS yêu cầu xác nhận mở ứng dụng.

## Kiểm chứng

Kết quả tích hợp, lệnh kiểm tra và giới hạn được ghi tại [báo cáo phát hành](verification-v0.1.3.md). Các báo cáo review cũ và fixture trong repository là bằng chứng lịch sử, không phải cấu hình hay tính năng đang đóng gói.

Xem [thiết lập iCloud](icloud-sync.md), [quyền riêng tư](privacy.md) và [các sửa R1–R2](post-review-r1-r2.md).
