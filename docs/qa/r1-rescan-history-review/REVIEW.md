# Review hai bản sửa R1 — OCR delegation

**Kết luận: chưa phát hiện lỗi mới cần sửa trong delta của vòng này. Hai finding R1-RESCAN và R1-HISTORY đã được sửa đúng theo các tiêu chí kiểm chứng đã chạy.** Không có finding Critical/High/Medium/Low được xác nhận; danh sách comment là rỗng trong [findings.json](findings.json). Kết luận giới hạn ở phạm vi và môi trường dưới đây, không chứng nhận toàn bộ ứng dụng không còn lỗi.

## 1. Phạm vi và cách review

Review theo skill Open Code Review delegate, OCR v1.14.10, **mode: delegation**, host tự phân tích; không gọi native OCR LLM pipeline. Kế hoạch đã duyệt: [Khép hai lỗi R1 về rescan và nguồn lịch sử](https://chatgpt.com/space/page_1f2d5e2112f081919487e263af19c211). Bản nội dung được khóa tại [approved-plan.md](../r1-rescan-history-completion/approved-plan.md).

Nhánh thực tế: `codex/antigravity-v015-fixes`; HEAD nền `61c02e19978f0e09244c796394d17ee968a0682a`. Vì workspace có sửa đổi chưa commit từ nhiều vòng, so với HEAD sẽ lẫn công việc cũ. Đã kiểm hash 564 file khớp manifest bàn giao, sau đó tạo Git workspace tạm từ bốn file baseline trước vòng R1 và chép đúng source cuối vào để OCR preview/rule chọn đúng delta mới nhất. Không dùng nhánh main sạch để thay thế worktree đang triển khai.

| Chỉ số OCR cho delta mới nhất | Kết quả |
|---|---:|
| total_files | 4 |
| reviewed_files | 4 |
| skipped_files | 0 |
| coverage_rate | 100% |
| Excluded trong preview đã thu hẹp | 0 |

Bốn file đều reviewed: `scanner.rs`, `source_policy.rs`, `source_registry.rs`, `antigravity_regressions.rs` trong `src-tauri/src/services/`. Rule group là Rust Review Principles; đã đọc toàn bộ diff của bốn file và theo caller đọc projection/bootstrap/adopt, policy/registry, pending/startup, cập nhật/gỡ và linked-source preview/validate. Không coi vượt test là thay thế việc đọc code.

Preview workspace ban đầu có 142 reviewable và 88 excluded. Trong inventory rộng đó, 4 mục được reviewed đúng delta mới; 138 mục được đánh dấu skipped vì là thay đổi cũ hoặc QA ngoài delta này (coverage của inventory rộng: 2,82%). Đây không phải tuyên bố review toàn bộ sửa đổi chưa commit với HEAD. Từng `(path,status)`, lý do skip và toàn bộ exclusion reason được giữ ở [coverage.json](coverage.json); preview/rule gốc và scoped đều được đính kèm. Các file bị OCR loại không được tính vào coverage bốn file.

## 2. Đối chiếu hai finding với kế hoạch

| Finding | Trước sửa, tái hiện độc lập | Sau sửa, cùng probe | Kết luận |
|---|---|---|---|
| R1-RESCAN | Shared Hermes personal + plugin root: pending=[1,1] sau hai scan thành công; đối chứng personal-only=[0,0] | Shared pending=[0,0], ownership vẫn protected; đối chứng personal-only đạt | Đã sửa |
| R1-HISTORY | Đổi Global root: classifier history personal, projection protected | Projection unmanaged, tracked=false, cùng namespace history | Đã sửa |

Bằng chứng trước/sau được chạy lại trong **bản sao runtime tạm**, không chỉ trích log triển khai: [differential-before.log](differential-before.log) có 2 failed + 1 passed; [differential-after.log](differential-after.log) có 3/3 passed. Hai bên dùng nguyên [differential-probes.rs](differential-probes.rs), cùng baseline phần không đổi; phía sau chỉ thay ba file production của vòng R1. Các probe không được chép vào source dự án.

Một lượt chuyển từ baseline sang source mới ban đầu vẫn chạy binary cũ vì `copy2` giữ mtime cũ và Cargo không compile lại. Log đó được giữ ở [differential-after-stale-build.log](differential-after-stale-build.log), **không dùng để kết luận lỗi ứng dụng**. Đã đổi cách chép trong bản sao, cập nhật mtime, thấy Cargo compile thực sự rồi thu kết quả 3/3 đạt. Chi tiết nằm trong [differential-results.json](differential-results.json).

RESCAN nay so context chung của physical location thay vì coi nhãn first-source là namespace riêng từng binding; vẫn giữ mismatch read_only theo RootIdentity. HISTORY nay dùng snapshot evidence có builder history một lần cho pha projection, giữ marker không xác minh được và guard nguồn cạnh tranh. Không có thay đổi schema, DTO, grant, flow xác nhận hoặc định dạng lưu.

Vị trí chính: [scanner.rs](../../../src-tauri/src/services/scanner.rs) hàm `changed_permission_roots` dòng 1173 và `current_scan_result` dòng 1197; [source_registry.rs](../../../src-tauri/src/services/source_registry.rs) `projection_context` dòng 315; [source_policy.rs](../../../src-tauri/src/services/source_policy.rs) `context_evidence` dòng 597.

## 3. Bằng chứng dữ liệu và các chức năng liên quan

Đã chạy lại nhóm QA tập trung để xuất **45 snapshot mới trong lượt review**, thay vì sao chép snapshot cũ: 15 snapshot của hai R1, 30 snapshot hồi quy đã có. [snapshot-verification.json](snapshot-verification.json) ghi từng file đạt; [verify-snapshots.py](verify-snapshots.py) có thể chạy lại bằng Python từ thư mục báo cáo.

| Luồng / điều kiện | Kết quả kiểm chứng |
|---|---|
| Shared target, scan một phần, đảo Agent/binding | Không tái tạo pending giả; preview chặn adopt/update, uninstall bỏ qua protected, bytes target không đổi |
| Pending đã persist và watcher | Reopen/startup/reader giữ {F,R}; unrelated/cancel không xóa; partial F chỉ dọn F, partial R dọn R; watcher vẫn còn đến full scan checkpoint/epoch hợp lệ |
| Registry/policy khác nhau | 12 chế độ valid/missing/malformed/future/unresolved/read-only/policy empty/thiếu capability/inode thay/current protected đạt kỳ vọng, không cấp quyền ngầm |
| History reader | 12 Skill, 2 category, 8 completed scans; fast path không walk; sau đổi root mỗi projection 1 builder, 2 missing contexts, 1 walk, 1 history row; không trả nội dung hoặc quyền ghi |
| Protection cũ được scan đúng root thay thế | Không đưa cache protected cũ trở lại; ownership unmanaged, không suy grant |
| Giao dịch lỗi và rescan lặp | Legacy/fault có/không cache, startup/policy/registry/SQL muộn giữ rollback; Skill UUID/group/hash/revision/state, FTS, physical identity/owner/consumer scope và metadata liên quan giữ invariant tương ứng |
| Linked-source và quản lý Skill hiện có | Các test import/adopt → sửa metadata/nhóm → editor → update, protected shared, alias unlink, Global/Project, backup/restore/storage move trong suite đạt |
| R2/folder sync liên quan | Missing checkpoint files, receipt/upload flags và orphan package giữ semantics cũ trong fixture giả lập; không đọc ZIP ngoài dự kiến; không sync thật |

Các reader có đối chiếu sáu mảng SQL và `total_changes`; không viết reconcile/ensure từ projection. Các test nguồn có so bytes/inode khi phù hợp, cùng integrity_check/foreign_key_check. Các invariant rescan lặp loại bookkeeping candidate/run IDs và last_scan_at theo kế hoạch, không đòi observations scan mới phải giống lịch sử cũ.

Log tập trung: [targeted-evidence.log](targeted-evidence.log) — 36 passed, 1 reader ignored; [related-sync-evidence.log](related-sync-evidence.log) — 3 passed. Các test này là tập con/ca xuất evidence của suite, không cộng dồn thành số test độc lập mới ngoài tổng bên dưới.

## 4. Kiểm tra thực thi độc lập

| Kiểm tra trong lượt review | Kết quả | Bằng chứng |
|---|---|---|
| Rust all-targets, mặc định song song | 263 lib pass, 5 repair pass, 0 fail | [rust-review.log](rust-review.log) |
| Native all-targets check | Đạt | [native-check.log](native-check.log) |
| Frontend suite | 92/92, 9 file | [frontend-review.log](frontend-review.log) |
| Release reader cũ 429 Skill / 448 target / 2.109 binding | p95 **240,897542 ms**, 1.823.890 bytes | [readers-review.log](readers-review.log) |
| Release history reader 12 / 2 / 8 | p95 **11,789583 ms**, 26.105 bytes | [readers-review.log](readers-review.log) |
| Snapshot được tạo lại và kiểm invariant | 45/45 | [snapshot-verification.json](snapshot-verification.json) |

Hai reader chạy tuần tự, một warm-up + năm mẫu, không chạy cùng workload test/build nặng; giữ nguyên ngưỡng ≤250 ms và ≤3 MiB. Chỉ đo một lượt trong review, không nới gate hoặc lặp đến xanh. Reader lớn đạt nhưng còn khoảng 9,10 ms dưới trần; kết quả này không chứng minh mọi thao tác trên mọi máy đều nhanh hoặc ứng dụng hết lag.

Rust suite có 4 ignored: M1 benchmark, live GitHub và hai reader; hai reader đã chạy riêng. Bỏ đúng một test ZIP 100 MiB ngoài phạm vi theo kế hoạch. Frontend/TS/config không đổi nên không build production frontend hoặc DMG. Lượt review này repair đạt ngay 5/5; không sửa guard hoặc serialize suite để che lỗi.

Lệnh kiểm tra chính, chạy tại `src-tauri` với Cargo target QA có sẵn:

```text
cargo test --locked --all-targets -- --skip ic5_maximum_raw_package_roundtrips_with_zip_overhead
cargo test --locked --lib antigravity_regressions -- --nocapture
cargo test --locked --lib full_sync_ -- --nocapture
cargo check --locked --all-targets
cargo test --locked --release --lib reader_ -- --ignored --nocapture --test-threads=1
```

Frontend chạy tại root: `npm test -- --reporter=dot`. Xuất snapshot dùng `SKILLHUB_R1R2_EVIDENCE` trỏ thư mục QA tạm. Lượt Rust đầu dùng nhầm tên biến có hậu tố `_DIR` nên không xuất snapshot; không có test nào thất bại. Đã chạy lại đúng các nhóm xuất evidence và kiểm đủ 45 file, không chạy lại toàn suite chỉ để lấy snapshot.

## 5. Giới hạn và trạng thái bàn giao

Không phát hiện hồi quy trong các test đã chạy và call graph đã đọc. Chưa kiểm native UI/events end-to-end, iCloud/GitHub thật hoặc thao tác trực tiếp trên dữ liệu người dùng; service/DB/frontend QA không thay thế các bằng chứng đó. Không kiểm lại toàn bộ các sửa đổi của mọi vòng trước với HEAD; phạm vi review là delta hai R1 mới nhất và caller liên quan.

Không sửa code, không thêm tính năng hoặc dependency, không commit/merge/push/build DMG/release. Chỉ thêm bộ báo cáo review này. Source hiện tại và 564 file baseline được đối chiếu hash nguyên vẹn với lúc bàn giao; main vẫn sạch. [review-source-manifest.json](review-source-manifest.json) khóa source được review, [SHA256SUMS](SHA256SUMS) bảo vệ artifact. Xem [coverage.json](coverage.json) để kiểm đầy đủ phạm vi.
