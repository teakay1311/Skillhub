# Kết quả triển khai R1/R2 — 18/12/2026

Đã sửa hai finding trong kế hoạch được duyệt [Sửa bảo vệ nguồn plugin và trạng thái upload](https://chatgpt.com/space/page_f38317b98e34819184a4025846616dbe), trên nhánh `codex/antigravity-v015-fixes`, HEAD nền `61c02e19978f0e09244c796394d17ee968a0682a`. Chưa commit, merge, push hoặc phát hành. Chỉ có 8 file Rust thay đổi so với baseline đầu đợt này; 474/482 file baseline còn lại giữ nguyên byte. Main vẫn sạch. Các thay đổi và báo cáo QA từ những vòng trước được giữ nguyên; xem [scope-check.json](scope-check.json), [source-manifest.json](source-manifest.json) và [incremental.diff](incremental.diff).

1. **R1 — nguồn plugin bị nhận nhầm personal.** Thay việc chọn token Agent đầu tiên bằng route gồm các component liên tiếp; phân loại một lần ở root được cấp quyền. Scanner dùng context root cho observation/binding và cache cũ. Installer kiểm context root khi lập kế hoạch và kiểm live trước apply. Registry ưu tiên root đã resolve theo RootIdentity; binding cũ hoặc root bị gỡ không được tự bỏ bảo vệ lịch sử. Grant/base_ownership vẫn xét độc lập; không cấp quyền từ owner UUID.
2. **R2 — xác nhận upload khi thiếu tệp bắt buộc.** Checkpoint cuối trả ID của toàn bộ revision đã xác minh, package được lịch sử tham chiếu và reset marker hiện hành. Vòng upload kiểm `required ⊆ present` trước và sau flags, kiểm lại descriptor/epoch, không đọc thêm revision/ZIP payload. Khi thiếu tệp, giữ local commit và receipt hợp lệ, ghi `waiting_icloud` cùng timestamp upload NULL. Public `all_uploaded()` giữ API no-args và kiểm genesis/reset của active epoch.

R1 có một điều chỉnh trong quá trình nghiệm thu: Hermes category phải kế thừa context cha, thay vì tự trở thành root namespace độc lập. [category-red.log](category-red.log) ghi nhận test thất bại với bản sửa ban đầu. Sau điều chỉnh, [context-final.log](context-final.log) và lượt suite cuối đều đạt. Registry dùng context đã resolve một lần mỗi lần kiểm bảo vệ; classifier không truy vấn DB hoặc gọi ngược mutation guard.

| Yêu cầu | Bằng chứng mới trên mã cuối | Kết quả |
|---|---|---|
| Tái hiện hai lỗi trước sửa | [red.log](red.log): plugin adopt=1, uninstall=1, source bị xóa; thiếu genesis trả uploaded=true | Hai regression đỏ đúng nguyên nhân trước sửa |
| Plugin trong `.codex/worktrees/.../skills/.claude/plugins/...` | `r1r2_nested_worktree_skill_repo_keeps_actual_plugin_protected`, log suite | protected, has_writable=false; adopt=0; uninstall skipped=1; tệp giữ nguyên |
| Bảng route/context | `r1r2_route_and_context_matrix`: 15 ca qua helper, discovery, projection, linked-source preview và install planner; thêm entry ngoài root/Project containment/system/explicit read-only | Các lớp thống nhất; personal payload không tự đổi quyền; root plugin độc lập giữ protected |
| Hermes category | `r1r2_hermes_categories_keep_parent_context`: `.hermes/skills/web/.claude/plugins/demo` | Unmanaged writable; preview/adopt được; không bị chặn mutation sai sau grant |
| Mixed batch | `r1r2_mixed_batches_keep_protected_and_process_personal`: adopt/install/update/uninstall × hai thứ tự | Mỗi ca personal hoàn tất, protected skipped; bytes nguồn protected giữ nguyên; không đổi đơn vị commit của từng API |
| Dữ liệu cũ và rollback | `r1r2_legacy_rescan_faults_rollback_all_linked_metadata`: lỗi startup needs_rescan, policy, registry và SQL muộn | Snapshot Skills/FTS/physical installations/consumers/app_meta/observations bằng nhau sau transaction lỗi; bytes/inode Agent giữ nguyên; pending còn nguyên; bỏ trigger thì rescan thành công |
| Idempotent và liên kết | [8 snapshot R1](snapshots/), [snapshot-checks.json](snapshot-checks.json) | UUID/group/hash/owner/consumers giữ quan hệ; rescan lặp không thêm row; metadata quyền bằng nhau sau khi bỏ candidate/run IDs vốn thay đổi mỗi lượt; integrity/FK đạt |
| Thiếu genesis/parent/head/package tổ tiên | `r1r2_full_sync_waits_for_missing_checkpoint_files_and_resumes`: 4 loại tệp × trước listing/sau flag | Cả 8 ca waiting_icloud + timestamp NULL; restore tệp thì up_to_date, cùng revision; chỉ 3 revision, không nhân đôi |
| true/false/None/error, public API, reset | `r1r2_required_subset_flags_and_active_epoch_genesis`, `r1r2_missing_genesis_never_reports_uploaded`, test flags hiện có | Metadata only; false/None/error không success; epoch>1 dùng genesis mới; file dư không bù ID thiếu; orphan không tự thành prerequisite |
| Stale context, placeholder, tamper, retry | Regression hiện có trong lượt cuối: `two_fix_11_stale_upload_completion_cannot_change_context_or_undo_commit`, `ag_02_placeholders_wait_then_resume_without_treating_history_as_empty`, `ag_11_two_hundred_revisions_parse_once_and_detect_same_size_tampering`, `immutable_publication_retry_and_cancel_are_idempotent` | Giữ generation/workspace/store/folder/root/descriptor/epoch/revision fence, byte/hash/graph/receipt và retry waiting hiện có |
| Luồng liên quan | Lượt suite cuối gồm lost grant, policy malformed, alias/shared consumers, unlink từng alias, orphan sau purge, draft/FTS, editor, backup/restore, storage move, Marketplace và discovery | 247 test thư viện + 5 test repair đạt; không có test thất bại |
| Trần I/O | `two_fix_11_full_sync_counts_all_remote_revision_io`, log suite | 200 revision/20 package: no-op=(400 reads,200 parses,0 ZIP); publication=(602 reads,201 parses,1 ZIP). Riêng vòng upload flags=0 reads/0 parses/0 ZIP |
| Hiệu năng reader release | [reader-before.log](reader-before.log), [reader-after.log](reader-after.log) | 429 Skill/448 target/2.109 binding; payload 1.823.890 bytes; p95 trước=234,21 ms, cuối=241,49 ms; đạt ≤250 ms, không đổi dữ liệu/ngưỡng/assertion |
| Compile và phạm vi | [cargo-check.log](cargo-check.log), [scope-check.json](scope-check.json), `git diff --check` | `cargo check --all-targets` đạt; diff không lỗi whitespace; không đổi UI/DTO/schema/dependency/backup format/symlink policy |

Các log nghiệm thu chính là [rust-final.log](rust-final.log), [context-final.log](context-final.log) và [reader-after.log](reader-after.log). [rust-before-category.log](rust-before-category.log), [reader-before-category.log](reader-before-category.log), [focused.log](focused.log), [matrix-final.log](matrix-final.log) là lịch sử trung gian, không được dùng thay kết quả mã cuối. Chữ `FAILED checked=0` trong output suite là output mong đợi của fixture mô phỏng lỗi GitHub; kết quả test tổng là 0 failed.

Lệnh tái chạy trong `src-tauri` của worktree này:

```sh
# Test riêng; dữ liệu đều là tempfile. Biến EVIDENCE chỉ dùng trong test.
SKILLHUB_R1R2_EVIDENCE=/private/tmp/skillhub-r1r2-recheck cargo test --lib r1r2_ -- --nocapture
cargo test --all-targets -- --skip ic5_maximum_raw_package_roundtrips_with_zip_overhead --nocapture
cargo check --all-targets
# Chạy sau khi các workload nặng khác đã kết thúc.
cargo test --release --lib warm_reader_429 -- --ignored --nocapture
```

Lượt mặc định cuối có 247 passed, 3 ignored, 1 filtered out ở thư viện và 5 passed ở repair. Ba ignored là benchmark reader (đã chạy riêng), benchmark rộng M1 và live GitHub probe; ZIP 100 MiB được skip vì đường mã này không đổi theo kế hoạch. Không tính các ca đó thành test vừa đạt. Chỉ chạy lại suite/reader khi có thay đổi production liên quan category, giữ toàn bộ log trung gian; không lặp benchmark đến khi tình cờ đạt.

Giới hạn: đây là kiểm chứng bằng fixture DB/filesystem riêng trên macOS, không thao tác iCloud/Agent/Thư viện thật, không có smoke UI mới. Native upload flags được giả lập đúng tại ranh giới native trong cfg(test); listing, vòng kiểm file, epoch guards và status mapping chạy logic dùng chung production. `cargo check` xác nhận nhánh native production biên dịch, không chứng minh khả năng upload của tài khoản iCloud thật. Upload readiness là xác nhận tại thời điểm kiểm tra, không phải khóa phân tán ngăn máy khác thay file sau đó. Không suy kết quả test thành cam kết toàn ứng dụng không còn lỗi.

Bản sửa sản phẩm nằm trong agents.rs, scanner.rs, installer.rs, source_registry.rs, cloud_sync.rs và folder_store.rs; antigravity_regressions.rs và folder_tests.rs chứa regression QA. source_policy.rs, scan_cache.rs, linked_sources.rs, commands.rs, lib.rs và scheduler được rà theo caller nhưng không cần đổi thêm so với baseline đầu đợt này: chúng dùng authorized roots/RootIdentity/pending/shared mutation guard và conditional SQL hiện có. Tất cả test các luồng đó nằm trong suite cuối.

Rollback code chỉ dùng [incremental.diff](incremental.diff) của đợt này, sau khi kiểm tra diff hiện tại, để giữ các sửa đổi chưa commit trước đó. Không dùng reset/checkout toàn worktree và không rollback dữ liệu thật. Hash trước sửa nằm trong [baseline-sha256.json](baseline-sha256.json), hash source cuối nằm trong [source-manifest.json](source-manifest.json). Các snapshot là dữ liệu QA ngẫu nhiên, không chứa dữ liệu người dùng.
