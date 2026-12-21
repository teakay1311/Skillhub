# Sửa lỗi bản nháp và kế hoạch bảo trì Skill Hub

Người dùng đã duyệt kế hoạch và đề xuất A, yêu cầu triển khai. Nguồn: https://chatgpt.com/space/page_31799404d6308191b8be6574c5e57796

Khắc phục toàn bộ hai finding mới nhất của review: R1 (cao, recovery của nội dung mới bị mất khi tiếp tục chỉnh sửa lúc discard đang chờ) và R2 (trung bình, Rename làm RepairSlug tự xung đột revision). Kế hoạch này chỉ xử lý hai lỗi còn lại và các phần liên quan trực tiếp, bảo toàn các bản sửa đã có.

# Căn cứ và phạm vi

Review bằng open-code-review delegation đã đọc 43/43 file được chọn. Bộ hiện có chạy lại qua 108 frontend, 281 backend (4 ignored, 2 filtered), 6 maintenance và 5 Worker; hai probe bổ sung vẫn tái hiện lỗi. Tổng test xanh chưa chứng minh hai case này đã được sửa.

Hồ sơ gốc nằm tại `docs/qa/full-repairs-review-20261219/`: `REPORT.md`, `findings.json`, `verification-probes.patch`, `r1-probe.log`, `r1-native-sql.log`, `r2-probe.log`. Đợt lập kế hoạch hiện tại chỉ đọc source; không sửa code và không chạy thêm test.

- R1 thuộc phần còn thiếu của AG-10, có giao điểm owner/callback AG-09. Sửa pending discard, các đường đóng/thay editor liên quan và kiểm chứng journal recovery.

- R2 thuộc phần bảo trì dữ liệu cũ của AG-01. Sửa thứ tự các operation của cùng plan, giữ bảo vệ CAS, revision, fingerprint, transaction, backup và rollback.

- Giữ nguyên Library, Agent, Marketplace, GitHub connection, iCloud sync, tombstone và backup ngoài tác động bắt buộc đã mô tả.

- Không thêm tính năng, dependency, cơ chế đồng bộ hay format lưu trữ mới. Không tự áp bảo trì lên Library thật; không commit, merge, build DMG, thay app cài sẵn, push hay release.

Worktree triển khai dự kiến là `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`. Trước khi sửa phải đối chiếu lại branch/diff/hash vì đang có delta OAuth và các bản sửa chưa commit; không reset, clean hoặc chuyển nguồn làm mất delta đó.

# Phương án đã duyệt

**Đề xuất R1: chờ kết quả native rồi mới cho tiếp tục chỉnh sửa.** Trong pending, tạm vô hiệu hóa việc sửa nội dung, nút tiếp tục, confirm lần hai, dấu X, Escape và các đường thay chính editor/modal đó. Thành công hoặc lỗi native xác định mới kết thúc pending. IPC không rõ kết quả chuyển sang trạng thái chưa xác định, giữ khóa đúng phiên và hiện thông báo; không tự mở khóa hoặc hứa đã hủy/xóa thành công.

Anh đã duyệt kế hoạch và đề xuất phù hợp nhất, tức phương án A: chờ native; nếu IPC không rõ kết quả thì giữ khóa riêng editor. Tiến hành triển khai R1/R2 trong phạm vi đã nêu. Việc tiếp tục sửa trước khi xác nhận vẫn giữ nguyên.

| Lựa chọn R1 | Người dùng trải nghiệm gì | Phạm vi và đánh đổi |
|---|---|---|
| A — Chờ native trả kết quả (đề xuất) | Tạm chưa thể tiếp tục sửa. Thành công thì đóng; lỗi native xác định thì giữ nội dung và cho thử lại. Nếu IPC không rõ kết quả, riêng editor đó tiếp tục được khóa và báo tình trạng. | Không thêm API/status/cancel hay schema journal. Chấp nhận có thể chờ lâu khi IPC hỏng; không tự mở khóa bằng timeout. |
| B — Tiếp tục sửa ngay trong pending | Có thể nhập nội dung mới dù DELETE cũ chưa rõ đã kết thúc. | Phải thiết kế thêm ràng buộc phiên/version native và journal. Cần chỉnh lại R1 và phạm vi kỹ thuật trước duyệt; không tự triển khai phương án này. |

