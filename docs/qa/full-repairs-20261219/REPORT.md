# Kết quả triển khai sửa lỗi Skill Hub

Phạm vi đã duyệt: 15 lỗi chính (AG-01…AG-12, GH-R1…GH-R3) và xác minh 10 LOW. Đã triển khai sửa 15 lỗi chính, sửa thêm 7 LOW có căn cứ; 3 LOW không thay đổi sản phẩm sau xác minh. Đây là kết quả triển khai và tự kiểm tra, không phải một vòng review độc lập mới hay bảo đảm ứng dụng không còn lỗi.

## 1. Nguồn và ranh giới

- Nhánh: `codex/github-connection-refresh`; worktree: `/private/tmp/skillhub-github-connection-refresh`; HEAD nền: `18e2f1e69872782c64e7d5273247141184971b03`.
- Giữ snapshot delta OAuth có sẵn trước sửa: `/private/tmp/skillhub-before-full-repairs-20261219.tar.gz`. `before-source-manifest.json` ghi 732 file; `after-source-manifest.json` ghi 737 file. `repair-only.patch` tách riêng 33 file sửa trong đợt này, gồm 5 file mới dùng cho QA/regression.
- Main được đối chiếu lại 722 file nền: **không file nào đổi/mất** (`source-verification.json`). Chỉ sao chép hồ sơ QA về thư mục dự án chính.
- Không commit, merge, push, phát hành DMG, thay app đang cài, triển khai Worker, đăng nhập GitHub lại, sửa Library/Agent/iCloud thật hoặc tự chạy bảo trì dữ liệu thật.

## 2. Ma trận lỗi chính

Đường dẫn source dưới đây tính từ worktree triển khai. Tên test là định danh để tìm trong log/source; không đồng nghĩa đã thực hiện thao tác đó trên dữ liệu thật.

