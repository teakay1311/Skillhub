# Review kết nối GitHub và cơ chế cập nhật Marketplace

**Kết luận: còn 3 lỗi cần sửa — 1 mức cao, 2 mức trung bình. Chưa thể xác nhận triển khai đầy đủ kế hoạch.**

Review ngày 19/12/2026, Open Code Review v1.14.10, chế độ **delegation / workspace**. Baseline `18e2f1e69872782c64e7d5273247141184971b03`; nhánh `codex/github-connection-refresh`, worktree `/private/tmp/skillhub-github-connection-refresh`. Các thay đổi đang chưa commit. Review toàn bộ 32 file source/config/test/tài liệu thay đổi, không trộn với các vòng R1 cũ.

## 1. Các lỗi đã kiểm chứng

### R1 — Cao: hủy tác vụ khi đang rotation vẫn cho phép gửi lại refresh token cũ

- Vị trí chính: `src-tauri/src/services/github_auth.rs:433–459`, đặc biệt POST tại dòng 434 và cleanup chỉ chạy khi future trả về `Err` tại dòng 447.
- Luồng liên quan: `commands.rs:971` → `OperationManager::cloud_scope` (`core/ops.rs:128–150`) → runtime authorization. Đổi thư viện/restore hủy future đang treo trên HTTP bằng cách drop future.
- Tái hiện: dùng phiên giả có token hết hạn; máy chủ loopback đã nhận POST refresh đầu tiên và giữ phản hồi; gọi `invalidate_cloud()` để mô phỏng thay thư viện; gọi authorization lần nữa trong cùng tiến trình.
- Kết quả: preference đã là `disabled` nhưng bộ nhớ vẫn là `connected`; máy chủ nhận **2 POST cùng một refresh token cũ**. Cleanup sau `.await` không được chạy khi future bị drop. Mutex single-flight được thả nên lần gọi sau có thể gửi lại token đã được nhà cung cấp tiêu thụ.
- Ảnh hưởng: với phiên có rotation, đổi thư viện giữa lúc làm mới có thể làm mất khả năng tiếp tục phiên và buộc đăng nhập lại. Đây là lỗi nhánh refresh, không phải kết luận phiên GitHub thật hiện tại đã hỏng. Vi phạm quy tắc đã chốt: không retry token cũ sau kết quả không xác định; vòng đời auth tách khỏi dataset.
- Hướng sửa trong phạm vi: làm vòng rotation an toàn khi future bị hủy; vô hiệu hóa bundle cũ trong bộ nhớ trước điểm gửi có thể tiêu thụ token, hoặc để một tác vụ auth sở hữu toàn bộ rotation độc lập với future dataset. Không giữ khóa auth/DB qua HTTP. Trường hợp không thể xác định kết quả phải chuyển reconnect, không tái sử dụng refresh cũ.
- Bằng chứng: `probe-rotation.log`, probe `cancelled_rotation_must_not_retry_old_refresh` trong `review-probes.patch`.

```text
REVIEW_ROTATION: state_after_cancel=connected; refresh_posts=2;
old_refresh_reused=true; next_request_succeeded=true
expected refresh_posts=1, actual=2
```

`next_request_succeeded` là hành vi của máy chủ giả dùng để đo việc gửi lại; không khẳng định GitHub thật chấp nhận refresh token đã dùng.

### R2 — Trung bình: lỗi token bị từ chối biến thành hủy im lặng, UI giữ trạng thái phiên cũ

- Vị trí chính: `src-tauri/src/services/marketplace.rs:561–563`.
- Chuỗi nguyên nhân: HTTP 401 → `github_runtime.rs:270–272` gọi `github_auth::invalidate`, tăng generation và chuyển reconnect → error handler gọi `client.auth.publication()?` với lease vừa hết hiệu lực → thay `GITHUB_RECONNECT` bằng `CANCELLED`.
- Liên quan giao diện: `commands.rs:972` không phát library event cho `CANCELLED`; invalidation trong runtime cũng không phát `github-connection-changed`. `catalogService.ts:52` bỏ qua `CANCELLED`, không readback. AppContext vì thế không nhận generation mới và không chạy luồng dọn discovery theo phiên.
- Tái hiện backend: request đi qua nhánh xác thực API chính thức bằng token giả; adapter chỉ đổi đích socket sang loopback; máy chủ trả HTTP 401. Gọi đúng hàm `marketplace_refresh_index_mode`.
- Kết quả backend: state `reconnect`, generation 2, nhưng caller nhận `CANCELLED`. Probe frontend với lỗi trả về này giữ state `connected`, generation 1, **0 lần readback**. Trạng thái có thể tự được sửa bởi một lần đọc khác/mở lại Cài đặt; không khẳng định sai vĩnh viễn.
- Ảnh hưởng: cảnh báo cần đăng nhập lại và generation trên UI không nhất quán với backend; kết quả/discovery của phiên cũ không được reset ngay theo kế hoạch.
- Hướng sửa trong phạm vi: bảo toàn tín hiệu auth cần reconnect và thông báo trạng thái mới tới frontend; vẫn chặn publication từ lease cũ. Phân biệt hủy dataset/người dùng với vô hiệu hóa tài khoản, không ghi lỗi auth cũ vào cache Library.
- Bằng chứng: `probe-invalidation.log`, `probe-ui-invalidation.log`, hai probe tương ứng trong patch.