**Đề xuất R2: tạo plan theo thứ tự RepairSlug → Rename → Reindex.** Giữ hai operation và semantics revision hiện có: nếu sửa cả slug và tên thì revision tăng hai lần. Không gộp thành operation/schema mới và không bỏ điều kiện revision để làm test qua.

# Thiết kế chi tiết R1 theo phương án A

## Nguyên nhân và phần cần chỉnh

`confirmDiscard` hiện chặn double-submit và kiểm owner ở callback, nhưng lệnh DELETE đã gửi vẫn chạy khi người dùng đóng modal để sửa tiếp. Autosave dùng UPDATE; nếu hàng journal đã bị DELETE thì UPDATE 0 hàng vẫn trả OK. Vì vậy UI giữ nội dung mới chưa đủ để bảo đảm recovery.

| Phần | Điều chỉnh bắt buộc hoặc kiểm chứng liên quan |
|---|---|
| `src/state/AppContext.tsx`: guard, confirmDiscard, closeModal và entry point thay editor/modal | Một operation có owner workspace/root/Skill/editor/lượt yêu cầu. UI phản chiếu cùng operation; kiểm pending trước khi ghi đè continuation hoặc đóng/thay đúng editor. Rerender khi bắt đầu và khi kết quả thay đổi; completion/finally chỉ giải phóng trạng thái thuộc operation đó. |
| `CoreModals.tsx`: discard | Busy phản ánh rõ: disable tiếp tục và confirm lần hai, nhãn đang xử lý. Native AppError xác định giữ nội dung và cho retry; IPC chưa rõ không chuyển thành cho sửa tiếp. Hủy trước khi xác nhận vẫn hoạt động. |
| `ModalHost.tsx`: canClose; Escape/sidebar/caller guard | canClose=false riêng discard pending/chưa rõ. Escape đi qua closeModal; guard không ghi đè continuation. Kiểm các đường gọi trực tiếp openDetail/nav/openModal có thể thay owner; không khóa tác vụ nền hoặc modal khác một cách toàn cục. |
| `SkillEditorView.tsx`: input, timer và lifecycle | Trong pending/chưa rõ, editor thuộc operation không nhận input/autosave mới do tiếp tục chỉnh sửa. Dùng thuộc tính/handler hiện có để phản ánh khóa; callback kiểm state/owner hiện tại, tránh closure cũ. Giữ/dọn timer đúng vòng đời và xác minh mở lại cùng Skill tạo journal mới trước autosave. |
| `tauriBackend.ts`, `core/error.rs`, `commands.rs`, `library.rs` | Giữ writeDraft queue và workspace guard. Phân loại kết quả discard từ payload gốc theo AppErrorPayload; chỉ dùng extractErrorMessage cho thông báo, không dùng nó quyết định đã kết thúc native. Lỗi classifier chỉ áp discard, không tạo framework IPC chung. Native command/service chỉ rà và dùng fixture để kiểm chứng; không đổi UPDATE thành upsert, không thêm DELETE thứ hai hay API đối soát mới. |

`DialogShell.tsx` hiện không có hành vi click backdrop để đóng. Giữ nguyên; không thêm handler mới chỉ để kiểm thử.

## Hợp đồng state và dữ liệu

