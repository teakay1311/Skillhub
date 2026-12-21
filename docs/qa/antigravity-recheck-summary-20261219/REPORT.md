# Tổng hợp Antigravity kiểm tra lại bản sửa

Nguồn mới nhất của đúng dự án: phiên `cb23d1c3-b639-4be8-a44e-77d69de0132d`, kết luận step 119 lúc **17:46:50 ngày 19/12/2026 (UTC+7)**. Đây là lượt kiểm tra worktree `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, sau bản sửa R1/R2; không dùng lại báo cáo main lúc 12:04.

**Kết quả báo cáo chính: 1 lỗi Medium cần sửa, 3 lưu ý Low; ngoài ra có 1 test thất bại do giả định đường dẫn của fixture.** Codex đã đối chiếu các vị trí code dưới đây, chưa chạy lại test/tái hiện runtime trong lượt tổng hợp. Các mức ưu tiên là phân loại của Antigravity.

| Mã tổng hợp | Phân loại | Vấn đề, cách gặp và ảnh hưởng | Căn cứ source hiện có |
|---|---|---|---|
| NEW-01 | Cần sửa — Medium | Bắt đầu đăng nhập GitHub → chuyển sang Thư viện/Marketplace → quay lại Cài đặt trước khi trình duyệt xác nhận. `busy` cục bộ reset về false, UI không suy trạng thái chờ từ backend; nút Hủy đăng nhập biến mất, nút Kết nối xuất hiện và bấm vào báo `GITHUB_AUTH_IN_PROGRESS`. Lượt đăng nhập trước vẫn có thể hoàn tất hoặc hết hạn; không phải kẹt vĩnh viễn, deadline hiện có 600 giây. Cùng nhóm hiển thị này: khi ngắt từ `disconnect_pending`/`reconnect`, tiêu đề có thể ghi nhầm đang chờ đăng nhập. | `src/components/pages/GitHubConnectionSettings.tsx:9,40,47`; `src-tauri/src/services/github_auth.rs:478–508,527`. Đã đọc lại source; báo cáo không đưa bằng chứng thao tác native E2E cho case này. |
| NOTE-01 | Low — Antigravity chưa ưu tiên sửa | `cancel()` tăng generation ngay cả khi không có lượt đăng nhập chờ. Request Marketplace giữ generation cũ có thể bị vô hiệu hóa không cần thiết. Cần giới hạn việc đổi thế hệ theo đúng operation đang hủy. | `src-tauri/src/services/github_auth.rs:227–238`. Hành vi tăng generation có trong source; chưa tái hiện runtime ảnh hưởng Marketplace ở lượt này. |
| NOTE-02 | Low — rủi ro cần rà | Lưu token Keychain đồng bộ khi đang giữ `SESSION.write()` trên worker. Nếu Keychain yêu cầu tương tác/bị khóa, tác vụ có thể chờ và giữ khóa phiên, làm chậm các chức năng cần đọc trạng thái GitHub. | `github_auth.rs:451–458,599–607`; `core/github_credentials.rs:58–73` dùng `options(service,true)`. Chưa có bằng chứng đo lag hoặc tái hiện Keychain bị khóa; không kết luận đây là nguyên nhân mọi thao tác chậm. |
| NOTE-03 | Low — tổ chức QA trước merge | Các module `review_auth_probes.rs`, `review_runtime_probes.rs`, `REVIEW_LOOPBACK` nằm sau `cfg(test)`. Đây là quyết định giữ làm regression hay dọn artifact, không phải lỗi chức năng ở bản build thật. | Đã kiểm tra khai báo `cfg(test)` trong `github_auth.rs` và `github_runtime.rs`. Không có lý do tự động xóa test/docs chỉ vì tên có chữ review. |
| TEST-01 | Test chưa đạt; không tính là lỗi ứng dụng đã chứng minh | `ic4_tilde_and_inverse_overlap_are_rejected` tạo thư mục QA dưới current worktree rồi `strip_prefix(home_dir).unwrap()`. Worktree `/private/tmp/...` nằm ngoài Home nên panic `StripPrefixError` trước khi kiểm tra hành vi cần thử. Fixture phụ thuộc vị trí checkout; cần fixture phù hợp hoặc nêu rõ điều kiện môi trường. | `src-tauri/src/services/fix_regressions.rs:271–275`; log Antigravity step 114 xác nhận lỗi cả khi chạy riêng. Chưa chạy lại dưới Home, vì vậy không khẳng định đã chứng minh pass ở Home. |

## Những kết quả đạt do Antigravity báo cáo

- 12/12 lỗi AG cần sửa trước đó, cùng 7/7 mục Low đã chọn triển khai, được đánh giá sửa đúng. Ba mục Low cũ giữ nguyên có lý do. Không đưa chúng trở lại danh sách lỗi mới.
- Frontend 121/121; OAuth Worker 5/5.
- Backend 283 pass / 1 fail; log ghi chạy 288 test. Lỗi fail được chỉ rõ ở TEST-01; không gọi cả bộ backend là xanh.
- OCR được Antigravity báo cáo đọc 45/45 file sau khi loại `docs/qa/**`. Đây là độ phủ của lượt Antigravity, khác độ phủ 9/9 file R1/R2 của lượt Codex trước. NEW-01 thuộc file GitHubConnectionSettings không đổi trong delta R1/R2 nên không nằm trong 9 file đó.

Reviewer backend của Antigravity còn ghi chú phụ ngoài ba Low trong kết luận chính: watcher retry ghi cờ SQLite mỗi 20 ms có thể kéo dài nếu DB lỗi cố định (`watcher.rs:45–53`). Source có vòng lặp này; chưa có runtime repro của DB hỏng/read-only. Không cộng nó thành một lỗi mới đã xác minh.

## Hướng điều chỉnh được nêu, chưa thực thi

Ưu tiên NEW-01: UI phải dựa vào trạng thái kết nối đang chờ ở backend và giữ thao tác Hủy sau khi component được tạo lại; phân biệt rõ đăng nhập/ngắt kết nối. Kiểm tra state/status và caller của cancel cùng nhau trước khi sửa, không chỉ thay nhãn. Giữ nguyên dữ liệu Library, quyền public-only và phiên Keychain ngoài tác động trực tiếp của thao tác.

NOTE-01/02 là các điểm cần xác minh reachability/tác động trước khi chốt phạm vi sửa; NOTE-03 không mặc nhiên yêu cầu xóa test; TEST-01 cần xử lý/ghi rõ để không che một lượt backend chưa đạt.

Hồ sơ gồm `antigravity-report.md` (kết luận gốc, chỉ chuẩn hóa link), `antigravity-test-evidence.json` và `provenance.json`. Không sửa code/config/database, không merge hay xóa QA artifact trong lượt tổng hợp này.
