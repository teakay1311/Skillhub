# Kết quả triển khai 24 nhóm lỗi Antigravity v0.1.5

Branch: `codex/antigravity-v015-fixes`, base `61c02e19978f0e09244c796394d17ee968a0682a`.

Phạm vi: sửa BUG-01–BUG-24. Không bổ sung tính năng, không commit/merge/push/release, không mở DB thư viện thật, không sửa Agent thật, không kết nối iCloud thật. 445 tracked file của checkout main được đối chiếu SHA-256 và không đổi; xem [scope-integrity.json](scope-integrity.json).

## Kiểm chứng

- Rust chạy song song mặc định: kết quả cập nhật và giới hạn kiểm chứng xem [đợt sửa hai lỗi còn lại](../antigravity-two-fixes/REPORT.md).
- Frontend: **90/90** test, gồm 12 regression mới: [frontend-final.log](frontend-final.log).
- TypeScript + Vite production build: đạt, [build-final.log](build-final.log).
- Rust production/all targets check: [cargo-check-final.log](cargo-check-final.log).
- Cache Marketplace: **3/3 lượt**, mỗi lượt 5 test chạy song song: [lượt 1](cache-parallel-1.log), [lượt 2](cache-parallel-2.log), [lượt 3](cache-parallel-3.log).
- Một phiên native QA, dùng app identifier riêng và storage guard: [quan sát UI](native-observations.md), [identity](native-identity.json), [build](native-build.log).
- Baseline có 8 regression đỏ được tái hiện trước sửa: [baseline-core-red.log](baseline-core-red.log). Các regression mới được giữ trong source để chạy lại.

Fixture hiệu năng revision có 200 revision và 20 tên package: một lần verify + checkpoint dùng 400 lần đọc revision, 200 parse. Khi công bố thêm một revision: 602 raw read revision (gồm read-back publication), 201 parse; đạt trần 3N+2 / N+1. Thay byte cùng kích thước và mtime vẫn bị chặn. Đây là kiểm thử I/O logic trên thư mục giả lập, không phải benchmark iCloud thật.

No-op sync có CAS hợp lệ: test cố tình làm ZIP remote không hợp lệ, vẫn sync không tải/upload package và không sinh revision mới; bỏ CAS thì ZIP hỏng bị từ chối. Giữ kiểm chứng bảo mật khi thực sự cần tải gói.

## Ma trận xử lý

