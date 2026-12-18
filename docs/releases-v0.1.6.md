# Skillhub v0.1.6

Bản sửa lỗi Universal cho macOS Intel và Apple Silicon; ứng dụng hiển thị tên **Skill Manager**. Không thêm tính năng, schema dữ liệu hoặc dependency mới.

- Sửa tính nhất quán dữ liệu Thư viện: hợp nhất trash/purge, giữ tombstone và bản cài Agent; restore giữ revision/ngày hợp lệ; metadata, FTS và nháp lưu trong giao dịch phù hợp.
- Sửa quét và quản lý nguồn Skill: giữ context category Hermes, nguồn protected và symlink; không tạo lại yêu cầu quét giả khi dùng chung target; giữ phân loại history sau đổi Global root. Chỉ scan thành công đúng root mới giải phóng pending tương ứng.
- Sửa iCloud/thư mục đồng bộ: xử lý placeholder, giữ local commit và receipt khi chưa upload đủ checkpoint, không để upload flag của package orphan chặn checkpoint hợp lệ; giảm đọc/parse revision và tái dùng CAS đã xác minh.
- Sửa các trường hợp rollback/journal, physical identity thay đổi, bảo vệ preview CAS qua symlink, khởi tạo DB dở và backup/storage move.
- Sửa GitHub rate-limit/cache/tree truncated và các phản hồi UI đến muộn, chọn thư mục, Escape/Back, map Project khi khôi phục.

## Cài đặt

Tải `Skillhub_0.1.6_universal.dmg` từ [Release v0.1.6](https://github.com/teakay1311/Skillhub/releases/tag/v0.1.6), mở DMG và kéo **Skill Manager** vào **Applications**. Đối chiếu SHA-256 với `SHA256SUMS` trong cùng Release.

Bản được ký ad-hoc, chưa được Apple notarize. Không cần tắt Gatekeeper; xem [README](../README.md) nếu macOS yêu cầu xác nhận mở.

## Bằng chứng kiểm chứng

Review mới nhất: **263 test Rust + 5 repair + 92 frontend**, native all-targets check và **45/45 snapshot dữ liệu** đạt. Hai probe lỗi gốc và đối chứng được chạy lại độc lập: baseline 2 lỗi/1 đạt, source sau sửa 3/3 đạt. Reader release: fixture lớn p95 **240,90 ms**, history **11,79 ms**, ngưỡng 250 ms; đây là đo trên máy QA, không bảo đảm mọi máy hết lag.

Xem [báo cáo review cuối](qa/r1-rescan-history-review/REVIEW.md), [24 nhóm lỗi Antigravity](qa/antigravity-v015-fixes/REPORT.md), [R1/R2 context](qa/r1-r2-context-completion/REPORT.md) và [hai R1 cuối](qa/r1-rescan-history-completion/REPORT.md).

Không chạy iCloud/GitHub thật hoặc native UI/events end-to-end trong vòng R1 cuối. Một test ZIP 100 MiB ngoài phạm vi được bỏ theo kế hoạch; benchmark M1/live GitHub không bật. Kết quả không được diễn giải là audit toàn bộ ứng dụng.

Commit build, kiến trúc Universal, chữ ký, DMG và checksum được ghi trong `verification.json` kèm Release. DMG cũ trong thư mục dự án chỉ được dọn sau khi bản thay thế đã kiểm chứng; lịch sử Releases được giữ.
