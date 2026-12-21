# Review thay đổi Skill Hub sau đợt sửa 15 lỗi

**Kết luận: còn 2 lỗi được tái hiện — 1 mức cao, 1 mức trung bình. Chưa thể xác nhận đã hoàn thành toàn bộ kế hoạch.** Chưa sửa source sản phẩm trong vòng review này.

## Phạm vi và phương pháp

Review bằng **open-code-review, chế độ delegation**: OCR CLI v1.14.10 chọn file và cung cấp rule; host model đọc diff, caller và kiểm chứng. Không dùng OCR native LLM pipeline hay tuyên bố có một reviewer/model độc lập khác.

- Worktree: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, nền HEAD `18e2f1e69872782c64e7d5273247141184971b03`.
- Dùng workspace mode, nên bao gồm staged/unstaged/untracked được OCR chọn; không dùng range mode làm mất delta chưa commit. Đã review cả phần OAuth còn trong workspace và phần sửa mới có liên quan.
- Preview ban đầu: 135 file phát hiện, 79 reviewable. Preview tập trung sau khi loại `docs/qa/**`: **43 reviewable, đã review 43, skipped 0, coverage 100% trong phạm vi reviewable**. Tổng 92 file bị loại được ghi từng đường dẫn/lý do tại `excluded-files.json`; không phải đã review 135/135 file.
- 92 file loại gồm 82 theo cấu hình QA/hồ sơ sinh ra, 6 test source theo mặc định OCR, 3 extension không hỗ trợ và 1 binary. Sáu test source bị loại vẫn được thực thi trong bộ test, không tính là đã code-review chúng: `catalog_ready_tests.rs`, `tests/catalog-refresh.test.tsx`, `tests/state-bridge.test.ts`, `tests/full-repairs.test.tsx`, `tests/marketplace-connection.test.ts`, `tests/review-auth-invalidation.test.ts`. Các rule và checklist theo `(path,status)` được lưu nguyên vẹn.
- Source trước/sau review được đối chiếu **737 file, không thay đổi/mất file nào** (`source-integrity.json`). Probe bổ sung chỉ nằm trong bản sao `/private/tmp/skillhub-full-review-20261219/probe-source`, không thêm test hay vá production source trong worktree chính.

## R1 — Cao: tiếp tục chỉnh sửa khi discard đang chờ làm mất recovery của nội dung mới

Vị trí chính: [AppContext.tsx:926](/private/tmp/skillhub-github-connection-refresh/src/state/AppContext.tsx:926). Phần liên quan: `CoreModals.tsx:2153`, `SkillEditorView.tsx:130`, `tauriBackend.ts:446`, `library.rs:962` và `library.rs:980`.

Tình huống có thể xảy ra khi IPC/SQLite chậm:

1. Sửa Skill, mở xác nhận và bấm **Bỏ thay đổi**. Lệnh native discard đang chờ; editor được giữ đến khi lệnh hoàn tất.
2. Nút **Tiếp tục chỉnh sửa** vẫn hoạt động, cũng như đường đóng modal; nó chỉ đóng UI, không hủy lệnh discard đã gửi.
3. Nhập nội dung mới. Autosave được xếp sau discard qua `writeDraft` hoặc chạy sau lúc discard hoàn tất.
4. Discard xóa hàng `editor_drafts`. Autosave tiếp theo chỉ `UPDATE`, tác động 0 hàng nhưng trả thành công. Owner check ở `finish` giữ editor mới trên màn hình, nhưng không bảo vệ được bản recovery đã bị xóa.

**Kết quả:** nội dung mới vẫn hiện trong editor nhưng không có bản nháp để khôi phục khi app bị đóng bất ngờ. Gói Skill đã lưu không bị thay đổi trong probe. Đây là phần còn thiếu của AG-10, có liên quan đến owner/cancellation AG-09; không phải chỉ lỗi hiển thị.

Bằng chứng kiểm chứng mới:

- `r1-probe.log`: chạy handler React thật của AppProvider + SkillEditorView, dùng deferred `invoke` và giữ hàng đợi `writeDraft` thật. Assertion cần recovery mới thất bại. Log: `calls=["discard","save"]`, `editorStillOpen=true`, `visibleText="new text after cancelling discard"`, `recoveryDraft=null`.
- `r1-native-sql.log`: kiểm tra bổ trợ gọi các hàm Rust/SQLite thật trên Library tạm theo đúng thứ tự. Log: **`save_returned_ok=true; recovery_rows=0; committed_package_unchanged=true`**, integrity/FK assertion qua. Bài này xác nhận semantics native mà probe frontend sử dụng, không phải một lần bấm UI native thật.
- `verification-probes.patch` chứa toàn bộ probe để tái chạy trên bản sao source có cùng manifest.

Hướng sửa tối thiểu: cho discard một trạng thái pending thống nhất ở UI/caller. Khi lệnh xóa chưa có kết quả, không cho tiếp tục chỉnh sửa/đóng modal/Escape rồi tạo một phiên draft mới; khi lỗi phải mở lại khả năng thao tác và giữ nội dung. Nếu vẫn cho phép hủy, cần fence deletion theo đúng phiên/version của draft và đảm bảo autosave mới có journal hợp lệ; chỉ kiểm owner sau `await` là chưa đủ. Không được đổi mọi autosave sang tạo hàng vô điều kiện vì có thể phục hồi nhầm draft cũ.