| Trạng thái/kết quả | Hành vi bắt buộc | Căn cứ để chuyển trạng thái |
|---|---|---|
| Chưa xác nhận | Hủy xác nhận/tiếp tục sửa bình thường; chưa gửi DELETE. | Chưa có operation native đang sở hữu editor. |
| Promise chưa resolve/reject | Giữ text/owner/continuation, khóa đúng phiên; không gửi trùng. | Chỉ kết quả thực của invocation mới thay đổi trạng thái. Fake timer/timeout UI không có quyền mở khóa. |
| Native resolve thành công | Nếu còn owner thì đóng và điều hướng một lần. Callback cũ không thay owner mới. | Command đã trả kết quả; không suy đoán từ readback. |
| Native AppError được nhận diện đúng hợp đồng | Giữ nội dung; mở lại controls/retry chỉ cho đúng owner. Fixture phải xác nhận lỗi trước/ở DELETE không để xóa nửa vời. | Payload gốc có kind/code/title/message phù hợp hợp đồng native của command, không chỉ có message. Không mặc định mọi Error/string là lỗi native xác định. |
| Rejection Error/string/payload lạ hoặc kết quả IPC không xác định | Hiện tình trạng chưa rõ và giữ khóa riêng editor; không retry DELETE, không gọi editorOpen/readback để coi như đã đối soát xong. | Không có bằng chứng DELETE đã kết thúc; không hứa cancel/khôi phục phiên tự động mà app chưa có. |
| Owner/workspace đã đổi qua sự kiện hệ thống/readback | Kết quả cũ không đóng editor mới hoặc giải phóng pending của lượt mới; operation cũ chỉ được thu dọn chính nó. | Kiểm owner/operation lúc xử lý từng kết quả, giữ dataset/workspace guard native. |

Phân loại dựa trên hợp đồng hiện có: `commands.rs:617–620` trả thẳng service dưới dataset guard; `library.rs:980–989` thực hiện một DELETE rồi trả Ok, không có bước ứng dụng có thể lỗi sau DELETE thành công. `core/error.rs` định nghĩa payload native. Phải phân loại payload gốc trước khi chuẩn hóa thông báo; không suy terminality từ chuỗi lỗi, `.message` hoặc nhãn CANCELLED do frontend tự tạo.

Hiện không có API xác nhận trạng thái/cancel của một discard không rõ kết quả. Readback journal chỉ là ảnh chụp; editorOpen còn tạo/sửa journal, nên không dùng chúng để mở khóa khi DELETE cũ có thể vẫn chạy. Phương án A cố ý không thêm cơ chế tự phục hồi/cancel mới: trạng thái chưa xác định có thể giữ khóa lâu, riêng phiên liên quan; không giữ khóa DB/dataset hay chặn sync/background toàn ứng dụng. Nếu yêu cầu người dùng là phải tiếp tục nhập ngay cả trong tình huống đó, phải chốt B và sửa thiết kế R1 trước triển khai.

R1 không thay package hash, CAS, revision Skill, display name, group, source, bản cài hay consumer Agent. Mở lại editor sau discard thành công phải đi qua editorOpen hiện có để tạo journal mới trước autosave.

# Thiết kế chi tiết R2

## Sửa thứ tự, giữ các lớp bảo vệ

Trong `src-tauri/examples/repair_local_data.rs`, `make_plan` hiện đẩy Rename trước và pin revision cũ vào RepairSlug. `execute` tăng revision ở Rename khiến operation slug sau đó không còn khớp.

1. Thu các Rename đã validate vào danh sách tạm, giữ thứ tự xác định theo cấu trúc hiện có.

2. Tạo RepairSlug theo CAS/revision hiện tại như trước. Append Rename sau nhóm RepairSlug, trước phần Reindex.

3. Giữ nguyên execute của từng operation, CAS safety/hash check, before/after values và revision guard. Sửa tên + slug ở revision 3 phải cho kết quả revision 5, không tự đổi quy ước.

4. Giữ Reindex sau cả hai. Active Skill có FTS theo tên đã duyệt; Trash tiếp tục tuân theo quy tắc không hiện trong tìm kiếm active.

5. Rà apply/rollback và schema compatibility; chỉ chỉnh chúng nếu kiểm chứng cho thấy thứ tự mới đòi hỏi điều chỉnh trực tiếp.

Không chuyển kiểm revision thành kiểm yếu hơn. `apply` tiếp tục tái tạo plan, so fingerprint, tạo/kiểm snapshot và dùng transaction Immediate; SQL lỗi giữa chừng phải rollback cả metadata/FTS.

## Tương thích và dữ liệu liên kết

Plan đã sinh có thứ tự khác sẽ bị stale-plan check từ chối và cần audit lại. Không tự chỉnh/replay plan cũ. Plan chỉ có một loại sửa vẫn phải hoạt động; format JSON/CLI không đổi.