| ID | Điều chỉnh và phần liên quan | Bằng chứng |
|---|---|---|
| AG-01 | Marketplace replace và scanner replace cập nhật `skills.slug` cùng package/source/revision/FTS; giữ UUID, override, group và bản cài Agent. Bổ sung sửa slug vào công cụ bảo trì có plan/backup/rollback, không tự chạy. | `repair_ag01_replace_renamed_package_preserves_identity_and_backup_restore`, `repair_ag01_scanner_rename_keeps_uuid_and_updates_slug_for_backup`; maintenance `repair_ag01_slug_plan_is_verified_atomic_and_reversible_without_touching_package`. |
| AG-02 | `marketplace::download_checked` kiểm tra nhóm còn active ngay trong transaction insert. Nhóm đã xóa trả validation, không tạo Skill mồ côi. Replace giữ nhóm hiện hữu. | `repair_ag02_deleted_group_is_validation_and_does_not_publish`; nguồn cũ đỏ trong `baseline-red.log`, nguồn mới xanh trong `backend-final.log`. |
| AG-03 | Replace do trùng slug cũng tạo backup đã xác minh. Pin UUID/hash/revision trước backup, đối chiếu lại trước commit để không ghi nhầm đích khi dữ liệu đổi. | `repair_ag03_slug_collision_replace_has_verified_backup`; test backup/restore và các regression backup hiện có cùng qua. |
| AG-04 | Watcher gom event có giới hạn, worker đợi dataset read guard; ghi rescan epoch trước phát callback. Sau swap chỉ yêu cầu rescan không kèm đường dẫn root cũ. Không chặn notify callback chờ dataset. | `repair_ag04_event_waits_for_dataset_and_never_publishes_old_paths_after_swap`; `backend-final.log`. |
| AG-05 | `canonicalize_best_effort` giữ `..` chưa thể phân giải; containment và source policy từ chối đường dẫn chưa xác minh. Guard registry đặt tại hàm dùng chung, phủ cả projection/contextual caller. Đường dẫn có thật vẫn dùng canonical semantics của filesystem. | `repair_ag05_unresolved_parent_is_denied_without_changing_existing_symlink_semantics`; nguồn cũ đỏ thật trong `path-baseline-red.log`; `path-shared-final.log` và bộ backend cuối xanh. |
| AG-06 | `sync_restore_conflict_backup` kiểm tra CAS/hash/validation/sensitive trước restore; package metadata, Skill, override và FTS trong một transaction. Giữ UUID mới của restore và group fallback hiện có. | `repair_ag06_conflict_restore_rebuilds_missing_package_metadata_and_rolls_back_partial_sql`; tiêm lỗi SQL kiểm tra không để bản ghi nửa vời. |
| GH-R1 | Rotation sở hữu task riêng, sống tiếp khi caller dataset bị hủy; mutex hiện có serialize/recheck. Không dùng lại refresh cũ sau kết quả mơ hồ; generation chặn lưu phiên sau logout. | `cancelled_rotation_must_not_retry_old_refresh`: server giả nhận đúng một refresh; caller mới dùng kết quả đã rotate. Probe chạy subprocess riêng. |
| GH-R2 | Giữ `GITHUB_RECONNECT` qua refresh catalogue; phát event trạng thái sau invalidation; readback UI khi CANCELLED cùng workspace; UI bỏ status generation cũ. | `revoked_session_must_surface_reconnect_not_silent_cancel`, `tests/review-auth-invalidation.test.ts`, các test connection/catalogue hiện có. |
| GH-R3 | Kiểm lại auth lease sau khi chờ toàn bộ semaphore, sát bước dispatch và mỗi retry. Không chuyển auth probe vào trong permit để tránh deadlock refresh. | `queued_request_must_not_send_after_disconnect`: server giả không nhận request đang xếp hàng sau ngắt phiên; không gửi bearer cũ. |
| AG-07 | Reset Marketplace thoát Discovery rỗng và xóa query/session/progress/selection; giữ catalogue đã lưu và Library. | `AG07 reset exits empty discovery and keeps the cached catalog and Library`. |
| AG-08 | Modal Agent edit chỉ khóa đổi Global root khi có bản cài managed/adopted Global; Project/unmanaged không bị chặn nhầm. Backend vẫn kiểm tra quyền và trạng thái mới nhất. | `AG08 Global root edit permits Project/unmanaged but blocks managed Global`; các regression Agent/project/backend hiện có. |
| AG-09 | Escape/Cmd+K dùng state hiện thời; discard lưu owner workspace/root/Skill/nội dung khi xin xác nhận. Callback cũ không đóng editor mới sau readback/swap. | `AG09/10 a readback replacing AppState preserves the same discard owner, not a newer editor`; test shortcut/editor hiện có và đối chiếu caller trong AppContext. |
| AG-10 | Chờ native discard thành công mới xóa editor và điều hướng; thất bại giữ draft/recovery, thông báo và cho retry; chặn double-submit. IPC kiểm workspace dưới dataset guard. Bỏ native discard gọi trùng ở SkillEditorView. | `AG10 failed discard retains editor and recovery ownership; retry advances only once`; kiểm tra reject/retry và owner trong deferred IPC. Native nhập dirty text không kiểm chứng được, xem mục 5. |
| AG-11 | Wizard cloud kiểm tra owner/token/workspace sau readback; completion cũ không mở lại `cloudFirst` hoặc sửa busy của lượt mới. Đóng wizard không tự hủy kết nối đã commit. | `AG11 closing connect during readback does not reopen cloudFirst`; source giữ metadata connection hiện có. Không kết nối iCloud thật trong đợt này. |
| AG-12 | `runBackend` chống trùng theo action/resource ở Settings, repo, Trash và backup. Các dòng độc lập chạy được; cùng resource báo đang xử lý; completion/error muộn không đóng modal mới. Giữ backend dataset/publication lock. | 3 test `AG12`: independent rows/duplicate resource, late failure, và independent row không mở khóa modal đang chạy. |

## 3. Xác minh LOW

