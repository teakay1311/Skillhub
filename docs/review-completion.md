# Kết quả xử lý các mục Antigravity còn lại

Ngày kiểm chứng: 16/12/2026. Phạm vi là 6 mục còn lại ở vòng 2 và 3 điểm nhẹ, không phải kiểm toán mới toàn bộ ứng dụng.

Đợt review tiếp theo phát hiện R-01–R-03; kết quả sửa và bằng chứng ngày 17/12/2026 được báo riêng tại [review-fixes-r01-r03.md](review-fixes-r01-r03.md).

## 1. Trạng thái

| Mã | Kết quả | Thay đổi đã thực hiện |
|---|---|---|
| REG-01 | Đã sửa theo quy tắc đã chốt | Hiện symlink hợp lệ/hỏng/vòng lặp; giữ nguồn entry và đích riêng; chỉ lấy nội dung từ nguồn trực tiếp đã xác minh trong phạm vi quét. Cache v2, kiểm tra lại quyền/nguồn khi đọc và gỡ nội dung khi mất quyền. |
| BUG-20 | Đã làm rõ và đồng bộ hợp đồng | Giữ chặn nhập sensitive. `allow_sensitive=true` trả lỗi từng item, không cấp ngoại lệ; thông báo sửa nguồn rồi quét lại. CAS có đường lưu an toàn, từ chối gói nhạy cảm/invalid trước publication. |
| BUG-R2-02 | Đã sửa | Kiểm tra active/hash trước CAS và trong transaction; chặn kết quả cũ đối với trash/purged/đã sửa; FTS giữ metadata tùy chỉnh; rollback cả item khi bước ownership lỗi. |
| BUG-46 | Đã sửa | Dọn unmanaged/protected orphan đúng key của Agent bị xóa, kể cả đã liên kết owner; giữ vị trí dùng chung, bản managed/adopted và file trên đĩa. |
| BUG-R2-01 | Đã sửa | Giới hạn tên bản mới sau chuẩn hóa NFC và nối hậu tố, đếm ký tự Unicode; giữ bản gốc và recovery draft khi lưu lỗi. |
| BUG-59 | Đã sửa | Frontend/Mock khóa Project theo capability; backend từ chối trước khi tạo project; không báo thành công với danh sách root mới rỗng. Custom Agent mới trong Mock cũng có cờ Global-only. |
| LOW: hash URL Marketplace | Đã sửa | Ánh xạ `packageHash` từ kết quả inspect URL giống bootstrap. |
| LOW: Escape, draft sạch | Giữ nguyên | Hàm lấy recovery chỉ trả `dirty=1`; không có bằng chứng lỗi phục hồi nháp trong mục này. Không mở rộng thay đổi vòng đời Editor. |
| LOW: nút X progress Mock | Giữ nguyên | Không thay chính sách đóng/hủy Production; bộ parity 175 kịch bản vẫn đạt. |

Không bổ sung dependency hoặc đổi schema SQLite. Có trường DTO tùy chọn mới: `source_paths`, `content_readable`, `content_block_reason`, `matched_base_hash`. Trường cuối giữ hash thư viện lúc quét để ngăn replace ghi đè một bản vừa được sửa. TypeScript và state bridge đã cập nhật; thiếu cờ quyền đọc mặc định không cho xem nội dung.

## 2. Bằng chứng trước/sau

Baseline trước sửa: typecheck sạch, frontend 38/38, Rust 100/100 đạt, benchmark `bench_m1` vốn ignored. Trong sandbox mặc định, 9 test localhost bị `Operation not permitted`; chạy lại với quyền mở localhost xác nhận toàn bộ baseline đạt. Không sửa các test mạng để né giới hạn này.

Bốn ca hồi quy mới được chạy trước khi sửa và **đều thất bại đúng lỗi**:

| Ca | Trước sửa | Sau sửa |
|---|---|---|
| Symlink ngoài root | 0 observation, mong đợi 1 | Có observation readonly, không nội dung/hash; không nhập được. |
| Tên nháp dài | Tên vượt 256 ký tự | Tên hợp lệ; backup/restore/migrate giữ UUID/hash/tên. |
| Custom Agent không hỗ trợ Project | Backend trả thành công thay vì lỗi | Bị chặn, không tạo project; orphan có owner được dọn khi xóa Agent. |
| Scan cũ rồi đưa Skill vào Trash | `ok_count=1`, mong đợi 0 | `ok_count=0`, lỗi item; FTS không tái chèn UUID trash/purged. |

Hai kỳ vọng cũ được cập nhật đúng quyết định sản phẩm: symlink/cycle được hiển thị thay vì ẩn, và cache không có phiên bản không được tiếp quản. Các kiểm tra không đọc ngoài phạm vi, chặn sensitive, giữ vị trí chung, transaction rollback vẫn được giữ và mở rộng.