| Lỗi | Vấn đề | Điều chỉnh | Bằng chứng |
|---|---|---|---|
| BUG-01 | trash và purged không hợp nhất | Purge thắng khi cả hai bản đã xóa, kể cả bản trash đã sửa nội dung; tuple purged/hash null/deleted_at nhất quán. Không gỡ Agent. | ag_01_trash_and_permanent_delete_converge_in_both_directions |
| BUG-02 | Bỏ qua placeholder iCloud | Nhận tên logic của placeholder hợp lệ ở resets/revisions/packages; yêu cầu tải URL logic và trả ICLOUD_WAITING; không coi dữ liệu chưa tải là đã xóa. | ag_02_placeholders_wait_then_resume_without_treating_history_as_empty |
| BUG-03 | 403 thường khóa quota | Chỉ cooldown khi có bằng chứng primary/secondary rate limit hoặc 429; đọc error body có giới hạn; giữ giới hạn concurrency. | ag_03_permission_denial_does_not_set_quota_cooldown; transport rate-limit tests |
| BUG-04 | Một Project root lỗi chặn ứng dụng | Loại riêng root thoát Project; DTO báo denied, scan báo lỗi theo root; các root độc lập vẫn dùng được. Không ghi DB khi chỉ đọc DTO. | ag_04_invalid_project_root_is_denied_without_blocking_valid_roots |
| BUG-05 | Journal treo sau thao tác lỗi | Validate trước journal unlink; scope guard xử lý đúng operation; rename thất bại trước mutation được đóng failed; rollback xác minh được đóng, trạng thái chưa chứng minh được giữ needs_review. | unlink_only_selected_alias_and_report_remaining_route (SQL fault injection); interrupted_swap_and_uninstall_restore_old_package (restart + in-process) |
| BUG-06 | Preview đọc qua symlink CAS | Mở bằng descriptor; kiểm tra identity CAS root; openat không theo prefix/hash/thư mục con/leaf symlink; chỉ đọc regular file từ FD đã kiểm tra. | ag_06_preview_rejects_leaf_and_parent_symlinks; ag_06_preview_rejects_symlinked_hash_prefix_package_and_cas_root |
| BUG-07 | Cache lỗi làm mất checkpoint | Preflight ngân sách của các page không được evict trước khi thay cache; yêu cầu quá lớn không làm mất repos/walks/page trước đó. | page_single_flight_and_metadata_limit_keep_last_valid_checkpoint + subtree_failure_resumes_without_refetching_verified_root; 3 lần chạy song song |
| BUG-08 | No-op tải/giải nén toàn bộ ZIP | Dùng CAS hợp lệ có sẵn; chỉ fetch ZIP khi thiếu/hỏng hoặc vừa upload cần xác minh. Thiếu CAS vẫn bắt buộc kiểm chứng ZIP remote. | ag_08_noop_sync_uses_verified_local_cas_without_reading_remote_zip |
| BUG-09 | Đổi inode gây UNIQUE và mất ownership | Lookup theo canonical_path; xác minh owner/hash; migrate physical key, consumers và nguồn trong cùng transaction; giữ adopted/unmanaged. | ag_09_recreated_inode_keeps_adopted_ownership_and_consumers; reinstall_missing_preserves_shared_consumers |
| BUG-10 | Khởi tạo dở làm kẹt DB | Schema và seed trong transaction; chỉ hoàn tất DB rỗng có cấu trúc v2 đã biết dưới lock; DB lạ/có dữ liệu không có version bị từ chối và giữ nguyên. | ag_10_failed_initialization_can_reopen_without_deleting_database; ag_10_unknown_or_nonempty_unversioned_database_is_preserved |
| BUG-11 | Đọc và parse lặp lịch sử | Metadata listing riêng; snapshot parsed theo một FolderClient/lượt sync; tái sử dụng remote_revs; checkpoint vẫn đọc byte và so hash, kiểm graph/receipt. Không giữ cache qua sync mới. | ag_11_two_hundred_revisions_parse_once_and_detect_same_size_tampering |
| BUG-12 | Restore mất revision/ngày và đếm purged | Snapshot thêm deleted_at; UUID có sẵn tăng max(revision cũ,snapshot)+1; UUID mới giữ revision hợp lệ/fallback 1; giữ created_at, đặt updated_at hiện tại, fallback ngày cho archive cũ; purged không đếm là restored. | ag_12_restore_preserves_dates_and_monotonic_revision; ag_12_legacy_merge_keeps_purged_tombstone_dates_and_does_not_count_it_as_restored; backup roundtrip |
| BUG-13 | Adopt lặp và nhóm đã xóa | Chặn candidate trùng; kiểm tra group active trong transaction; đánh dấu candidate đã dùng trong scan cache cùng commit; revalidate trước ghi. | ag_13_duplicate_scan_candidate_never_creates_two_owners; ag_13_replay_and_deleted_group_do_not_create_extra_owners; stale adoption tests |
| BUG-14 | Nhầm tên cá nhân thành protected | Phân loại namespace sau ranh giới Agent và trước personal skills; giữ explicit read-only, system root và OS permissions. Fixture protected cũ được đổi sang namespace Agent thực. | ag_14_personal_names_are_not_protected_roots; scanner protected tests |
| BUG-15 | Tên khôi phục quá 256 ký tự | Cắt theo Unicode char sau khi dành chỗ cho suffix; validate tên trước khi ghi. | ag_15_conflict_restore_limits_unicode_name |
| BUG-16 | Inspect/update từ chối tree truncated | Dùng fetch_full_tree hiện có với commit SHA đã pin; update dùng chung inspect. | ag_16_inspect_truncated_tree_uses_pinned_non_recursive_fallback; subtree resume test |
| BUG-17 | Scheduler không phát status cho lỗi thường | Phát sync-status-changed cho mọi lỗi; guard generation và store UUID trước emit. | cargo check --all-targets; kiểm tra nhánh scheduler + record_sync_error. Chưa giả lập event emitter trên native cho từng mã lỗi. |
| BUG-18 | Preview/apply khác nhau khi thiếu skill_uuid | Chuẩn hóa UUID owner vào request trước tính plan_id; apply dùng cùng request chuẩn hóa và vẫn kiểm owner/đích. | linked_management_requires_review_and_updates_one_target_preserving_consumers: None và explicit cùng plan_id, apply thành công |
| BUG-19 | Metadata/FTS/draft không nguyên tử | Transaction chung cho metadata và FTS; editor dùng metadata mới nhất trong transaction; chỉ xóa đúng nháp base_hash/text đã commit, kể cả no-op và giữ bản riêng. | ag_19_metadata_failure_rolls_back_skill_and_search_together; ag_19_unchanged_save_preserves_a_newer_recovery_draft; editor conflict/FTS tests |
| BUG-20 | Chuyển kho lọt Hermes và sai case | So containment theo component với quy tắc volume thực, gồm roots cấu hình và mặc định Hermes; bỏ substring matching. | ag_20_storage_rejects_configured_hermes_root_without_touching_it; storage move/rollback tests. Volume case-sensitive riêng chưa được mount để thử. |
| BUG-21 | Backup directory/migration TOCTOU/receipt | Đảm bảo backups dir an toàn; mở lại và đọc version sau storage lock; receipt v2 có pending/active/history, không tiêu thụ receipt v1 cũ, yêu cầu review mới; remap cả v1/v2 khi chuyển kho. | ag_21_missing_empty_backup_directory_is_recreated_safely; ag_21_second_migrator_rechecks_version_after_other_process_finishes; ag_21_legacy_receipt_requires_review_and_preserves_prior_archive; backup retry/move/tamper tests |
| BUG-22 | Ẩn bước map Project cho Agent đã cấu hình | cloudProjects dùng canInstallAgent và xác minh UUID target custom mapping; đồng nhất điều kiện với UI restore hiện có. | Frontend BUG-22 configured Agent test; state-bridge restore request tests |
| BUG-23 | Mất URL khi inspect lỗi | Giữ submittedUrl; khôi phục draft URL + lỗi; guard progress draft/workspace/root cho cả thành công và thất bại. | 4 frontend BUG-23 cases; native 404 giữ URL |
| BUG-24 | Escape/picker/Back sai trạng thái | Escape qua closeModal action để hủy token; đủ 9 picker có guard origin/workspace/root và catch; Back khi disconnected về Settings. | Frontend BUG-24 stale success/reject/workspace + active error + delayed connect resolve/reject + Back; native Escape/Back |

