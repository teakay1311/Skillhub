# Skillhub v0.1.5

Bản Universal cho macOS Intel và Apple Silicon. Ứng dụng hiển thị tên **Skill Manager**.

- Giảm dữ liệu nạp cho danh sách/chi tiết và giới hạn số hàng hiển thị; giữ trạng thái đang dùng khi đọc lại dữ liệu.
- Quản lý nguồn Skill liên kết bằng luồng xem trước và xác nhận: lưu vào Thư viện để chỉnh sửa, cập nhật đích thật có backup, hoặc gỡ riêng symlink đã chọn và giữ đích/các Agent khác.
- Phát hiện ứng dụng Agent ứng viên bằng metadata mà không khởi chạy; hỗ trợ root phân loại của Hermes, phân biệt ứng dụng/CLI, thư mục Skill và khả năng cài đặt. CLI chậm hoặc bằng chứng hết hạn được ghi là chưa xác minh.
- Giữ bốn nguồn Marketplace có sẵn; khám phá repository GitHub công khai không cần đăng nhập, xác minh Skill theo commit. Giữ kết quả/progress khi evict cache, cho tiếp tục sau lỗi tạm thời với ngân sách giới hạn; không báo đã xác minh toàn bộ khi chưa hoàn tất. Tìm kiếm repository ẩn danh vẫn chịu phân trang và quota GitHub.
- Khôi phục snapshot offline khi thêm/bật/khôi phục nguồn mặc định đủ điều kiện; lỗi seed giữ cấu hình. Sửa phản hồi chi tiết đến sai thứ tự để Skill đang mở không bị xóa nội dung, đồng thời giữ đúng snapshot phục vụ tải và modal.

Không thêm schema hoặc dependency. Không tự cài Skill lên Agent và không thay đổi định dạng backup/iCloud.

## Cài đặt

Tải `Skillhub_0.1.5_universal.dmg` từ [Release](https://github.com/teakay1311/Skillhub/releases/tag/v0.1.5), kéo **Skill Manager** vào **Applications**. Đối chiếu SHA-256 với `SHA256SUMS` trong cùng Release.

Bản được ký ad-hoc, chưa được Apple notarize. Xem [README](../README.md) nếu macOS yêu cầu xác nhận mở ứng dụng.

## Kiểm chứng

Review cuối chạy lại 78/78 test frontend, TypeScript và production build đạt; ca tái hiện A/B độc lập chuyển từ fail sang pass. Trong đó có 15 test mới về thứ tự phản hồi, single-flight, snapshot, request tải và modal. Bộ Rust 209 library + 5 repair-tool đã đạt ở lượt kiểm chứng R1–R4; backend giữ nguyên từ đó, không chạy lại benchmark/native smoke diện rộng.

Review dùng OCR delegation: 40 tệp được đối chiếu (1 đọc diff mới, 39 kế thừa review sau xác minh cùng hash/base/rules), 14 tệp bị loại theo cấu hình; các test vẫn được chạy. Không diễn giải thành audit toàn bộ ứng dụng hay xác nhận mọi cấu hình máy thực tế.

Kết quả kiểm tra gói Universal, commit phát hành, chữ ký và checksum nằm trong `verification.json` của Release. Lịch sử GitHub Releases được giữ; DMG cũ trong thư mục dự án chỉ được dọn sau khi bản thay thế đã kiểm chứng.