| ID | Kết luận | Điều chỉnh/căn cứ |
|---|---|---|
| LOW-01 | Đã sửa | Import inspect lấy snapshot active/trash một lần, truyền cho các classifier; giữ kiểm tra freshness lúc commit. Bỏ truy vấn lặp theo từng candidate, không tuyên bố số đo tăng tốc chưa benchmark. Regression import đầy đủ qua. |
| LOW-02 | Đã sửa | Đọc standalone Markdown có giới hạn 1 MiB + 1 byte; quá cỡ tạo candidate invalid mà không staging cả body. `repair_low02_oversized_standalone_is_invalid_without_staging_its_body` qua. |
| LOW-03 | Không thay đổi | Dataset guard qua download hiện bảo vệ publication và cancellation; đơn giản bỏ guard có thể làm hỏng dữ liệu. Migration bận là hành vi khóa hiện có. Chưa có bằng chứng cần đổi contract; không claim đã đo latency thực tế. Network vẫn có timeout. |
| LOW-04 | Đã sửa | Kiểm tra overlap sync store bằng filesystem dev/inode ở ancestor, phủ alias khác hoa/thường và child chưa tồn tại. Không lowercase toàn hệ thống. `repair_low04_case_alias_and_missing_child_cannot_overlap_active_sync_store` qua. |
| LOW-05 | Đã sửa fixture | Fixture n3 dùng lại retry_storage_busy chỉ trong test cho migration thành công; không đổi retry production. Test n3 và bộ backend cuối qua. |
| LOW-06 | Đã sửa | Agent discovery báo lỗi qua notification hiện có, không catch im lặng. Test `LOW06 reports discovery failure using the existing notification flow` qua. |
| LOW-07 | Đã sửa | Preview file kiểm request epoch + workspace/root/Skill khi success/error; bỏ response cũ khi đổi Skill. Test `LOW07 ignores an old file preview after selecting a different skill` qua. |
| LOW-08 | Đã sửa | UI coi `NOASSERTION` cần review giống backend; giữ confirmation/risk gate. Test `LOW08 NOASSERTION preserves the update review gate in the UI` qua. |
| LOW-09 | Không cần sửa logic | Banner cũ không ngăn gửi lại form đã sửa; test `LOW09 validation text does not block resubmitting corrected existing form data` xác nhận. Giữ validation lúc submit hiện có, không thêm UX ngoài phạm vi. |
| LOW-10 | Chưa có lỗi tái hiện cần sửa | Sidebar có hành vi overlay ở viewport hẹp và dock/collapse ở viewport rộng theo breakpoint849. Source/parity không chứng minh thao tác thiết yếu bị mất; không redesign. Không tuyên bố đã thử mọi kích thước màn hình. |

## 4. Kiểm thử và bằng chứng trước/sau

| Kiểm tra | Kết quả | Hồ sơ |
|---|---|---|
| Frontend | **108 passed, 12 files** | `frontend-final.log` |
| Backend cuối, sau guard dùng chung AG-05 | **281 passed, 4 ignored, 2 filtered, 0 failed** | `backend-final.log` |
| Công cụ bảo trì | **6/6 passed**, chạy serial | `maintenance-tests-serial.log` |
| Frontend production build | Passed | `build-final.log` |
| Cargo check mọi target | Passed | `check-final.log` |
| Native debug QA bundle | Passed, arm64, ad-hoc QA app | `native-build-final.log`, `artifact-verification.json` |
| Whitespace/diff | `git diff --check` qua | `source-verification.json` và manifest/patch |
| Domain native QA | 9 bảng dữ liệu có cùng hash trước/sau; integrity_check=ok, FK=0 | `native-domain-before.json`, `native-domain-after.json` |

`baseline-red.log` dùng bản nguồn snapshot trước sửa, chỉ thêm test: 5 failure xác nhận AG-01 Marketplace/scanner, AG-02, AG-03, AG-06. AG-05 dùng `path-baseline-red.log` riêng sau khi sửa fixture `/var` alias: test chạy thật và fail trên nguồn cũ. Không gộp các lỗi setup/fixture ban đầu thành bằng chứng lỗi sản phẩm.

Maintenance chạy song song lần đầu có 1 lỗi flock “Library busy”; cùng bộ 6 test chạy serial đều qua. Không nới khóa production để làm xanh fixture. Các log ban đầu vẫn được giữ để có thể kiểm tra.

Lần build native cuối thử trong sandbox bị FSEvents từ chối trước compile (`native-build-sandbox-failure.log`). Cùng lệnh build QA được chạy lại với quyền OS phù hợp và thành công; không thay source để né lỗi môi trường.

Bundle QA cuối cần ký ad-hoc lại sau bundling: kiểm tra đầu báo resource signature không khớp; đã ký đúng app QA rồi `codesign --verify --deep --strict` qua (`native-sign-final.log`, `artifact-verification.json`). Đây không phải ký Developer ID/notarization hoặc build DMG phát hành.

