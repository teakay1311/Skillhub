# Triển khai F-01–F-03 — 17/12/2026

Đã sửa ba lỗi của vòng review kế tiếp R-01–R-03 trong phạm vi kế hoạch được duyệt. Kiểm chứng bằng dữ liệu QA tách biệt; không chạy sửa dữ liệu trên kho thật, không thêm tính năng sản phẩm, IPC, dependency hay migration schema.

## 1. Thay đổi và liên kết dữ liệu

| Lỗi | Điều chỉnh | Phần liên quan được giữ nhất quán |
|---|---|---|
| F-01: alias B đổi từ A sang C nhưng cập nhật/gỡ C vẫn được phép | Registry riêng `source_entries_v1:<RootIdentity>` lưu định danh root/entry, kiểm tra lại đích alias bằng metadata tại preflight. Physical key chỉ là hint, không làm định danh nguồn. Thông báo bỏ qua nêu nguồn/root cần kiểm tra. | Giữ nguồn qua gỡ A, xóa cấu hình B, đổi inode/physical key và dọn orphan. Grant managed/adopted vẫn ở policy riêng; registry không cấp quyền đọc/ghi. Metadata hỏng chỉ chặn mục liên quan, quét thành công đúng root mới xây lại. |
| F-02: alias đã mất nhưng B vẫn xuất hiện đang cài | Trong transaction quét, đối soát registry và consumer theo root đã hoàn tất. Chỉ bỏ consumer alias khi xác minh không còn binding/root/scope tương ứng. Legacy không đủ bằng chứng dùng `availability=unknown`. | Giữ root lỗi/chưa quét và ý định cài lại của bản cài trực tiếp bị thiếu. Alias mất không ghi đè presence/hash/integrity của đích ngoài root. Installations, bộ đếm Agent, thư viện thường/tìm kiếm và device profile cùng xử lý `unknown`; `disabled`/`shadowed` giữ hành vi cũ. |
| F-03: quét B xóa cảnh báo lỗi A | Tách `dirty_roots` cảnh báo lỗi đọc/hủy khỏi `pending` chặn cache không hợp lệ. Lưu requested/successful/failed/cancelled cho từng run và replay lịch sử cũ để phục hồi cảnh báo đã mất. | Thành công ở B không xác nhận A; B đã xác minh vẫn nhập được. Hủy rollback observations rồi lưu cảnh báo riêng trong transaction ngắn. Watcher vẫn có cờ riêng. |

Registry, consumer, policy, requirements và kết quả run hoàn tất commit cùng transaction. Kết quả cũ bị chặn theo thứ tự `(started_at,rowid)` của run được tham chiếu bằng UUID; không lưu rowid làm định danh bền vững. `last_scan_at` commit cùng kết quả và không lùi thời gian. Công cụ bảo trì phục hồi cả registry nếu apply đã khởi tạo nó; fingerprint mới hơn vẫn chặn rollback.

Các file triển khai chính: `source_registry.rs`, `source_policy.rs`, `scan_cache.rs`, `scanner.rs`; các reader/lifecycle trong `agents.rs`, `installer.rs`, `library.rs`, `cloud_restore.rs`; rollback tại `examples/repair_local_data.rs`. Không thay frontend trong phiên triển khai này.

## 2. Bằng chứng tái hiện trước/sau

Ba regression đầu tiên được thêm trước khi sửa và đều thất bại: [red-tests.log](qa/followup-f01-f03/red-tests.log). Sau sửa, các regression mới đều đạt trong bộ Rust cuối.

Chạy lại chương trình tái hiện từ vòng review trước trên dữ liệu QA mới, bổ sung assertion để dừng nếu lỗi còn tồn tại. Đây là tái sử dụng probe của vòng trước, không phải một vòng review độc lập mới. Dữ liệu đầy đủ: [reproductions.json](qa/followup-f01-f03/reproductions.json), tóm tắt: [summary.json](qa/followup-f01-f03/summary.json), nguồn probe: [main.rs](qa/followup-f01-f03/probe/main.rs).

