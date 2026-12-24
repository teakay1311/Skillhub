# Skillhub v0.1.8

Bản Universal cho macOS Intel và Apple Silicon; tên ứng dụng là **Skill Manager**.

- Sửa vòng đời lưu/bỏ bản nháp của editor, kiểm tra snapshot khi có thay đổi đồng thời và giữ liên kết Thư viện, package, nhóm và bản cài Agent.
- Giữ định danh AI Agent khi tên hiển thị được chỉnh sửa hoặc chứa ký tự đặc biệt trong các luồng quét/cài đặt Global và Project.
- Sửa phản hồi detail Marketplace đến muộn, tải dữ liệu dùng chung và cleanup theo phiên, workspace và Library; giữ nội dung đúng Skill khi chuyển lựa chọn.
- Cập nhật Marketplace chụp UUID/hash local trước khi chờ detail hoặc hàng đợi. Native CAS từ chối thao tác cũ khi local đã thay đổi; không tự chuyển sang Skill khác hoặc tải mới nếu target không hợp lệ.
- Giữ cổng xác nhận nguồn và xử lý lỗi hiện có; không thêm tính năng mới trong bản phát hành này.

## Cài đặt

Tải `Skillhub_0.1.8_universal.dmg` từ [Release v0.1.8](https://github.com/teakay1311/Skillhub/releases/tag/v0.1.8), mở DMG và kéo **Skill Manager** vào **Applications**. Đối chiếu SHA-256 với `SHA256SUMS` trong cùng Release.

Bản được ký ad-hoc và chưa được Apple notarize. Hướng dẫn mở ứng dụng nằm trong [README](../README.md).

## Phạm vi kiểm chứng

Review trước phát hành: 313/313 test frontend đạt; thêm bốn probe QA độc lập thành 317/317. Mười hai test native được chọn đạt. TypeScript, web build và build QA native đạt.

E2E native trong QA cách ly đã kiểm tra tải Skill từ GitHub, chuyển nhóm, cài lên QA Agent, cập nhật Library và đóng/mở lại ứng dụng. UUID/nhóm/binding được giữ; bản cài Agent giữ bytes cũ và hiển thị cần cập nhật. Backup ZIP, package manifest và SQLite integrity/FK được đối chiếu.

Race frontend được kiểm bằng promise/IPC có kiểm soát; native CAS được kiểm riêng. Vòng review không chụp DB checkpoint riêng ngay sau tải E01; có quan sát UI trước cài Agent và checkpoint trước/sau update. Đây không phải kiểm chứng toàn bộ chức năng, đăng nhập GitHub thật hoặc benchmark hiệu năng toàn ứng dụng.

File `verification.json` đính kèm Release ghi commit build và kết quả kiểm tra mới cho bản cài phát hành.