## R2 — Trung bình: Rename và RepairSlug trong cùng plan tự xung đột revision

Vị trí: [repair_local_data.rs:388](/private/tmp/skillhub-github-connection-refresh/src-tauri/examples/repair_local_data.rs:388), liên quan `make_plan:273` và `execute:393`.

1. Một Skill có slug lệch package; người dùng đồng thời cung cấp tên đã duyệt qua `--name`.
2. `make_plan` tạo `Rename` trước, rồi tạo `RepairSlug` với revision hiện tại, ví dụ 3.
3. Trong transaction, `Rename` tăng revision thành 4. `RepairSlug` vẫn yêu cầu revision=3.
4. Tool từ chối chính thay đổi trước đó của nó bằng **`Skill changed; refusing slug repair`**, dù không có writer bên ngoài.

`r2-probe.log` xác nhận trên CAS/SQLite thật ở Library tạm: plan có cả hai operation, apply thất bại; row sau đó vẫn là `("Old label","old-slug",3)` nhờ rollback. **Không có dữ liệu bị sửa nửa vời**, nhưng kế hoạch bảo trì hợp lệ không thực hiện được. Điều này khiến phần xử lý dữ liệu cũ của AG-01 chưa hoàn chỉnh.

Hướng sửa: hợp nhất thay đổi cùng Skill hoặc tính đúng revision nội bộ cho các operation trong cùng transaction, trong khi vẫn pin/check trạng thái ban đầu và CAS trước apply. Giữ stale-plan check, snapshot/receipt và rollback; không đơn giản bỏ kiểm tra revision. Bổ sung case kết hợp sửa tên + slug, lỗi giữa transaction và rollback của cả hai trường.

## Đối chiếu 15 mục chính

“Đạt trong phạm vi” dưới đây nghĩa là source/caller và test liên quan phù hợp, chưa thấy finding mới trong coverage; không có nghĩa đã thử mọi trạng thái của ứng dụng thật.

| Mục | Kết luận review | Bằng chứng/giới hạn |
|---|---|---|
| AG-01 | Chưa hoàn chỉnh | Marketplace/scanner slug propagation và backup/restore regression qua; công cụ sửa dữ liệu cũ còn R2 khi kết hợp Rename. |
| AG-02 | Đạt trong phạm vi | Kiểm nhóm active bên trong insert transaction; `repair_ag02_deleted_group_is_validation_and_does_not_publish` qua. |
| AG-03 | Đạt trong phạm vi | Có backup cả collision replace; pin và recheck UUID/hash/revision. `repair_ag03_slug_collision_replace_has_verified_backup` và backup regressions qua. |
| AG-04 | Đạt trong phạm vi | Watcher worker chờ dataset, ghi rescan marker, bỏ đường dẫn epoch cũ khi nhận biết swap. Barrier regression qua; không đo stress FSEvents trên mọi điều kiện OS. |
| AG-05 | Đạt trong phạm vi | Giữ ParentDir chưa xác minh, guard source policy/context/projection; test path và existing symlink semantics qua. |
| AG-06 | Đạt trong phạm vi | CAS validation và package/Skill/FTS chung transaction; missing metadata và SQL failure rollback test qua. |
| GH-R1 | Đạt trong phạm vi | Owned refresh task + single-flight. Probe dataset cancellation xác nhận một POST refresh và không dùng lại refresh cũ. |
| GH-R2 | Đạt trong phạm vi | Giữ GITHUB_RECONNECT qua refresh, event/readback và generation UI. Probe 401 trả đúng reconnect; frontend suite qua. |
| GH-R3 | Đạt trong phạm vi | Auth lease được kiểm sau chờ permit và trước dispatch; probe queued logout nhận 0 request sau ngắt. |
| AG-07 | Đạt trong phạm vi | Reset thoát Discovery và giữ catalogue/Library; regression frontend qua. |
| AG-08 | Đạt trong phạm vi | UI chỉ chặn managed/adopted Global; backend tiếp tục kiểm dữ liệu mới nhất. Frontend và Agent/project regressions qua. |
| AG-09 | Luồng owner thông thường đạt; có giao điểm R1 | Dùng state hiện tại/owner khi callback hoàn tất; không tự coi check UI này là fencing được native deletion sau hủy. |
| AG-10 | Chưa hoàn chỉnh | Error/retry và double-submit thông thường qua, nhưng người dùng tiếp tục chỉnh sửa khi discard pending gây R1. |
| AG-11 | Đạt trong phạm vi | Kiểm token/workspace sau refresh; không bật wizard cũ sau hủy; deferred-IPC test qua. Không kết nối iCloud thật. |
| AG-12 | Đạt trong phạm vi | Key theo action/resource, chống trùng và callback owner. Test independent rows/duplicate/late completion/mixed modal qua; backend locks giữ nguyên. |