Receipt cũ phải đọc/rollback được khi fingerprint và snapshot còn khớp. Fixture tương thích phải được tạo bằng nguồn trước sửa R2, không do code mới tự giả lập JSON cũ: Skill A có Rename, Skill B khác UUID có RepairSlug, để tool cũ apply thành công và receipt chứa đủ hai operation. Không dùng cùng UUID để sinh “receipt cũ” vì chính lỗi hiện tại khiến case đó không tạo được receipt thành công.

Giữ plan/receipt version và thứ tự operation cũ, snapshot external là file thường có checksum đúng; canonical root/root identity/workspace và fingerprint phải khớp fixture sống. New rollback phải trả về full logical fingerprint trước apply, gồm metadata/FTS/revision/timestamp/sync flags; CAS/Agent bytes không đổi. Receipt có dữ liệu mới hơn hoặc backup sai checksum phải tiếp tục bị từ chối.

Fixture plan cần audit lại được sinh riêng bằng nguồn cũ với Rename+RepairSlug cùng UUID, chưa apply. New apply từ chối trước mọi DB write hay tạo snapshot/receipt mới nếu thứ tự tái tạo khác; audit lại rồi apply đạt revision +2. Plan Rename-only hoặc slug-only có biểu diễn không đổi không bị ép từ chối chỉ vì được tạo bằng bản cũ.

| Dữ liệu | Quy tắc |
|---|---|
| Skill | UUID, group, state active/trash, source và package hash giữ nguyên; chỉ tên/slug/revision/timestamp thay theo operation đã duyệt. |
| CAS/package | Bytes, hash, package metadata và kiểm an toàn giữ nguyên; không đổi gói để che metadata lệch. |
| Agent | Installation, physical key, consumer, đường dẫn và bytes trên Agent không đổi. |
| Sync và rescan | Reuse paused/dirty_pending/sync_dirty_since và invalidation hiện có; không bỏ pause hoặc tự bật sync để làm metadata có vẻ đồng bộ. |
| Backup/receipt | Giữ checksum/fingerprint và snapshot trước sửa. Không xóa backup/history/tombstone và không apply trên dữ liệu thật trong đợt này. |

# Trình tự triển khai sau khi chốt và duyệt

| Bước | Công việc | Điều kiện hoàn tất |
|---|---|---|
| 1. Ghim nguồn và fixture | Xác minh worktree/delta, snapshot hoặc patch/hash trước sửa. Chuyển hai probe review thành regression trong harness phù hợp. | Probe đúng case R1/R2 còn đỏ trên nguồn trước sửa; không dùng lỗi setup làm bằng chứng. |
| 2. Sửa R1 đồng bộ caller | Sửa owner/busy và toàn bộ đường đóng/thay editor thuộc pending discard. Giữ queue và kiểm workspace. | Luồng pending/success/failure/retry, header X/Escape/sidebar và journal đều đúng contract. |
| 3. Sửa R2 | Đổi thứ tự make_plan; giữ guards, transaction, snapshot, receipt/rollback. | Case kết hợp qua, single-operation và stale-plan/rollback không bị nới lỏng. |
| 4. Kiểm tra giao điểm | Chạy regression editor/modal/shortcut và maintenance; frontend build, Rust check phù hợp với file sửa. | Test liên quan xanh; đối chiếu metadata/CAS/Agent/sync trước sau. Không mở rộng sang sửa chức năng khác. |
| 5. Review và bàn giao | Đọc lại diff/caller; lập ma trận ID → source → repro → kết quả → giới hạn và hash. | Hai finding có bằng chứng đóng; ghi rõ phần chưa kiểm chứng. Giữ code ở nhánh làm việc, chưa commit/merge/release. |

# Kiểm thử nghiệm thu có trọng tâm

Các ID dưới đây là tình huống nghiệm thu, không bắt buộc mỗi ID thành một test riêng. Reuse/parameterize harness hiện có; chỉ bổ sung assertion có thể bắt lỗi trước sửa.

