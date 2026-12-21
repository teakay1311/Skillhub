# Review lại hai bản sửa R1/R2

**Kết luận: chưa phát hiện lỗi mới có bằng chứng trong đợt sửa R1/R2. Cả hai finding trước đã được xử lý đúng phương án A và thứ tự bảo trì đã duyệt.** Các kiểm thử liên quan chạy lại đều đạt. Kết luận có phạm vi source/handler/SQLite QA dưới đây; không phải cam kết mọi tính năng trên dữ liệu thật đều không có lỗi.

## Nguồn và phạm vi

- Hình thức: **open-code-review delegation**, CLI 1.14.10; OCR chọn file/cấp quy tắc, host đọc diff và xác minh. Không dùng OCR native analysis hay nhà cung cấp LLM riêng.
- Worktree: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`; HEAD `18e2f1e69872782c64e7d5273247141184971b03`.
- Đối chiếu kế hoạch đã duyệt: [Sửa lỗi bản nháp và kế hoạch bảo trì Skill Hub](https://chatgpt.com/space/page_31799404d6308191b8be6574c5e57796), bản ghi tại hồ sơ triển khai `docs/qa/two-review-fixes-20261219/approved-plan.md`.
- Manifest nguồn trước/sau review có **350 file, 0 file đổi**. Nguồn khớp manifest bàn giao triển khai. So với snapshot ngay trước sửa chỉ có **11 file** thay đổi, gồm 9 file được OCR chọn và 2 file test TS mặc định loại trừ.
- Đã đọc hết 894 dòng HEAD diff của 9 file; đối chiếu thêm delta R1/R2 với snapshot trước triển khai để không nhầm phần OAuth/15 bản sửa cũ với thay đổi mới. Temporary diff đã được xóa sau khi đọc; checksum lưu trong `source-integrity.json`.
- Không chỉnh source ứng dụng, không commit/merge/release; chỉ tạo hồ sơ review và fixture tạm.

## Findings

`findings.json` là `[]`: không có finding Critical/High/Medium/Low được xác minh trong phạm vi này.

| Finding cũ | Kết quả xác minh | Bằng chứng chính |
|---|---|---|
| R1 — tiếp tục sửa trong khi discard đang chờ làm mất recovery | Đạt phương án A: khóa đúng editor; chặn input/Continue/X/Escape/điều hướng và confirm trùng. Native error xác định mở lại controls; IPC không rõ giữ khóa. Completion cũ không đóng/mở khóa owner mới. | `frontend.log`, `native-journal.log`, `independent-ui.log` |
| R2 — Rename tăng revision làm RepairSlug cùng plan thất bại | Đạt: RepairSlug → Rename → Reindex; revision 3→5; active/trash và nhiều Skill; SQL abort/stale/CAS vẫn bị chặn; rollback trả fingerprint cũ. | `maintenance.log`, `independent-maintenance-proof.json`, các log `ind-*.log` |

## Kiểm chứng chạy mới trong vòng review

| Kiểm tra | Kết quả | Artifact |
|---|---|---|
| `npm test -- --run` tại worktree | **121/121**, 13 file | `frontend.log` |
| `cargo test --locked --example repair_local_data -- --test-threads=1 --nocapture` | **8/8** | `maintenance.log` |
| `cargo test --locked r1_failed_delete_retains_recovery_and_reopened_editor_has_a_new_journal -- --nocapture` | **1/1**, 287 ngoài filter | `native-journal.log` |
| `npm run build` | Đạt TypeScript + Vite | `build.log` |
| `cargo check --locked --all-targets` | Đạt | `cargo-check.log` |
| Probe độc lập gọi keyboard handler Escape/Cmd+K thật của AppContext | Đạt; discard pending giữ owner, continuation chạy đúng một lần sau resolve | `independent-ui.log`, `independent-ui-probe.test.tsx` |
| Probe độc lập gọi refresh/readback thật qua bridge hiện có | Đạt; AppState được thay, operation identity/text/modal được giữ; `runBackend` tác vụ nền vẫn hoàn tất | `independent-ui.log` |
| Probe CLI/SQLite độc lập trên bản sao QA mới | Đạt receipt từ binary cũ → rollback bằng binary mới; snapshot hỏng/newer data bị từ chối không sửa DB; plan cũ đổi thứ tự bị từ chối trước snapshot/receipt; re-audit → apply revision 3→5 → rollback đúng fingerprint | `independent-maintenance.py`, `independent-maintenance-commands.json`, `independent-maintenance-proof.json` |

Hai probe frontend bổ sung là kiểm chứng handler có kiểm soát trong Node/React SSR, không phải thao tác phím hoặc DOM trên app native. Lần dựng probe đầu sai relative import và chưa chạy test; đã sửa riêng harness, giữ `independent-ui-setup-import-error.log`. Sau đó **2/2** probe đạt; source ứng dụng không đổi.

Binary cũ được ghim từ hồ sơ triển khai, SHA256 `7c2bdd0221d790bda1da5b15e9cc64fa9da56e992165430bcc6a248989ce00d3`; binary mới `ad0e2f96bea15cedd7c9838ce802911145f17e9e7cebd3735b3d30ac867d3ec5`. Đã kiểm lại hash trong vòng này. Provenance build cũ nằm trong hồ sơ triển khai; legacy-source so snapshot trước sửa chỉ khác module tạo fixture `cfg(test)` trong example. Review này thực sự gọi binary cũ tạo plan/receipt trên root QA mới, không tự viết JSON receipt giả và không biên dịch lại binary cũ.

## Ma trận nghiệm thu theo kế hoạch

| ID | Bằng chứng kiểm lại | Kết quả |
|---|---|---|
| R1-01 | Pending/double-submit/input/controls/navigation trong bộ frontend; Escape/Cmd+K trong probe độc lập | Đạt ở handler/component |
| R1-02 | Native AppError/retry; SQL abort trước DELETE giữ recovery; package/revision/group giữ nguyên | Đạt |
| R1-03 | Error/string/payload lạ giữ unknown; fake clock 120 giây pending + 120 giây unknown không unlock/retry/probe journal | Đạt trong frontend |
| R1-04 | Late resolve/native error/unknown không clobber workspace mới; probe readback thật giữ operation | Đạt |
| R1-05 | Queue save→discard; timer sai workspace/text bị bỏ; mở lại tạo journal và recovery được text mới trên SQLite | Đạt |
| R2-01 | Combined active/trash, hai Skill chung package, revision +2, FTS/override/identity/CAS | Đạt |
| R2-02 | Single-operation và apply/rollback hiện có; các bằng chứng old-single kế hoạch/receipt trong hồ sơ triển khai được giữ | Đạt trong bộ maintenance; không chạy lại riêng old-single CLI |
| R2-03 | Stale revision/edited plan/CAS mutation; không ghi metadata nửa chừng | Đạt |
| R2-04 | SQL abort sau slug trước Rename, apply lặp, rollback toàn bộ/fingerprint | Đạt |
| R2-05 | Receipt thực từ binary cũ; bad snapshot/newer data; rollback bằng binary mới trả fingerprint gốc | Đạt, CLI chạy mới |
| R2-06 | Old combined plan bị chặn trước artifact; re-audit mới rồi apply/rollback; old-single compatibility theo artifact triển khai | Đạt; old-single không lặp riêng |

## Dữ liệu liên kết và ảnh hưởng hành vi

- **Editor/discard:** trước đây có thể đóng xác nhận và sửa tiếp khi DELETE vẫn chạy. Hiện controls của owner bị khóa đến khi có kết quả native xác định. IPC chưa rõ có thể giữ khóa editor lâu; đây là đánh đổi A đã được duyệt, không có timeout/cancel/status API mới. Nguồn: `src/state/AppContext.tsx:897–949`, `CoreModals.tsx:2147–2156`, `ModalHost.tsx:36`, `SkillEditorView.tsx:128–149`, `tauriBackend.ts:448–454` trong worktree.
- **Kế hoạch bảo trì cũ:** plan nhiều loại sửa có thứ tự khác cần audit lại; không tự replay hoặc chỉnh JSON cũ. Receipt hợp lệ vẫn rollback được. Nguồn: `src-tauri/examples/repair_local_data.rs:270–308`, `:432–438`, `:474–560`.
- R2 giữ guard CAS/revision/fingerprint/transaction/snapshot/receipt; production delta chỉ chuyển chỗ thu/append Rename trong `make_plan`. Không đổi execute/rollback, schema hoặc dependency trong vòng sửa R1/R2.
- Fixture CLI độc lập so trước/sau có assertions UUID/group/state/package hash/description override, bảng groups/agents/installations/consumers/packages, bytes CAS và integrity/FK. Sau rollback, fingerprint toàn DB logic khớp trước apply, gồm metadata/FTS/revision/timestamp/cờ sync/rescan. Không so FTS storage segment nội bộ thay cho logical rows.
- R1 native fixture xác nhận DELETE thất bại giữ journal; DELETE thành công bỏ journal; editorOpen tạo lại và lưu/recovery được text mới. Hash package, revision và group không đổi.
- Frontend 121 test gồm editor/modal/shortcut, state bridge, catalog refresh/discovery/detail race và auth invalidation. Không phát hiện regression trong các case này. Các luồng GitHub/iCloud/Agent thật không được gọi trong review này.
- Trong fixture CLI, installations/consumers rỗng; invariants của các bảng đó không chứng minh đã thử bản cài Agent thật. Không tuyên bố kiểm tra OS permission, real network, Keychain hay iCloud runtime.

## Độ phủ OCR và giới hạn

- **total_files=9, reviewed_files=9, skipped_files=0, coverage_rate=100% của danh sách được chọn.** Từng `(path,status)` có kết quả trong `checklist.json`.
- Inventory workspace có 138 mục; **129 mục bị loại**, không tính vào 100% trên. Chi tiết `coverage.json` và `preview.json`: 118 user_exclude, 7 default_path, 3 unsupported_ext, 1 binary.
- Trong user_exclude có 36 file reviewable của delta cũ không đổi trong R1/R2 và các QA artifact. Hash nguồn xác nhận delta mới chỉ 11 file. Hai test TS mới/sửa thuộc default_path; đã thực thi, không tính là 2 file code được OCR review thêm.
- Nguồn test TS có thể xuất hiện trong patch triển khai dùng làm tài liệu yêu cầu; điều đó không thay đổi trạng thái excluded của OCR.
- **0 smoke native**, đúng giới hạn kế hoạch; không chạy lại full backend/Worker hay các kết nối live không đổi. Chưa xác minh một luồng thao tác native end-to-end trong vòng này.
- Main source được giữ nguyên; báo cáo này được sao chép vào `docs/qa/two-review-fixes-review-20261219/`. Fixture/database/binary lớn giữ tại thư mục QA tạm; checksum các artifact bàn giao tại `SHA256SUMS`.

Không có điểm sản phẩm mới cần chốt. Có thể đóng R1/R2 trong phạm vi kế hoạch và các tầng đã kiểm chứng ở trên.