## Đối chiếu 10 LOW

| Mục | Kết luận review |
|---|---|
| LOW-01 | Snapshot classifier được dùng một lần cho inspect; revalidation khi commit giữ nguyên. Import regressions qua; không có benchmark để tuyên bố mức tăng tốc. |
| LOW-02 | Đọc bounded 1 MiB+1 trước parse/staging, oversized fixture qua. |
| LOW-03 | Giữ dataset guard qua network là quyết định bảo toàn publication hiện có; không tháo guard. Chưa đánh giá latency mọi migration/network. |
| LOW-04 | Có filesystem identity để nhận case alias/ancestor overlap; fixture qua. Không tuyên bố đã thử mọi filesystem volume. |
| LOW-05 | Retry chỉ ở fixture, production không đổi; bộ backend mới qua. |
| LOW-06 | Discovery báo lỗi qua notification; frontend suite qua. |
| LOW-07 | File preview có request/owner check; frontend suite qua. |
| LOW-08 | NOASSERTION ở UI update giữ review gate giống backend; frontend suite qua. |
| LOW-09 | Form đã sửa có thể submit lại; banner giữ đến submit là hành vi được giữ. Không phát hiện lỗi logic mới cần sửa. |
| LOW-10 | Không có finding mới chứng minh sidebar làm mất thao tác; không redesign. Không chạy ma trận mọi kích thước màn hình. |

## Kiểm chứng các tính năng liên quan

| Thực thi mới trong vòng review | Kết quả | Hồ sơ |
|---|---|---|
| Frontend toàn bộ test hiện có | **108 passed**, 12 files | `frontend.log` |
| Backend hiện có | **281 passed**, 4 ignored, 2 filtered | `backend.log` |
| Maintenance hiện có, serial | **6/6 passed** | `maintenance.log` |
| Worker tests, provider stub | **5/5 passed**, không deploy | `worker.log` |
| Frontend production build | **Passed**, asset index-DswdFlVI.js | `build.log` |
| R1 supplemental frontend | **FAIL như mong đợi để tái hiện lỗi**: mất recovery mới | `r1-probe.log` |
| R1 supplemental Rust/SQLite | **PASS quan sát**: save trả OK, recovery=0 sau delete | `r1-native-sql.log` |
| R2 supplemental maintenance | **FAIL như mong đợi để tái hiện lỗi**: self-induced revision mismatch | `r2-probe.log` |

Bộ backend mới bao gồm regression Library/editor, scanner/adopt, install/uninstall/shared consumers, backup/restore/migration, folder sync/tombstone, Marketplace/cache/discovery và GitHub mock. Các test xanh chưa phát hiện regression khác trong các nhánh chúng bao phủ; hai probe mới cho thấy chúng còn thiếu case kết hợp/cancellation kể trên.

Hai test filtered: `ic4_tilde_and_inverse_overlap_are_rejected` (Home-sensitive) và `ic5_maximum_raw_package_roundtrips_with_zip_overhead` (gói rất lớn). Bốn test ignored có sẵn gồm benchmark và live GitHub probe; tên/lý do trong `backend.log`. Không tính các test này là đã chạy.

Giới hạn vòng review: không mở lại app thật, không lặp native smoke, không đăng nhập/revoke/đợi token thật hết hạn, không thay Keychain, không nối iCloud thật, không cài/gỡ Skill vào Agent thật. R1 là controlled React/IPC probe cộng với Rust/SQLite thật, không phải bản ghi thao tác người dùng native. Vì vậy không khẳng định toàn bộ ứng dụng và mọi thiết bị đã nghiệm thu end-to-end.

## Hồ sơ tái kiểm tra

- `preview.json`, `preview-unfiltered.json`, `rules.json`, `checklist.json`, `coverage.json`, `excluded-files.json`: quyết định chọn file/rule và coverage.
- `findings.json`: comment schema của skill, có path/line/severity/category.
- `verification-probes.patch`: chỉ áp vào bản sao source đã xác minh, không áp vào production để “sửa” lỗi.
- `review-source-before.json`, `source-integrity.json`, `source-review-hashes.json`: source cố định và chứng minh không sửa trong review.
- `SHA256SUMS`: checksum hồ sơ bàn giao. Diff tạm do Git xuất ra đã đọc hết và xóa sau review; có thể dựng lại từ HEAD và worktree đã ghim hash.

Lệnh chính: `ocr delegate preview --format json --exclude 'docs/qa/**'`; rule dùng cùng danh sách file và cùng exclusion. Test baseline dùng `npm test -- --run`, `node --test services/github-oauth/worker.test.mjs`, `npm run build`, `cargo test --locked --lib -- --skip ic4_tilde_and_inverse_overlap_are_rejected --skip ic5_maximum_raw_package_roundtrips_with_zip_overhead`, `cargo test --locked --example repair_local_data -- --test-threads=1`. Probes bổ sung chạy trên source copy; không dùng token hay dữ liệu thật.

**Cần xử lý R1 và R2 trước khi kết luận hoàn tất kế hoạch.** Không commit/merge/push/release hoặc vá code trong vòng review này.