```text
REVIEW_INVALIDATION: http_calls=1; native_error=CANCELLED;
backend_state=reconnect; backend_generation=2
REVIEW_FRONTEND_INVALIDATION:
{"visibleState":"connected","visibleGeneration":1,"readbackCalls":0}
```

### R3 — Trung bình: request xếp hàng vẫn gửi Authorization cũ sau khi ngắt kết nối

- Vị trí chính: `src-tauri/src/services/github_runtime.rs:150–195`, điểm thiếu kiểm tra sau acquire permit, ngay trước `request.send()`.
- Nguyên nhân: gắn bearer token và kiểm tra generation trước khi chờ semaphore. Trong lúc chờ, `disconnect()` đã xóa phiên/Keychain giả; sau khi lấy được slot chỉ kiểm tra quota, rồi gửi request đã gắn token cũ. Kiểm tra generation sau response là quá muộn để ngăn lần gửi này.
- Tái hiện: giữ cả hai API permit; poll request đến trạng thái chờ; ngắt phiên thành công; trả permit. Máy chủ loopback đếm request và kiểm tra bearer giả.
- Kết quả: backend đã `anonymous` nhưng server vẫn nhận **1 request mang Authorization của phiên cũ**; caller chỉ nhận `CANCELLED` sau khi gửi xong.
- Ảnh hưởng: thao tác ngắt chưa chặn đầy đủ request còn xếp hàng; có thể tiếp tục dùng quota/tài khoản cũ sau khi UI báo ngắt. Không phát hiện token bị gửi tới host bên thứ ba; allowlist và chặn redirect vẫn hoạt động.
- Hướng sửa trong phạm vi: kiểm tra lease sau mọi thời gian chờ permit và sát điểm gửi; kiểm tra lại trước mỗi retry. Giữ giới hạn đồng thời và không giữ khóa auth qua network await.
- Bằng chứng: `probe-queued-logout.log`, probe `queued_request_must_not_send_after_disconnect` trong patch.

```text
REVIEW_QUEUED_LOGOUT: backend_state=anonymous;
requests_received_after_logout=1; prior_fake_authorization_received=true;
final_error=CANCELLED
```

## 2. Đối chiếu yêu cầu đã chốt

| Phạm vi | Kết quả | Bằng chứng |
|---|---|---|
| GH-01: auto bỏ qua nguồn đầy đủ còn mới; manual tương thích caller cũ và tuân thủ cooldown | Đạt ở phạm vi kiểm chứng | Backend `automatic_refresh_skips_fresh_sources_but_manual_still_checks_etag`; frontend single-flight tests; command mode mặc định manual |
| GH-02: quota theo thời hạn, không coi hết chờ là cập nhật thành công, giữ partial cache khi lỗi | Đạt ở phạm vi kiểm chứng | `marketplace-connection.test.ts`, catalog-refresh/state-bridge tests; backend cache/deadline tests |
| Kết nối tùy chọn bằng browser + PKCE, callback loopback, Worker đổi mã một lần, không retry POST | Đã có và các test hiện có qua | Rust callback/auth lifecycle, Worker 5/5; xem giới hạn native bên dưới |
| Token trong Keychain riêng; DTO/backup không chứa token; chỉ repository công khai | Đạt trong test hiện có | Auth lifecycle backup scan, allowlist test, private repository rejected before content; không thấy source/secret ngoài phạm vi |
| Rotation an toàn khi bị hủy; ngắt chặn request đang chờ; UI nhận generation mới khi auth mất hiệu lực | **Chưa đạt** | R1, R2, R3 với 4 probe tái hiện |
| Giữ 4 nguồn mặc định, Library/Agent/backup/sync liên kết, không đổi schema lõi | Chưa thấy hồi quy ngoài ba lỗi trên trong phạm vi test | 269 backend và 95 frontend qua; các flow cụ thể bên dưới |

