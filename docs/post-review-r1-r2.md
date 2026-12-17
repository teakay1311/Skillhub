# Triển khai hai lỗi sau review R1–R2 — 17/12/2026

Đã triển khai R1 và R2 trong phạm vi kế hoạch được duyệt. Hai regression chính thất bại trước sửa, đạt sau sửa. Bộ kiểm tra cuối đạt 139 test library Rust, 5 test bảo trì và 43 test frontend; một benchmark có sẵn được bỏ qua. Không áp dụng bảo trì lên kho thật.

## 1. Thay đổi và liên kết dữ liệu

| Phần | Điều chỉnh | Bảo toàn |
|---|---|---|
| R1 — `source_registry::reconcile_consumers` | Chỉ root hiện hành chưa quét/quét lỗi mới trì hoãn xác nhận consumer. Root lịch sử không giữ consumer hoạt động giả. Consumer alias đã xác minh không còn nguồn hợp lệ được gỡ đúng physical key/Agent/scope/project. | Tham chiếu bảo vệ lịch sử, owner/grant/hash của đích, consumer của scope/project khác, ý định cài lại từ nguồn trực tiếp. Nguồn trực tiếp đã mất quyền theo dõi hoặc lịch sử không rõ giữ consumer unknown. |
| R2 — `scan_cache::prepare_scan` | Phân loại nguyên nhân unknown từ trạng thái trước run, trước khi lỗi mới xuất hiện; chụp tập root với quyền chỉ đọc và epoch. | Pending chặn cache không hợp lệ và dirty warning theo root vẫn độc lập; không chặn nhập B đã xác minh. |
| R2 — `scan_cache::finish_scan` | Chỉ xác nhận cảnh báo sticky khi run không hủy/lỗi, có phạm vi kiểm chứng, mọi root hiện hành được xác nhận, snapshot cấu hình còn khớp và epoch không đổi. | Run cũ, run rỗng, cấu hình đổi và cảnh báo mới không bị xác nhận thay. |
| Watcher và bảo trì | Cùng gọi một helper ghi sticky flag, aggregate flag và epoch trong một SQL statement nguyên tử. | Không đổi phạm vi watch, debounce, callback UI hay tự chạy thao tác bảo trì. |
| Rollback bảo trì | Phục hồi sticky/epoch cùng requirements và aggregate flag từ snapshot. | Khóa trước đó không tồn tại được phục hồi đúng; fingerprint mới hơn vẫn chặn rollback. |

Luồng dữ liệu vẫn là cấu hình root → registry → consumer → installations/thư viện/bộ đếm/profile. Các reader và frontend không cần sửa thêm trong phiên này. Registry, consumer và policy tiếp tục commit cùng transaction kết quả quét; checkpoint được chuẩn bị cùng bản ghi run trong transaction ngắn trước khi đọc filesystem.

Chỉ bổ sung metadata kỹ thuật `scan_rescan_epoch_v1` trong `app_meta` và `rescan_checkpoint` trong scope run, không đổi schema bảng, IPC, DTO, UI hoặc dependency. Helper Rust được nối qua lớp scanner hiện có để công cụ bảo trì ngoài crate dùng chung; không thêm command sản phẩm.

## 2. Tái hiện trước/sau

[red.log](qa/post-review-r1-r2/red.log) ghi hai regression mới cùng thất bại trên snapshot trước sửa. [before-after.json](qa/post-review-r1-r2/before-after.json) đối chiếu với probe review trước; SHA-256 của toàn bộ baseline đầu phiên khớp baseline vòng review đó.

| Bằng chứng | Trước sửa | Sau sửa |
|---|---|---|
| Gỡ root phụ B khi root chính còn alias, sau đó xóa alias và quét B | B count=1; thư viện/profile chứa A+B. | B count=0; installations, thư viện và profile chỉ còn A. |
| Cờ unknown → PermissionDenied A → khôi phục quyền → quét riêng A | Capability false, needs_rescan=0. | Capability true, needs_rescan=1; pending/dirty đã hết nhưng nguyên nhân toàn cục vẫn được giữ. |
| Ba ca F-01–F-03 gốc | Đã được sửa ở phiên trước. | Probe chạy mới tiếp tục đạt: retarget chặn update/gỡ C; xóa alias đơn giản chỉ còn A; B không xóa dirty warning A. |

Probe gọi API dịch vụ thật trên 7 fixture QA mới, tái sử dụng nguồn của vòng review và thêm assertion cho kết quả đúng. Đây không phải một vòng review độc lập mới. Nguồn tại [probe/src/main.rs](qa/post-review-r1-r2/probe/src/main.rs), log tại [probe.log](qa/post-review-r1-r2/probe.log), dữ liệu đầy đủ tại [reproductions.json](qa/post-review-r1-r2/reproductions.json).

[database-proof.json](qa/post-review-r1-r2/database-proof.json) ghi metadata và consumer từ SQLite mở read-only sau probe. Cả 7 fixture có integrity `ok`, không có vi phạm khóa ngoại.