| Kiểm chứng | Kết quả sau sửa |
|---|---|
| B/alias đổi A → C, không quét lại rồi cập nhật C | `ok_count=0`, `skipped_count=1`; không thay bytes/inode, không tạo backup/journal. |
| Cùng tình huống rồi gỡ C | `ok_count=0`, `skipped_count=1`; C còn tồn tại, alias vẫn phân giải được. |
| Xóa alias B rồi quét A+B hoặc chỉ B | Installations, library installed_agents và device profile chỉ còn A; physical target A vẫn present/adopted/ok. |
| A PermissionDenied, sau đó B quét thành công | A vẫn thực sự không đọc được; cảnh báo vẫn bật; `pending=[]`, `dirty_roots=[A]`. |
| Kiểm tra SQLite của 5 fixture probe | Mỗi fixture có `integrity_check=ok`, `foreign_key_check=0`. |

## 3. Hồi quy tập trung và kết quả cuối

11 test `followup_*` trong `completion_tests.rs` kiểm tra:

1. Retarget chặn update/uninstall; registry còn hiệu lực sau gỡ đích cũ và xóa Agent alias; metadata hỏng chỉ ảnh hưởng mục liên quan và rescan phục hồi được.
2. Xóa alias qua quét đầy đủ/một phần; nhiều binding còn một; bỏ root chuyển consumer sang unknown; library thường/tìm kiếm, Agent count và device profile nhất quán; disabled/shadowed vẫn được giữ.
3. Bản cài trực tiếp missing vẫn liên kết đúng Skill và cài lại được; alias-only scan không làm mất hash đã xác minh.
4. Lỗi A không bị B xóa; hủy giữ nguyên dữ liệu; phục hồi cảnh báo legacy từng bị mất; lỗi thư mục con không bị bỏ sót; run cũ không thay registry mới hoặc xóa cảnh báo mới.
5. TEMP TRIGGER gây lỗi lúc xóa consumer: physical_installations, consumers, app_meta và observations trở về nguyên trạng trước transaction. Bỏ trigger rồi quét lại thành công.

Test bảo trì hiện có được mở rộng để mô phỏng dữ liệu legacy chưa có registry, xác nhận apply khởi tạo registry và rollback khôi phục đúng fingerprint ban đầu.

| Lệnh | Kết quả | Log |
|---|---|---|
| `cargo test --manifest-path src-tauri/Cargo.toml --all-targets --locked --offline` | **132 passed, 0 failed, 1 ignored** ở library; **4/4** ở repair example. Ignored là benchmark `bench_m1` đã có. | [rust-all-final.log](qa/followup-f01-f03/rust-all-final.log) |
| `pnpm test` | **43/43**, gồm state bridge, domain và React parity hiện có. | [frontend.log](qa/followup-f01-f03/frontend.log) |
| `pnpm typecheck` | Đạt. | [typecheck.log](qa/followup-f01-f03/typecheck.log) |
| `pnpm build` | Đạt. | [build.log](qa/followup-f01-f03/build.log) |
| Probe tái hiện từ vòng review trước | Tất cả assertion đạt. | [probe.log](qa/followup-f01-f03/probe.log) |
| `git --no-pager diff --check` | Đạt. | [diff-check.log](qa/followup-f01-f03/diff-check.log) |

Một assertion cũ trong `completion_symlink_aliases_cache_revoke_and_inspection_boundary` từng kỳ vọng xóa alias sẽ đổi đích ngoài root thành unknown. Đã sửa kỳ vọng thành present theo F-02, vẫn giữ các assertion chống đọc nội dung ngoài quyền và kiểm tra đích còn tồn tại. Log cuối ở trên chạy sau thay đổi này.

## 4. Phạm vi và giới hạn

Snapshot đầu phiên gồm 324 file không bị ignore tại `/private/tmp/skillhub-fixes-f01-f03-20261217/before`; đối chiếu SHA-256 trong [scope-integrity.json](qa/followup-f01-f03/scope-integrity.json). Thay đổi có sẵn của người dùng, báo cáo các vòng trước và `firepit-log.txt` được giữ nguyên. Không commit, release hoặc đóng gói installer.

Không chạy thêm smoke UI native trên ứng dụng thật. Bằng chứng UI là bộ test frontend hiện có; các kiểm tra cloud trong Rust dùng mock cục bộ, không chứng minh dịch vụ cloud thật. Không có thay đổi dữ liệu nào được áp dụng lên thư viện hay thư mục Agent thật. Không tuyên bố mọi tính năng trên mọi thiết bị đã được kiểm chứng.