Nguồn đối chiếu là các quyết định đã chốt trong cuộc trò chuyện, source và hồ sơ triển khai. Page kế hoạch `page_de6234625c3481918ca3ed1bb59f9275` hiện bị kết nối Pages từ chối quyền đọc trong lượt review này. Vì vậy không tuyên bố đã đọc lại/đối chiếu từng dòng bản Page hiện tại; không coi bản tự báo cáo triển khai là bằng chứng duy nhất.

## 3. Kiểm thử đã chạy lại trong lượt review

| Kiểm tra | Kết quả | Log |
|---|---|---|
| Toàn bộ frontend unit/render tests | **95/95 qua**, 10 file | `frontend-tests.log` |
| Worker OAuth tests | **5/5 qua** | `worker-tests.log` |
| Nhóm backend GitHub | **11/11 qua** | `backend-github-tests-unrestricted.log` |
| Hồi quy backend Library/Agent/Marketplace/backup/sync | **269 qua**, 4 ignored, 2 filtered | `backend-regressions.log` |
| Build frontend | Qua | `frontend-build.log` |
| `cargo check --locked --all-targets` | Qua | `backend-check.log` |
| Probe reviewer bổ sung | **4 assertion thất bại, tái hiện 3 lỗi nêu trên** | Các `probe-*.log` |

Nhóm 11 GitHub nằm trong nhóm 269; không cộng hai nhóm thành số test độc lập. Lượt đầu sandbox chặn bind `127.0.0.1` làm 7 test lỗi `Operation not permitted`; đã lưu log riêng và chạy lại cùng test với quyền loopback được cấp, tất cả qua. Đây là hạn chế sandbox, không tính là lỗi ứng dụng.

Hai bài filtered là `ic4_tilde_and_inverse_overlap_are_rejected` (fixture phụ thuộc vị trí dưới Home) và `ic5_maximum_raw_package_roundtrips_with_zip_overhead` (gói cực lớn). Không chạy thêm probe GitHub live rộng, benchmark ignored hoặc lặp smoke đăng nhập thật. Đây không phải tuyên bố đã kiểm chứng hai bài filtered trong lượt này.

Các flow dữ liệu liên quan đã qua trong lượt backend này gồm:

1. `live_commit_etag_and_blob_reuse_keep_identity_and_invalidate_only_unverified_package_hash`: giữ danh tính và chỉ vô hiệu hóa package hash chưa xác minh.
2. `backup_restore_source_seed_preserves_linked_library_and_draft`, `bug_r2_02_replace_fts_preserves_live_name_and_description_override`: backup/source seed không làm mất liên kết, draft, tên và mô tả đang dùng.
3. `followup_retargeted_alias_blocks_update_and_uninstall_of_new_target`, `interrupted_swap_and_uninstall_restore_old_package`: chặn cập nhật/gỡ nhầm target và khôi phục cài đặt bị ngắt.
4. `verified_replacement_backup_keeps_its_identity_after_storage_move`, các test folder-sync/revision/checkpoint: backup và trạng thái đồng bộ giữ danh tính qua di chuyển/ghi đồng thời.

## 4. Native smoke và giới hạn bằng chứng

Hồ sơ triển khai trước review ghi nhận owner đã sign-in → cold restart → local disconnect trên QA arm64 debug ad-hoc. Review đã đọc lại JSON và xác minh **31/31 checksum artifact khớp**. Các trạng thái Keychain metadata tồn tại sau đăng nhập, preference được ghi lại khi khôi phục, và item không còn sau ngắt phù hợp với đường code tương ứng.

Không chạy lại smoke này trong lượt review, không đọc password/token Keychain, không gọi Cloudflare để thay cấu hình. Không có ảnh UI sau restart; inode/preference chỉ là bằng chứng gián tiếp kết hợp với source. Native QA dùng Library rỗng về Skill (0 skills), không có root Agent/iCloud thật; vì vậy JSON native đó **không tự chứng minh** toàn bộ liên kết Skill có dữ liệu. Bằng chứng liên kết dựa thêm vào các regression fixture nêu trên.

Probe mới chỉ dùng fake tokens, Keychain giả chọn qua `SKILLHUB_AUTH_QA_CHILD`, SQL/temp roots riêng và loopback. Riêng hai probe runtime có adapter đổi URL socket sang loopback trong bản sao, giữ nguyên URL logic API để chạy đúng nhánh Authorization/401. Không gửi token thật hoặc gọi GitHub thật. Chưa kiểm chứng runtime Intel, installer/notarization, token thật hết hạn hoặc remote revoke thật.

