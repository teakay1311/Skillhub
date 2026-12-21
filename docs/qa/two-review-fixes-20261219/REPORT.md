# Kết quả sửa R1/R2 sau review Skill Hub

Đã triển khai cả hai lỗi theo kế hoạch được duyệt, chọn phương án A cho R1. Kiểm thử trước/sau xác nhận hai tình huống lỗi; không thêm tính năng hoặc đổi schema/API native. Đây là kết quả triển khai và tự kiểm tra, chưa phải một vòng review độc lập mới.

## Phạm vi và nguồn

Code ở `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, nền HEAD `18e2f1e69872782c64e7d5273247141184971b03`. Trước sửa đã lưu 349 file code/config/docs ngoài lịch sử QA vào snapshot và manifest; nguồn cuối có 350 file, gồm một test mới. `repair-only.patch` tách đúng 11 file của đợt này khỏi delta OAuth và các sửa trước đã có.

Snapshot gốc được giữ tại `/private/tmp/skillhub-two-fixes-implementation-20261219/before-source.tar.gz`; SHA-256 và danh sách file nằm trong `source-verification.json`. Không reset/clean worktree. Main được đối chiếu 722 file nền, không file nào thay đổi/mất; chỉ thêm hồ sơ QA vào dự án chính. Không commit, merge, push, build DMG, thay app cài sẵn hay phát hành.

Kế hoạch chuẩn: [Sửa lỗi bản nháp và kế hoạch bảo trì Skill Hub](https://chatgpt.com/space/page_31799404d6308191b8be6574c5e57796). Bản đặc tả được lưu ở `approved-plan.md`. Người dùng đã duyệt đề xuất A và yêu cầu triển khai; không còn câu hỏi chặn công việc trong phạm vi này.

## R1 — Discard không làm mất recovery của nội dung mới do tiếp tục sửa trong pending

`AppContext.tsx` dùng một operation thuộc workspace/root/Skill/editor với phase pending hoặc unknown. State chỉ ở frontend; không đi vào Library, Keychain, sync hoặc backup native. Cùng một helper `isEditorDiscardLocked` được dùng cho guard, đóng/thay modal, điều hướng, mở detail, header X, controls và editor input.

Khi native còn chờ, không cho tiếp tục sửa, đóng xác nhận hoặc ghi đè continuation; double-submit chỉ gửi một discard. Thành công mới đóng editor và chạy continuation một lần. Callback cũ không được đóng hay giải phóng operation của workspace mới. Timer autosave cũ kiểm lại owner và text trước khi gửi.

Lỗi được phân loại từ payload gốc trước khi dùng `extractErrorMessage`: native AppError có hợp đồng kind/code/title/message cho phép kết thúc pending, giữ text và thử lại. Error/string/payload lạ giữ phase unknown, giữ khóa đúng phiên, hiển thị tình trạng và không tự retry DELETE hay gọi editorOpen để đoán kết quả. Không giữ khóa DB/dataset để khóa UI.

**Giới hạn đã được duyệt của A:** nếu IPC trả kết quả không xác định, phiên editor đó tiếp tục bị khóa; đợt sửa này không bổ sung cơ chế tự khôi phục, đối soát trạng thái hoặc cancel native. Không coi timeout frontend là bằng chứng DELETE đã dừng. Tác vụ nền và owner/workspace mới không bị khóa toàn cục.

Các phần sửa: `src/state/AppContext.tsx`, `src/services/mock/libraryService.ts`, `src/types/models.ts`, `src/services/tauri/tauriBackend.ts`, `CoreModals.tsx`, `ModalHost.tsx`, `SkillEditorView.tsx`. Không sửa native DELETE thành upsert, không thêm DELETE thứ hai và không đổi journal schema. `DialogShell` giữ nguyên hành vi backdrop.

### Bằng chứng R1

- Trước sửa, regression mới có **8 failure/10 case** trên nguồn cũ: thoát pending, thiếu trạng thái unknown và owner của lượt mới không được quản lý. `r1-before.log` ghi lỗi assertion thực, không phải lỗi setup.
- Bộ cuối `tests/discard-lifecycle.test.tsx` có **13/13 case qua**: gate close/nav/input, rendered header/readonly/disabled, double-submit, native error/retry, 4 dạng rejection không xác định, fake clock 120 giây + 120 giây, kết quả cũ ở workspace mới, queue và timer cũ. Trước confirm vẫn hủy để sửa tiếp được.
- `r1-native.log` và `r1-journal-proof.json`: SQLite thật tiêm SQL abort vào DELETE; journal giữ đúng text đã autosave. Sau DELETE thành công, mở editor qua luồng hiện có tạo journal mới và recovery lưu đúng text mới. Package hash, revision, group không đổi; integrity_check=ok, FK=0.
- Fixture AG-10 trước đây chỉ reject `{message:'busy'}` được chỉnh sang AppErrorPayload native đầy đủ, giữ assertion retry. Payload thiếu trường vẫn được kiểm riêng và phải khóa unknown; không nới classifier để làm test cũ xanh.

R1 được nghiệm thu theo hành vi A: pending chặn việc nhập nội dung mới. Không dùng việc ép onChange vào textarea phía sau modal làm mô phỏng người dùng; stale handler cũng được kiểm trực tiếp để xác nhận không ghi state/autosave mới.

## R2 — Kế hoạch sửa tên và slug không tự làm sai revision

Trong `src-tauri/examples/repair_local_data.rs`, `make_plan` thu Rename vào danh sách tạm rồi tạo thứ tự **RepairSlug → Rename → Reindex**. Giữ nguyên SQL execute, revision guard, CAS validation, fingerprint, transaction, snapshot, receipt và rollback.

Cùng Skill sửa slug và tên vẫn tăng revision hai lần: fixture 3→5. Không đổi CLI/JSON format hay tăng version receipt. Nhóm/state/source/hash và CAS/Agent được giữ; FTS active dùng tên đã duyệt, Trash theo quy tắc cũ. Cờ sync pause/dirty và rescan dùng cơ chế sẵn có.

**Ảnh hưởng có chủ đích:** plan cũ có thứ tự tái tạo khác phải audit lại. Không tự chỉnh/replay file plan cũ. Plan chỉ Rename hoặc chỉ slug có biểu diễn không đổi vẫn được chấp nhận. Receipt cũ còn hợp lệ vẫn rollback được.

### Bằng chứng R2

- `r2-before.log`: nguồn trước sửa tái hiện đúng `Skill changed; refusing slug repair` trong case kết hợp, không có writer ngoài.
- `maintenance-final.log`: **8/8 test qua**, bao gồm hai Skill trong một plan ở active và trash, revision 3→5, FTS/override/CAS/identity, rollback fingerprint đầy đủ; SQL abort sau slug, stale revision và CAS thay đổi không để dữ liệu nửa vời. Sáu test maintenance có sẵn tiếp tục qua.
- `legacy-generate.log`: receipt version1 được sinh/apply bằng nguồn trước sửa, có Rename Skill A và RepairSlug Skill B khác UUID. `legacy-generator.patch` chỉ thêm module cfg(test) để tạo fixture; mọi file production cũ còn lại khớp snapshot. Không giả lập một receipt “cũ” cho same-UUID vốn không apply được trên code cũ.
- `r2-legacy-receipt-proof.json`: tool mới đọc receipt cũ và rollback về đúng fingerprint gốc; backup sai checksum và dữ liệu mới hơn bị từ chối mà không đổi DB; rollback lặp an toàn; CAS và bảng liên kết giữ nguyên. Sync flags được trả đúng snapshot `(paused=1, dirty_pending=0)`.
- `r2-order-and-compatibility.json`: plan same-UUID do nguồn cũ sinh bị chặn trước DB write/snapshot/receipt mới; audit lại tạo đúng thứ tự rồi apply 3→5 và rollback đúng. Hai plan cũ chỉ Rename/chỉ slug được tạo bởi executable cũ, apply và rollback bằng executable mới thành công.

Hai executable chỉ dành cho fixture được ghim hash trong `maintenance-binaries.json`, lưu ở thư mục QA tạm. `legacy-commands.json` ghi lệnh/exit code; không phải công cụ được cài vào ứng dụng thật.

Sau build cuối, `verify_final_binary.py` còn chạy trực tiếp executable cuối: audit/apply case cùng UUID, xác nhận revision 3→5, rollback; sau đó dùng executable cũ apply receipt khác và dùng executable cuối rollback receipt ấy. Cả hai trả đúng fingerprint/CAS/liên kết; hash binary cuối và prefix source production ở `final-binary-validation.json`. Không dựa vào giả định mọi lần rebuild có cùng hash binary.

## Ma trận nghiệm thu và kiểm thử

`acceptance-matrix.json` đối chiếu R1-01…R1-05 và R2-01…R2-06 với test, source và artifact. Các ID là tình huống nghiệm thu, có thể được gộp/parameterize trong cùng test.

| Kiểm tra thực hiện trong đợt này | Kết quả | Hồ sơ |
|---|---|---|
| Frontend, gồm regression cũ và mới | **121 passed, 13 files** | `frontend-final.log` |
| Maintenance hiện có và case R2 mới, serial | **8 passed** | `maintenance-final.log` |
| Native Rust/SQLite journal R1 | **1 passed**, các test ngoài bộ lọc không chạy | `r1-native.log`, `r1-journal-proof.json` |
| Frontend production build/TypeScript | Passed | `build.log` |
| Cargo check mọi target | Passed | `cargo-check.log` |
| Executable maintenance cuối | Built | `final-maintenance-build.log` |
| Legacy receipt/plan trên fixture thật | Passed, gồm các lượt cố ý bị từ chối | `legacy-verification-complete.log`, hai proof JSON R2 |
| Kiểm tra diff và nguồn | `git diff --check` qua; main 722 file giữ nguyên | `source-verification.json`, manifests/patch |

Không lặp toàn bộ 281 backend test từ review trước, vì production native app không đổi; phần Rust sửa hành vi là example bảo trì và đã chạy toàn bộ 8 test của nó, cộng journal native và check mọi target. Không dùng số 281 cũ làm số test chạy mới của vòng này. Frontend suite mới vẫn gồm kiểm tra các luồng Library/Marketplace/Agent/cloud UI và parity hiện có.

**Không chạy smoke native trong đợt này**, phù hợp kế hoạch cho phép 0–1 lượt khi handler/SQLite đã đủ. Các kiểm tra close/header/input là handler/component và rendered controls; không tuyên bố đã bấm X/Escape hoặc nhập text trên app native thật. Không đăng nhập/revoke GitHub, chạm Keychain, nối iCloud hoặc cài/gỡ vào Agent thật. Chưa nghiệm thu live toàn bộ máy/thiết bị và mọi failure mode.

## Các lỗi fixture đã xử lý trong quá trình kiểm chứng

Build đầu gặp lỗi kiểu React.FC trong helper test mới, đã sửa kiểu trả về của helper; source sản phẩm không bị đổi để né compiler. Log đầu giữ tại `build-first-test-type-error.log`.

Checker legacy đầu so sánh SQLite raw dump và báo khác ở `skills_fts_data/skills_fts_idx`; đó là segment vật lý của FTS được tạo lại, trong khi logical fingerprint và rollback của tool đã qua. Checker được sửa dùng cùng định nghĩa fingerprint của tool, giữ kiểm dữ liệu FTS thật. Không thay logic sản phẩm để làm checker qua.

Checker tiếp theo giả định sync mặc định `(0,0)`; đối chiếu snapshot xác nhận fixture thực tế là `(1,0)` và rollback đã trả đúng. Đã sửa checker so với snapshot, giữ các log lỗi cũ. Các apply/rollback đã xác nhận thành công không bị chạy lại để che lỗi; `resume_legacy_verification.py` xác minh kết quả đã có rồi hoàn tất nhánh còn lại.

Các helper verification ở thư mục QA không phải tính năng mới của ứng dụng. Script/proof phụ thuộc fixture tại `/private/tmp/skillhub-two-fixes-implementation-20261219/`; muốn tái tạo phải dựng fixture mới từ snapshot/nguồn ghim hash, giữ đúng root identity. Không dùng receipt đã chép sang root khác để apply/rollback Library thật.

## Bàn giao và giới hạn

Hai finding đã được xử lý trong phạm vi đã duyệt và có regression/bằng chứng dữ liệu tương ứng. Native SQLite/API/journal/schema của ứng dụng giữ nguyên; state busy/unknown chỉ thuộc frontend. R2 giữ bảo vệ dữ liệu cũ và buộc re-audit khi cần, không có migration hay tự chạy sửa Library.

Nguồn chưa commit tại worktree nêu trên. Hồ sơ dự án chính gồm report, ma trận nghiệm thu, log, patch riêng và manifests/checksum; snapshot/source fixture/executable lớn giữ ở thư mục QA tạm. Không xóa lịch sử QA, backup, package hay installer cũ. Giới hạn IPC unknown và chưa chạy UI native thật phải được giữ khi review/phát hành; không suy từ test xanh rằng toàn bộ ứng dụng không còn lỗi.