## Dữ liệu liên kết và giới hạn

DB integrity/foreign keys được kiểm tra trong các fixture nhạy cảm. Các test hiện có về install/update/uninstall, consumers dùng chung, import/export, FTS, draft, backup/restore, chuyển kho/rollback, reset/acknowledged revision và Marketplace pin commit tiếp tục được chạy. Sửa tombstone không gọi uninstall và không thay tệp Agent.

Ba test vốn `ignored` không tự bật: benchmark M1, benchmark reader release, và live GitHub contract. Không chạy benchmark rộng hoặc iCloud thật. Scheduler đã kiểm tra mã và compile, nhưng chưa xác minh native event emitter với từng lỗi. Quy tắc case-sensitive có truy vấn volume bằng Foundation; chưa thử trên một volume case-sensitive riêng.

Không có quyết định sản phẩm mới cần chốt. Receipt v1 đang dở phải mở lại bước đối chiếu theo thông báo hiện có; archive cũ và history được giữ lại. Để rollback code, bỏ các thay đổi tại worktree riêng; main chưa thay đổi.

## Cập nhật sau review BUG-14 / BUG-11

Đã sửa hai lỗi còn lại. Bằng chứng I/O toàn luồng, xử lý quyền metadata cũ, fence trạng thái và hồi quy mất quyền tạm thời nằm trong [báo cáo đợt bổ sung](../antigravity-two-fixes/REPORT.md). Fixture revision cũ ở báo cáo này chỉ đếm helper; số đọc/parse toàn luồng được đo lại trong đợt bổ sung.