| ID | Tình huống | Kết quả bắt buộc và bằng chứng |
|---|---|---|
| R1-01 | Resolve muộn; Continue/X/Escape/sidebar/guard; double-submit | Một invocation discard; modal/owner/continuation không bị thay; input không nhận text mới khi pending. Sau resolve đúng owner mới đóng/điều hướng một lần. Log call order và state. |
| R1-02 | Native AppError đúng payload: busy/workspace/SQL abort phù hợp với fixture | Không mất text/journal do lỗi xác định; controls mở lại cho đúng owner, retry đúng một lượt. Có fixture Rust/SQLite bổ trợ, không chỉ reject chuỗi mock. |
| R1-03 | Promise vẫn chờ qua fake timer; Error/string/payload lạ | Không timeout mở khóa, không auto-retry DELETE, không gọi editorOpen để đoán kết quả. Chỉ editor của operation chưa rõ bị khóa; log outcome classification. |
| R1-04 | Readback thay AppState; đổi owner/workspace; response cũ đến sau lượt mới | Giữ owner/operation đúng; callback/finally cũ không đóng hoặc mở khóa lượt mới. Case native workspace guard được giữ. |
| R1-05 | Autosave đã xếp trước discard; success rồi mở lại cùng Skill | Queue đúng thứ tự; timer cũ không ghi đè phiên mới. editorOpen tạo journal mới; text mới autosave và recovery được trên SQLite thật. Package/CAS/Agent không đổi. |
| R2-01 | Cùng UUID Rename+RepairSlug+FTS; active/trash, nhiều Skill | Thứ tự slug → tên → FTS; revision 3→5. UUID/group/state/source/hash không đổi; active FTS đúng tên, Trash theo quy tắc hiện có. |
| R2-02 | Chỉ Rename; chỉ RepairSlug; plan không thay đổi | Giữ hành vi hiện có và operation order xác định; không cập nhật dữ liệu ngoài plan. |
| R2-03 | Stale revision/fingerprint, plan bị sửa, CAS đổi/hỏng | Từ chối an toàn; DB không bị sửa. Không bỏ guards để làm xanh test. |
| R2-04 | SQL abort sau slug/trước Rename hoặc FTS; apply lặp | Rollback metadata/FTS/revision/sync nguyên khối; integrity_check=ok, FK=0. Giữ snapshot đã tạo và artifact lỗi, không xóa dấu vết để retry. |
| R2-05 | Receipt cũ A/B khác UUID, backup hỏng, dữ liệu mới hơn, rollback sau apply mới | Đọc đúng receipt từ nguồn cũ; rollback hợp lệ trả fingerprint gốc. Backup sai hoặc newer data bị chặn, không ghi nửa vời. |
| R2-06 | Plan cũ cùng UUID cần audit lại; plan cũ một loại sửa | Plan đổi thứ tự bị từ chối trước write/snapshot/receipt mới; re-audit mới apply được. Plan biểu diễn không đổi vẫn theo kiểm tra cũ. |

Artifacts dự kiến khi triển khai: một `acceptance-matrix.json` liên kết các ID với test/probe, trạng thái pass/fail/chưa chạy, log, source hash và lý do nếu không kiểm được; thêm `r1-outcomes.log`, `r1-journal-proof.json`, `r2-order-and-atomicity.log`, `r2-legacy-receipt-proof.json`, `data-before-after.json` và `source-manifest.json`. Đây là yêu cầu bàn giao, chưa có artifact kết quả mới ở giai đoạn lập kế hoạch.

Giữ nguyên probe review đỏ như bằng chứng lịch sử. Regression phương án A phải mô phỏng đúng controls thật: sau confirm, thử tiếp tục sửa phải bị chặn; không ép phát onChange giả vào editor phía sau modal rồi gọi đó là hành vi người dùng. Test phải đi qua action/handler/queue thật, không chỉ tìm chuỗi source hoặc đổi assertion để che lỗi. Probe SQLite DELETE→UPDATE 0 hàng vẫn mô tả hành vi native hiện có; không bắt nó đổi sang upsert để xanh.

Chạy một lượt nhóm frontend editor/modal/shortcut và backend maintenance/journal liên quan trước. Sau đó build/check đúng target bị thay đổi. Chỉ chạy lại hoặc mở rộng khi có source đổi, test thất bại hay phụ thuộc chưa được giải quyết; không lặp full suite sau mỗi patch và không thêm framework/dependency test chỉ để tăng số lượng.