## 3. Ma trận kiểm chứng

| Nhóm | Test / bằng chứng |
|---|---|
| S1/S2/S3: symlink, alias, revoke, mở lại, quyền | `completion_external_symlink_is_visible_without_content`; `completion_symlink_aliases_cache_revoke_and_inspection_boundary`; `completion_cache_v1_legacy_and_bad_payload`. Trace test ghi lại đường dẫn thực sự đi vào hàm inspect gói: chỉ có nguồn trực tiếp được chọn, không có đích ngoài phạm vi hoặc đường alias. |
| A1: sensitive, cờ xác nhận, batch, secret xuất hiện sau quét | `completion_sensitive_batch_and_late_secret_never_publish`. Gói bị chặn không được đăng ký trong packages, kết quả không chứa giá trị secret QA. |
| A2: trash/purge, metadata, SQL lỗi, bản thư viện vừa sửa | `completion_stale_trash_and_purge_cannot_be_adopted`; `completion_replace_preserves_metadata_and_rolls_back_fts_failure`; `completion_late_library_edit_and_failed_draft_keep_existing_data`. |
| D1: xóa Agent, orphan có owner, dùng chung, rollback | `completion_delete_autolinked_orphan_and_reject_unsupported_project` và các test `ag_agent_delete_is_scoped_atomic_and_keeps_disk`, `a1_*`, `b1_*`, `b2_*` hiện có. |
| N1/N2: tên Unicode, vòng đời draft, backup/restore/migrate | `completion_long_draft_roundtrip`; `completion_late_library_edit_and_failed_draft_keep_existing_data`. |
| U1/M1: sự kiện form, empty/error/success, hash URL | 4 test trong `tests/review-completion.test.tsx`; tương tác handler thật dưới AppContext cô lập, không coi stub IPC là bằng chứng filesystem. |
| R1: audit/apply/retry/rollback/newer-data/checksum | 3 test của example `repair_local_data`; có kiểm tra nguồn không đổi byte khi audit, plan sửa tay/cũ bị từ chối, lỗi SQL rollback, tên sửa rõ ràng và pause sync, snapshot hỏng bị chặn, rollback không đè dữ liệu mới. |

Kết quả cuối: **typecheck PASS; frontend 42/42; Rust 109/109, 1 benchmark ignored; maintenance 3/3; production web build PASS; git diff --check PASS**.

Log thực thi và manifest/receipt QA nằm trong `/private/tmp/skillhub-review-completion-20261216/`. Bản sao log và manifest tham khảo ở `docs/qa/review-completion/`. Các kiểm tra SQLite/Agent/CAS đều dùng kho tạm; không mở kho người dùng để chạy QA.

## 4. Trình duyệt thực tế và giới hạn bằng chứng

Đã mở Vite tạm tại `http://127.0.0.1:1420/` bằng tab QA riêng, chạy luồng có UI thật:

1. Kết quả quét → Linked Skill readonly, không có nút nhập; Private Workflow có cảnh báo nhạy cảm và không có nút nhập.
2. AI Agents → tạo `QA Global Only` → Phạm vi quét → Thêm thư mục → đổi Agent: lựa chọn scope chỉ còn Global; thêm `/qa/scan-root` xuất hiện đúng `QA Global Only · Global`.
3. Marketplace → Nhập URL `https://github.com/anthropics/skills` → preview danh mục → Xong: giao diện hoạt động, không kẹt modal. Console error: 0.

Đây là **browser Mock**, không xác nhận IPC/native macOS, Google OAuth hay dữ liệu GitHub thật. Hash URL Production được kiểm chứng bằng test handler và DTO; mutation/ownership/rollback được kiểm chứng bằng Rust và filesystem/SQLite cô lập. Không build DMG, không chạy ứng dụng đóng gói, không phát hành. Tab QA đã đóng, Vite do phiên này tạo đã tắt.

## 5. Phục hồi và hoàn tác

Công cụ được triển khai và thử trên QA; hướng dẫn tại [data-repair.md](data-repair.md). Chưa kiểm kê hoặc sửa kho thật, nên không tuyên bố mọi dữ liệu lịch sử của người dùng đã sạch lỗi.

- Data apply phải có manifest mới khớp workspace/root/fingerprint và snapshot trước sửa; không tự đoán tên/hash lịch sử.
- Đổi metadata sẽ pause sync, không tự upload. Gói trong Trash bị thay nội dung chỉ phục hồi khi có backup đủ bằng chứng.
- Rollback dữ liệu từ chối khi có dữ liệu mới hoặc snapshot sai checksum. Không ghi đè toàn kho bằng backup cũ.
- Hoàn tác code chỉ bằng diff thuộc đợt này; giữ file ngoài phạm vi. App cũ không hiểu cache v2 sẽ không sử dụng cache đó; quét lại để có kết quả phù hợp. Không có schema migration phải đảo ngược.
