# R1/R2 context completion — bằng chứng triển khai

## Kết quả và phạm vi

Đã triển khai hai nhóm residual Medium của review cuối: R1 thống nhất quyền theo context nguồn; R2 giới hạn internal upload flags theo checkpoint đã xác minh. Thực hiện trong worktree `codex/antigravity-v015-fixes`, trên các thay đổi chưa commit sẵn có; không ghi đè công việc trước. Không commit/merge/push/release, không chạm dữ liệu Library/Agent/iCloud thực của người dùng, không smoke UI.

Kế hoạch duyệt: [Sửa nhất quán quyền nguồn và xác nhận upload](https://chatgpt.com/space/page_9f650afd8bb88191b889c9f157c80336).

## R1 — nguyên nhân và thay đổi

Caller dùng `is_protected_path` phân loại lại payload đã có root context, khiến category Hermes custom chứa `.claude/plugins` bị bảo vệ nhầm. Agent readiness đồng thời không dùng quyết định bảo vệ của declared root. Frontend coi Global readiness là điều kiện cho cả Project, làm rơi lựa chọn hợp lệ.

1. Tách live system/OS guard khỏi namespace; dùng ContextIndex thuần để giữ quyết định của root, kể cả root category kế thừa và context độc lập bảo vệ cùng đích. Scanner, projection, policy, registry, linked preview và installer dùng cùng nguồn quyết định; grant, alias, unresolved và pending vẫn được kiểm tra riêng.
2. Dữ liệu lịch sử chỉ được nhận diện category khi có Hermes categorized, cache v2 hợp lệ, parent thành công cùng identity, quan hệ chứa nhất quán và binding còn sống. Không có bằng chứng/không có Agent/không có capability/không có parent thì giữ chặn. Không thêm trường hay migration.
3. Trạng thái cũ ownership protected + binding writable phải pending dù thiếu display cache; linked consent không vượt pending. Rescan thành công mới sửa role/registry/policy trong transaction; lỗi giữa chừng rollback đầy đủ.
4. `install_ready` dùng đúng primary Global root; Project eligibility chỉ cho phép preview. Đích chính xác do backend xác minh. Restore hỗn hợp giữ cả Global và Project records, báo chặn/cài theo từng row; nhãn demo giữ nguyên.

| Phần | Kiểm chứng | Kết quả |
|---|---|---|
| Hermes default/custom Global và category payload | `residual_custom_hermes_context_is_not_replaced_by_payload` | Writable đúng context |
| Root plugin độc lập lồng trong personal | `residual_agent_readiness_agrees_with_protected_declared_root` và route matrix hiện có | Protected; install_ready=false |
| Scan → preview → adopt → metadata → editor → cập nhật nguồn | `residual_custom_source_preview_adopt_edit_update_and_protected_context` | Đúng bytes, giữ UUID/group/name; context plugin mới chặn update/uninstall |
| Root lịch sử | `residual_history_requires_unique_categorized_parent_evidence` | Có chứng cứ thì kế thừa; thiếu capability/cache thì giữ chặn |
| Legacy và transaction | `residual_legacy_context_pending_without_cache_and_transaction_faults` | 2 chế độ cache × 4 điểm fault; 8 snapshot rollback exact |
| Global/Project/cloud restore | `residual_scope_install_restore_keeps_global_blocked_and_project_exact` + 2 frontend tests mới | Global blocked, Project install; 2 records giữ nguyên; root Global thường chưa tồn tại vẫn cài được |

## R2 — nguyên nhân và thay đổi

Internal upload check xác minh required file hiện diện nhưng đọc upload flags của toàn bộ listing, bao gồm package orphan. Orphan false/None/error vì thế chặn xác nhận checkpoint hợp lệ.

Internal `all_uploaded_in_epoch` đọc flags của required checkpoint (cộng genesis/reset hiện có) và `store.json`. Public `all_uploaded()` vẫn đọc tất cả file. Epoch/descriptor trước-sau, required subset trước-sau, owned-path, placeholder và native errors vẫn giữ nguyên. Không đổi cloud checkpoint builder, status fence, định dạng sync hay contract công khai.

| Trường hợp | Kết quả đầy đủ sync |
|---|---|
| Orphan false / None / error | Internal không gọi reader cho orphan; up_to_date và upload timestamp được ghi |
| Required false / error, store None | waiting_icloud; chưa có upload timestamp; local commit vẫn giữ |
| Public no-args trên cả sáu trường hợp | false hoặc error theo native reader; không đổi DB status/timestamp |
| Bỏ flag giả lập và chạy lại | up_to_date; cùng base/head, 2 revisions, không thêm backup |
| No-op I/O | 4 revision reads / 2 parses / 0 ZIP reads |
| Required file thiếu, stale context, epoch đổi, tamper, 200 revisions | Các regression có sẵn đều xanh trong rust-final.log |

Native flag test hook chỉ thay reader theo root dưới cfg(test); vòng lặp, epoch/listing/status/transaction là code production. Production vẫn gọi native::uploaded. Placeholder/path guard toàn listing vẫn có thể giữ chặn vì an toàn; sửa này chỉ loại flag của orphan khỏi prerequisite internal.

## Bằng chứng và lệnh kiểm tra

- `red.log`: ba assertion review thất bại trước sửa production; `first-green.log`: cùng ba assertion xanh sau sửa.
- `rust-final.log`: 255 lib pass, 0 fail, 3 ignored, 1 filtered; 5 repair pass; các binary/example khác 0 fail. Filtered là `ic5_maximum_raw_package_roundtrips_with_zip_overhead` (không thuộc phần thay đổi); ignored gồm benchmark M1, live GitHub và reader release. Reader được chạy riêng bên dưới. Không gọi đây là toàn bộ mọi test đã chạy.
- `frontend-final-verified.log`: 92/92, 9 files, gồm parity 175 scenario. `frontend-build-final.log`: TypeScript + Vite pass; `cargo-check.log`: all-targets pass.
- `focused-final.log` giữ lỗi fixture: fake active sync store chưa có folder path; fixture đã được tách khỏi ca cài Global độc lập, không bỏ guard production. `frontend-final.log` giữ lỗi nhãn parity trước khi giới hạn nhãn mới ở production; không sửa kỳ vọng parity. Test BUG22 cũ được điều chỉnh cho hợp đồng scope đã duyệt: Global không sẵn sàng không loại Project có hỗ trợ; unsupported Project vẫn bị chặn.
- `reader-before.log`: p95 229.203959 ms; `reader-after.log`: p95 **228.632875 ms**, ngưỡng **250 ms**. Cùng fixture 429 skills / 448 targets / 2109 bindings, payload **1,823,890 bytes**, ngưỡng 3 MiB; không đổi threshold. Đo release riêng, không chạy test nặng cùng lúc.
- `snapshots/`: 30 JSON (16 regression cũ được chạy lại + 8 legacy/fault mới + 6 upload-mode mới). `snapshot-verification.json`: đối chiếu lại độc lập 14 snapshot mới; rollback giữ cả 6 mảng SQL, rescan lặp giữ 4 mảng quan hệ và permission app_meta sau khi bỏ scan bookkeeping candidate_id/last_outcome_run_uuid/last_scan_at. Observations tăng theo scan là có chủ đích.
- `scope.json`: 515 file baseline, đúng 15 source/test file sửa, 500 file còn nguyên, 0 file mất; toàn bộ QA cũ nguyên hash; main sạch. `baseline-manifest.json` và `source-manifest.json` cho phép đối chiếu từng file. `implementation.diff` chỉ chứa delta của vòng này so với baseline dirty, dùng để review/hoàn tác riêng vòng này; không reset về HEAD vì sẽ mất sửa đổi trước.

Chạy lại tại worktree, dùng Cargo target ngoài worktree nếu cần. Mọi QA fixture tự tạo trong tempfile:

```sh
npm test
npm run build
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
SKILLHUB_R1R2_EVIDENCE=/private/tmp/skillhub-r1r2-recheck cargo test --manifest-path src-tauri/Cargo.toml --all-targets -- --skip ic5_maximum_raw_package_roundtrips_with_zip_overhead
cargo test --manifest-path src-tauri/Cargo.toml --release --lib services::system_consistency_tests::warm_reader_429_skills_448_targets_2109_bindings -- --ignored --exact --nocapture --test-threads=1
```

## Phân biệt bằng chứng runtime và đọc code

Runtime service/DB/filesystem đã kiểm chứng local commit, upload receipt, rollback, pending, stale-context, restore và nguồn được ghi đúng; frontend test chạy render/logic, không phải tương tác ứng dụng cài thực. Tại command `sync_now`, CANCELLED không đi vào nhánh emit lỗi và `result?` ngăn emit success; scheduler giữ generation/store guard cho lỗi và chỉ emit success khi service trả Ok. Các callsite `commands.rs`/`lib.rs` nguyên hash trong vòng này, được kiểm tra tĩnh; **chưa gắn native event spy và chưa xác minh event end-to-end trong app**.

Không kết nối iCloud thật, không chứng nhận thời điểm upload của hệ điều hành thực, không live GitHub/UI smoke hay benchmark toàn app. Kết quả đóng hai nhóm lỗi theo phạm vi và bộ kiểm chứng ghi trên; không khẳng định mọi tính năng của ứng dụng không thể còn lỗi.