## 3. Regression và tiêu chí nghiệm thu

Bảy test mới `postreview_*` trong `completion_tests.rs` kiểm tra:

1. Chuỗi R1 chính với alias lịch sử đã mất hoặc vẫn còn; nhánh còn alias lịch sử vẫn chặn gỡ đích nhưng không giữ B đang cài.
2. Global và hai Project dùng chung đích: đối soát Global không xóa nhầm Project; Project chưa quét giữ disabled/shadowed; root hiện hành lỗi không bị xóa consumer trước khi quét thành công.
3. Nguồn trực tiếp đã gỡ và consumer legacy thiếu provenance giữ owner/hash/file cùng ý định phục hồi, nhưng không xuất hiện đang cài hoặc trong profile.
4. R2 chính giữ unknown qua lỗi A rồi phục hồi riêng A, vẫn cho nhập B; legacy không epoch, sticky legacy, sự kiện mới, thêm/bớt root, hủy và run về trễ đều được kiểm chứng. Run rỗng hoặc thiếu checkpoint không được xóa cảnh báo toàn cục.
5. Gây lỗi tại câu SQL ghi epoch xác nhận cả ba metadata rollback nguyên tử. Test transaction failure hiện có được mở rộng bằng root lịch sử của R1, giữ nguyên assertion đối chiếu registry/consumer/physical/meta/observations trước và sau lỗi.

Các tình huống giữa lúc quét dùng hook một lần chỉ biên dịch với `cfg(test)`, không dùng sleep để đoán lịch. Watcher được kiểm chứng qua đúng helper ghi trạng thái dùng trong callback; không tuyên bố đã kiểm thử mọi tình huống phát sự kiện OS thực tế.

Test bảo trì mới chạy ba trạng thái trước apply: không có sticky/epoch, sticky legacy thiếu epoch, và sticky có epoch. Mỗi trạng thái đã có cả pending lẫn dirty. Apply tạo epoch mới; rollback khớp chính xác fingerprint và giá trị/độ tồn tại metadata trước sửa. Reapply rồi quét riêng A vẫn giữ nguyên nhân bảo trì; rollback receipt cũ bị từ chối vì đã có dữ liệu mới.

## 4. Kết quả chạy cuối

| Kiểm tra | Kết quả | Bằng chứng |
|---|---|---|
| `cargo test --manifest-path src-tauri/Cargo.toml --all-targets --locked --offline` | Library **139 passed, 0 failed, 1 ignored**; repair example **5 passed**. Ignored là `bench_m1` có sẵn. | [rust-all.log](qa/post-review-r1-r2/rust-all.log) |
| `pnpm test` | **43/43**. | [frontend.log](qa/post-review-r1-r2/frontend.log) |
| `pnpm typecheck` | Exit 0. | [typecheck.log](qa/post-review-r1-r2/typecheck.log) |
| `pnpm build` | Exit 0. | [build.log](qa/post-review-r1-r2/build.log) |
| Probe review dùng bản sửa | Assertion cho hai lỗi mới và các ca gốc đều đạt; 7 fixture integrity ok, không lỗi khóa ngoại. | [probe.log](qa/post-review-r1-r2/probe.log) |
| `git --no-pager diff --check` | Exit 0. | [diff-check.log](qa/post-review-r1-r2/diff-check.log) |
| Phạm vi thay đổi | Đối chiếu 339 file baseline; chỉ các file được liệt kê cho R1–R2 và tài liệu/bằng chứng liên quan thay đổi. | [scope-integrity.json](qa/post-review-r1-r2/scope-integrity.json) |

Không bỏ test, nới assertion hay sửa tính năng ngoài hai lỗi để làm xanh bộ kiểm tra. Hai regression mới trước sửa giữ nguyên điều kiện nghiệm thu sau sửa. Các thay đổi có sẵn của người dùng, báo cáo cũ và `firepit-log.txt` được giữ nguyên.

## 5. Giới hạn và vận hành

Không sửa dữ liệu người dùng, profile cloud lịch sử, commit, release hoặc đóng gói installer. Consumer sai hiện có được đối soát ở lần quét đúng phạm vi; dữ liệu cũ thiếu epoch vẫn đọc được. Không suy đoán phục hồi một nguyên nhân unknown đã mất hết dấu vết.

Chưa chạy smoke UI native hoặc thiết bị thật. Test frontend dùng component/state/parity hiện có; cloud trong suite dùng mock localhost. Kết quả chứng minh các ca và luồng đã liệt kê, không bảo đảm mọi thiết bị/dịch vụ cloud thật đã được kiểm chứng.

Snapshot đầu phiên ở `/private/tmp/skillhub-fixes-r1-r2-20261217/before`. Khi cần hoàn tác code, chỉ áp dụng ngược diff của phiên này; không reset workspace và không phục hồi database cũ đè dữ liệu mới.