## 5. Phạm vi OCR và tính toàn vẹn

Preview mặc định ghi nhận 64 file: 41 reviewable, 23 excluded. Bộ lọc mặc định bỏ cả một số test/docs nên giữ nguyên preview gốc và dùng rule review riêng cùng `--exclude 'docs/qa/**'` để tách mã nguồn khỏi artifact triển khai. Không có mã nguồn nào bị sửa trong quá trình chọn file.

| Chỉ số | Giá trị |
|---|---:|
| `total_files` từ scoped workspace preview | 64 |
| `reviewed_files` trong bộ chọn OCR cuối | 25 |
| `skipped_files` / excluded trong bộ chọn OCR cuối | 39 |
| `coverage_rate` trên toàn inventory OCR | 39,0625% |
| Reviewable đã đọc / reviewable được chọn | **25/25 — 100%** |
| File test/docs/lock bị loại mặc định, được rà bổ sung theo yêu cầu toàn bộ thay đổi của user | **7/7** |
| Tổng phạm vi source/config/test/docs có thay đổi | **32/32 — 100%** |
| Artifact QA triển khai được loại khỏi code coverage | 32 |

7 file bổ sung là `docs/privacy.md`, `src-tauri/Cargo.lock`, `src-tauri/src/services/catalog_ready_tests.rs`, `tests/catalog-refresh.test.tsx`, `tests/state-bridge.test.ts`, `services/github-oauth/README.md`, `tests/marketplace-connection.test.ts`. Các file này được xem xét riêng, không gọi là đã được OCR mặc định chọn. 32 artifact gồm log, báo cáo, snapshot, patch, ZIP và manifest; không tính bản sao source trong patch/ZIP thành các file code độc lập. `checklist.json` liệt kê từng `(path,status)`, kết quả và lý do loại; `summary.json` giữ số liệu máy đọc được.

`integrity-verification.json`: **32/32 hash source review không thay đổi**, **722/722 file tracked main khớp baseline**, **31/31 checksum hồ sơ triển khai khớp**. Reviewer chỉ tạo log, patch probe trong bản sao và báo cáo QA. Không sửa source thực, commit, merge, push, release, thay ứng dụng cài đặt, hay thay dữ liệu Library/Agent/iCloud thật.

## 6. Thay đổi hành vi có chủ đích, không phải lỗi

Trước thay đổi, Marketplace dùng GitHub ẩn danh. Nay người dùng có thể kết nối/ngắt tài khoản qua Cài đặt (`GitHubConnectionSettings.tsx`); quota và discovery gắn với phiên, còn Library và định danh Skill vẫn độc lập tài khoản. Browser chỉ xin phạm vi công khai đã cho phép; repo riêng tư bị chặn rõ.

Auto refresh nay bỏ qua nguồn hoàn chỉnh còn mới; manual vẫn kiểm tra theo thao tác người dùng nhưng không vượt cooldown (`marketplace.rs:441–448`). Cảnh báo hết thời hạn chờ chuyển sang lỗi cần kiểm tra lại, không tự báo cập nhật thành công (`marketplaceConnection.ts:3–7`). Đây là các hành vi phù hợp phương án đã chốt.

## 7. Tái hiện và bàn giao

`review-probes.patch` chứa toàn bộ bổ sung reviewer, **chỉ áp dụng vào một bản sao disposable của source đã khóa hash**, không áp dụng vào worktree thật. Bản sao đang có sẵn tại `/private/tmp/skillhub-github-review-20261219/probe-source`. Có thể chạy mỗi Rust probe bằng `SKILLHUB_AUTH_QA_CHILD=1 cargo test --locked --lib <tên_probe> -- --exact --nocapture` từ `src-tauri` của bản sao; test frontend bằng `npm test -- tests/review-auth-invalidation.test.ts`. Test process riêng tránh dùng chung global auth giữa các probe. Chạy Rust probes cần quyền HTTP loopback; không cần quyền Keychain thật.

Tên Rust đầy đủ:

```text
services::github_auth::review_probes::cancelled_rotation_must_not_retry_old_refresh
services::github_runtime::review_probes::revoked_session_must_surface_reconnect_not_silent_cancel
services::github_runtime::review_probes::queued_request_must_not_send_after_disconnect
```

Ưu tiên sửa R1, sau đó R2 và R3; giữ các probe làm tiêu chí regression. Lượt này kết thúc ở review và đề xuất sửa, chưa sửa code.