Smoke native: 0 lượt nếu test handler/SQLite đã đủ kiểm chứng; tối đa 1 luồng ngắn trên app/Library QA nếu cần xác minh controls thực tế. Không lặp đăng nhập GitHub, iCloud hay cài/gỡ Agent thật. Nếu công cụ không phát input native thật như vòng trước, ghi chưa kiểm chứng và dừng smoke thay vì lặp AXValue setter; không tính component test là native đạt.

# Điều kiện dừng và bàn giao

Dừng và hoàn nguyên đúng patch nhóm nếu mất text/journal của owner mới, callback cũ thay hoặc giải phóng pending của lượt mới, apply ghi nửa dữ liệu, rollback lệch snapshot, CAS/Agent bytes đổi ngoài plan hoặc guards bị nới. Giữ artifact lỗi và delta ban đầu; không reset/clean toàn worktree. Nếu A không đáp ứng yêu cầu phải mở khóa khi IPC chưa rõ, dừng riêng thiết kế R1 để chốt lại; R2 không phụ thuộc quyết định đó.

Chỉ hoàn tất sau khi acceptance matrix đóng cả R1 và R2 theo hành vi đã duyệt. So sánh trước/sau: R1 chỉ có journal/state UI của đúng owner thay theo thao tác; R2 chỉ thay tên/slug/revision/timestamp/FTS và cờ sync/rescan đã có trong plan. Đối chiếu UUID/group/source/state/CAS/Agent cùng backup checksum, fingerprint và foreign keys. Mọi check phải có source hash, lệnh chạy, kết quả và giới hạn; tổng test xanh không thay thế các assertion dữ liệu này.

Ước lượng sau khi chốt phương án A: khoảng 4–6 giờ cho sửa, kiểm thử tập trung, review và hồ sơ; R1 khoảng 2–3 giờ, R2 khoảng 1–2 giờ, đối chiếu/bàn giao khoảng 1 giờ. Đây là dự kiến kỹ thuật, không phải số đo đã thực thi. Phương án B cần lập lại phần thiết kế R1 trước khi ước lượng.

# Kiểm tra chất lượng bản hiệu chỉnh

Bản hiệu chỉnh đã bổ sung phân loại kết quả IPC, fixture receipt cũ và ma trận nghiệm thu. Anh đã duyệt phương án A và yêu cầu triển khai; kết quả code/test sẽ được ghi riêng, không coi trạng thái hoàn thành lập kế hoạch là đã hoàn thành triển khai.

| Tiêu chí hướng tới 10/10 về kế hoạch | Bản hiệu chỉnh đáp ứng thế nào |
|---|---|
| Đúng phạm vi | Chỉ R1/R2 và caller trực tiếp; không thêm status/cancel/recovery feature, schema hay dependency mới. |
| Đủ thiết kế lỗi và dữ liệu | Phân biệt resolve/native AppError/pending/IPC chưa rõ; owner và journal contract; R2 giữ revision +2, fingerprint, snapshot và rollback. |
| Đủ kiểm chứng | ID nghiệm thu với expected outcome/artifact; receipt thật sinh từ nguồn cũ; không dùng input giả phía sau modal để đánh giá A. |
| Giới hạn và khả năng quay lui | Fail-closed riêng editor khi IPC chưa rõ, không khóa toàn backend; điều kiện dừng và rollback từng patch; 0–1 smoke QA. |
| Sẵn sàng triển khai | Anh đã chọn đề xuất A và duyệt triển khai. Nghiệm thu bằng các artifact/test đã nêu. |

Quyết định sản phẩm đã chốt theo đề xuất A. Implementer chọn chi tiết nhỏ theo contract này; không tự thêm API cancel/status hay cơ chế journal mới.

Mức đầy đủ của tài liệu và mức an toàn ứng dụng là hai đánh giá khác nhau. Sau phê duyệt vẫn phải kiểm chứng để kết luận R1/R2 được sửa và các luồng liên quan giữ đúng hành vi.

# Quyết định triển khai

Đã duyệt triển khai phương án A cùng sửa R2. Không còn câu hỏi chặn công việc; chưa commit/merge/release.
