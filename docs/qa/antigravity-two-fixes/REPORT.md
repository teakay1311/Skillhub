# Hoàn tất hai lỗi sau review: BUG-14 và BUG-11

Worktree `codex/antigravity-v015-fixes`, base `61c02e19978f0e09244c796394d17ee968a0682a`. Đợt này chỉ sửa hai lỗi còn lại; giữ các thay đổi 24 nhóm lỗi có trước. Không thêm tính năng, schema, dependency; không commit/merge/push/phát hành. Main vẫn sạch. [Đối chiếu phạm vi](scope-integrity.json).

## Các phần đã sửa

| Lỗi | Điều chỉnh liên quan | Bằng chứng |
|---|---|---|
| BUG-14 | Phân loại namespace dùng chung tại Agent roots và guard đường dẫn. Giữ bảo vệ từ tổ tiên, dừng diễn giải sau `skills` cá nhân, nhận `.config/opencode` thay cho tên `opencode` bất kỳ. Quyền filesystem vẫn được kiểm tra trực tiếp, không dùng làm thay đổi namespace được lưu. | `two_fix_14_nested_agent_names_do_not_reset_source_namespace` |
| BUG-14, metadata cũ | Phát hiện root bị ảnh hưởng từ cache, policy, registry. Tận dụng pending/needs_rescan hiện có; ghi idempotent ở startup, projection chỉ đọc. Chặn sửa khi chưa xác minh; rescan thành công mới giải phóng đúng root. Hủy/thất bại không giải phóng. Nguồn bảo vệ còn sống luôn thắng. | `two_fix_14_old_permissions_require_rescan_preserving_links_and_grants` |
| BUG-11 | Upload check chỉ liệt kê metadata và đọc native upload flags, không gọi lịch sử JSON verification. Test chỉ giả lập native flag reader; chạy chung vòng xử lý production. Giữ API `all_uploaded()` cho công cụ xác minh; sync truyền thêm epoch kỳ vọng. | `two_fix_11_test_build_must_not_skip_upload_validation`; `two_fix_11_upload_true_false_error_never_reads_revision_payloads` |
| BUG-11, trạng thái | Sau upload I/O, đối chiếu descriptor/epoch, generation, storage root, workspace, active store, folder/bookmark và revision vừa commit; conditional SQL ngăn kết quả cũ ghi trạng thái/timestamp. Hủy do stale không ghi error hoặc phát sự kiện trạng thái từ wrapper/scheduler. Không rollback commit cục bộ hợp lệ. | `two_fix_11_stale_upload_completion_cannot_change_context_or_undo_commit`; `cargo check --all-targets`; kiểm tra tĩnh wrapper sự kiện |

Giữ UUID/owner, group, hash và số consumer trong fixture nâng cấp. Root không liên quan giữ nguyên physical key. Fixture hủy và failed outcome vẫn giữ pending; hai rescan liên tiếp không nhân đôi location. Nguồn cá nhân không có grant vẫn là `unmanaged`; nguồn plugin không được adopt. Các regression cũ về mất grant, shared alias, update/uninstall/backup và rollback đều đạt trong lượt kiểm tra cuối.

## Kiểm chứng

- Hai ca đỏ trước sửa: [BUG-14](red-14.log), [BUG-11](red-11.log).
- [Nhóm tập trung](targeted.log): 6/6; [nhóm cache/quét](completion.log): 39/39.
- [Lượt Rust cuối](rust-final.log): 239 test thư viện đạt; 3 test được ignore theo cấu hình có sẵn. Nhóm repair có một lần `Library busy` tại lease rollback (4/5); giữ log nguyên trạng, không sửa code công cụ. [Chạy lại riêng nhóm, vẫn song song mặc định](repair-retry.log): 5/5 đạt. Không khẳng định đã xử lý được tính không ổn định của khóa này. Chỉ skip lặp `ic5_maximum_raw_package_roundtrips_with_zip_overhead` (ZIP 100 MiB): ca này đã đạt ở lượt đầy đủ đầu (196,63 giây tổng lượt). Xem [log lượt đầu](rust-full.log) để phân biệt snapshot trước chỉnh quyền filesystem tạm thời.
- Lượt đầy đủ đầu phát hiện hồi quy cảnh báo quét khi root tạm mất quyền; [ca đỏ độc lập](partial-red.log). Đã sửa phân loại namespace và kiểm tra lại toàn bộ nhóm/suite như trên, không nới assertion hay bỏ test thất bại.
- [Benchmark reader release](reader-release.log): 429 Skill / 448 target / 2.109 binding, payload 1.823.890 byte, p95 **231,84 ms**, đạt ngưỡng 250 ms. [Trước tối ưu](reader-before-optimization.log): 268,21 ms; đã bỏ đọc lặp policy/registry, không nới ngưỡng.
- [Frontend](frontend.log): 90/90; [TypeScript + Vite production build](frontend-build.log): đạt; [Rust production/all targets](cargo-check.log): đạt.

### Đo I/O toàn luồng

Fixture thật ở thư mục QA: 200 revision, 20 ZIP/CAS hợp lệ; gọi `sync_now`, không chỉ helper. Counter đặt tại đọc/parse payload thực tế và tải ZIP, gồm readback publication. `all_uploaded` chạy cùng logic production (native flags được giả lập).

| Luồng | Đọc revision | Parse revision | Tải ZIP | Revision mới |
|---|---:|---:|---:|---:|
| Không thay đổi | 400 | 200 | 0 | 0 |
| Sửa một Skill rồi công bố | 602 | 201 | 1 (xác minh gói mới) | 1 |
| Riêng upload flags: true / false / error | 0 | 0 | 0 | 0 |

Bỏ duy nhất readback trùng ở caller: `write_immutable` vẫn so sánh từng byte sau ghi và checkpoint cuối vẫn xác minh toàn bộ revision. Không thay bằng chỉ mtime/size; regression tamper cùng kích thước/mtime vẫn chạy.

## Giới hạn kiểm chứng

Không chạy UI smoke mới, không thử tài khoản iCloud/Agent thật. Upload flags thực trên macOS được kiểm tra biên dịch; fixture chỉ giả lập API native đó. Sự kiện Tauri stale được kiểm tra nhánh code/biên dịch và service cancellation; chưa chạy giả lập event emitter native riêng. Không có lời khẳng định mọi chức năng đều đã được kiểm thử trên máy người dùng.

[SHA-256 source hiện tại](changed-source-sha256.json) gắn bằng chứng với các file đã sửa, gồm phần thay đổi trước đợt này.