Các lệnh tái chạy chính tại worktree: `npm test -- --run`, `npm run build`; trong `src-tauri`: `cargo test --locked --lib -- --skip ic4_tilde_and_inverse_overlap_are_rejected --skip ic5_maximum_raw_package_roundtrips_with_zip_overhead`, `cargo test --locked --example repair_local_data -- --test-threads=1`, `cargo check --locked --all-targets`. Backend probes dùng loopback localhost, cần quyền môi trường tương ứng. Native dùng cấu hình `native-qa-config.json`, không dùng cấu hình phát hành.

Hai test backend không chạy trong bộ cuối: `ic4_tilde_and_inverse_overlap_are_rejected` (Home-sensitive) và `ic5_maximum_raw_package_roundtrips_with_zip_overhead` (gói rất lớn). Bốn test ignored theo cấu hình sẵn có không được tính là đã chạy. Có thể xem tên đầy đủ trong `backend-final.log`. Không có kiểm thử live GitHub/iCloud hay benchmark tổng thể trong vòng này.

## 5. Một lượt native QA, có giới hạn rõ ràng

App riêng `Skillhub Repairs QA`, identifier `com.skillhub.system-consistency.qa.repairs20261219`, Library tạm `/private/tmp/Skillhub-QA-system-repairs-20261219-a/library`. Agent roots đều chuyển vào QA; watcher tắt, 4 repo tắt, không có sync store, không dùng đăng nhập thật. Seeder là example QA có ràng buộc root mới và tên QA, không phải tính năng mới trong sản phẩm.

Quan sát native thành công: Library hiện đúng 2 Skill; mở detail/SKILL.md/editor và quay lại; Settings có kết nối GitHub tùy chọn. Evidence có PID/window/executable hash trong `native-evidence.json`. Tiến trình chuẩn qua Launch Services là PID57397/window7074; PID53926 chỉ là lần chuẩn bị đã đóng, không dùng để chứng minh smoke chính.

Giới hạn: AXValue setter đổi trường accessibility nhưng không phát React input như gõ thật; DB draft vẫn dirty=0, chuỗi thử không lưu. Vì vậy **không ghi nhận native dirty-discard thành công**; nhánh reject/retry/owner được chứng minh bằng test deferred IPC. Capture Marketplace sau đó bị provider từ chối với `ambiguous-window`; đã dừng thao tác thay vì dùng capture toàn màn hình. Không có bằng chứng native Marketplace từ lượt này.

Sau smoke, 9 bảng domain giữ nguyên số dòng và SHA-256, integrity_check=ok, FK=0; có một journal sạch dirty=0 do mở editor (recovery bỏ qua). Đã dừng đúng executable QA sau khi kiểm tra proc_pidpath; không đóng app người dùng (`native-cleanup.json`).

Lần rà cuối chuyển guard AG-05 vào hàm registry dùng chung và thêm assertion projection/contextual. Sau đó backend281, cargo check và bundle được build lại; không lặp smoke. `artifact-verification.json` phân biệt hash binary đã smoke với binary cuối. Native smoke chỉ là bổ trợ; không thay bằng chứng end-to-end mọi luồng hoặc kiểm tra Keychain thật.

## 6. Dữ liệu cũ và bàn giao

`repair_local_data` đã hỗ trợ audit/plan/apply/rollback sửa slug dựa trên CAS đã xác minh, pin hash/revision và snapshot; rollback kiểm tra dữ liệu chưa đổi. Không đổi package/CAS để che metadata lệch. Fixture kiểm tra apply lặp, stale plan, lỗi SQL, backup/rollback và dữ liệu mới hơn đều qua. **Chưa audit hay apply lên Library thật của anh.**

Nguồn triển khai vẫn chưa commit tại worktree nêu trên. Source OAuth trước đợt sửa được giữ trong snapshot; patch riêng cho phép review phần sửa mới mà không trộn nhầm phạm vi. Không thay cấu hình public/private repo, quyền GitHub, dịch vụ token, cơ chế cài Agent hoặc chính sách tombstone ngoài các sửa đã duyệt.

Tình trạng bàn giao: code trong phạm vi đã triển khai, kiểm thử tự động đạt; native đã kiểm tra giới hạn như mục 5. Cần giữ các giới hạn này khi review/phát hành, không suy từ tổng test xanh rằng mọi tính năng thật đã được nghiệm thu trên máy người dùng.
