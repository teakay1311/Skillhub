Mục tiêu là sửa đầy đủ các lỗi đã báo cáo của Skill Hub, giữ các chức năng hiện có và tính nhất quán giữa Library, Agent, backup và kho đồng bộ. Kế hoạch dưới đây mô tả công việc sẽ làm sau khi được duyệt; chưa triển khai code, migration, sửa dữ liệu hay chạy smoke mới.

# Phạm vi đã chốt

Phạm vi chính gồm AG-01…AG-12 trong báo cáo Antigravity ngày 19/12/2026 và GH-R1…GH-R3 trong review kết nối GitHub. Ba GH đã có bốn probe tái hiện; các AG mới được đối chiếu source, phải có fixture xác nhận trước khi sửa. Một mục bị loại sau kiểm chứng phải có lý do và bằng chứng, không ghi là đã sửa.

User đã chốt phạm vi: 15 lỗi chính và xác minh thêm LOW-01…LOW-10. Chỉ sửa một LOW khi có bằng chứng là lỗi của chức năng hiện có; nếu là thiết kế chấp nhận được, không tái hiện được hoặc đòi hỏi tính năng mới thì ghi kết luận và bằng chứng, không tự thêm tính năng. Không còn câu hỏi về việc có đưa 10 LOW vào xác minh; toàn bộ kế hoạch đang chờ duyệt triển khai.

Giữ bốn nguồn GitHub mặc định, tìm repository công khai, kết nối GitHub tùy chọn, Keychain cục bộ, chính sách quota, Library/Agent/linked source, Editor, nhập/xuất, backup/restore, iCloud/thư mục đồng bộ và Thùng rác. Không thêm cách đăng nhập, quyền private repo, Agent adapter, màn hình/tính năng mới; không thiết kế lại sidebar. Commit/merge, phát hành DMG và sửa dữ liệu máy thật không thuộc bước triển khai code của kế hoạch này nếu chưa có yêu cầu riêng.

# Hiện trạng, bằng chứng và checkout triển khai

Baseline đã kiểm tra: main và worktree GitHub cùng HEAD 18e2f1e69872782c64e7d5273247141184971b03. Delta OAuth chưa commit gồm 32 file ở /private/tmp/skillhub-github-connection-refresh. Main chứa tài liệu QA chưa track; không lấy source main làm nền rồi ghi đè delta OAuth.

Sau khi được yêu cầu triển khai, trước mọi edit: ghi nhận lại status/HEAD, khóa manifest source và giữ snapshot khôi phục của delta hiện có. Dùng checkout cô lập kế thừa nguyên delta OAuth; nếu không tạo được checkout mới thì dùng chính worktree được bảo toàn snapshot. Các file giao nhau cần review tích hợp là marketplace.rs, commands.rs, AppContext.tsx, MarketplacePage.tsx, MarketplaceModals.tsx và các bridge dữ liệu. Không checkout/reset hoặc bỏ thay đổi ngoài phạm vi.

Nguồn đối chiếu: docs/qa/antigravity-summary-20261219/antigravity-report.md và provenance.json; docs/qa/github-connection-review-20261219/REPORT.md, findings.json, review-probes.patch và source manifest. Báo cáo Antigravity kiểm tra main; E2E localhost dùng dữ liệu mẫu, không đại diện native/Keychain/iCloud. Kết quả cũ 269 backend, 95 frontend, 5 Worker chỉ là baseline tham khảo, không phải kết quả sau sửa.

# Quy tắc bảo toàn hệ thống và dữ liệu

| Liên kết | Phải giữ đúng sau sửa | Điều kiện thất bại |
|---|---|---|
| Skill → package/CAS → slug/YAML → FTS | UUID bản hiện có, nhóm, tên/mô tả override, source/ref/commit/base hash giữ nguyên trừ trường đúng là phải đổi; slug phải khớp gói mới | Validation/backup/commit lỗi thì không công bố nửa dữ liệu; không làm yếu verifier |
| Skill → installation → consumer → Agent/project/root | Không đổi owner/consumer/physical identity chỉ vì chuẩn hóa chuỗi; không tự ghi đè hoặc gỡ nội dung Agent | Alias thay đích/quyền hết hiệu lực thì chặn ghi, giữ quy tắc symlink hiện có |
| Backup → archive/CAS/checksum → lịch sử | Backup bảo vệ đúng phiên bản trước thay thế; giữ bản sao, tombstone, Thùng rác và checkpoint đang được chính sách bảo vệ | Backup không xác minh được thì dừng thay thế; không xóa backup để làm test qua |
| Workspace/dataset → thao tác → callback | Callback chỉ cập nhật đúng workspace, resource và editor/modal owner; auth generation tách dataset generation | Phản hồi cũ bị bỏ an toàn, không đóng hoặc xóa draft mới |
| GitHub → Keychain → quota/cache | Token không vào DTO/log/SQLite/backup/iCloud; giữ quota theo user/resource và secondary theo origin; cache public vẫn dùng được | Hủy/rotation không rõ kết quả không dùng lại refresh cũ; không vượt cooldown |
| Restore xung đột → Skill mới | Giữ hành vi tạo UUID mới cho bản khôi phục, không đổi UUID/metadata bản gốc | Chỉ commit Skill mới khi package, metadata và FTS đều hợp lệ |

Thứ tự khóa: dùng cơ chế dataset/DB/publication hiện có với thời gian giữ ngắn, kiểm tra lại generation và đích trước ghi; không thêm khóa ngược chiều. Không giữ khóa auth hoặc DB xuyên network await. Các luồng hiện giữ dataset guard qua download chỉ được đổi khi LOW-03 được đưa vào scope và chứng minh lại an toàn publication/cancellation.

# Thiết kế sửa lỗi dữ liệu: AG-01 đến AG-03

## AG-01 — Slug không đồng bộ khi thay gói

Nguyên nhân cần xác nhận: marketplace::download_checked và scanner::scan_adopt cập nhật package_hash nhưng bỏ slug khi name của gói đổi. Điều chỉnh cả hai nhánh replace để lấy slug từ gói đã parse/validate, cập nhật slug + package_hash + source/revision đúng nhánh + FTS trong cùng transaction. Rà sibling caller ở library.rs và transfer.rs để giữ cùng contract, không sửa nhánh đang đúng chỉ để đồng nhất hình thức.

Giữ UUID, nhóm, display_name/description override và owner/consumer; bản cài Agent không tự đổi bytes, chỉ cập nhật trạng thái same/old theo hash như hiện tại. Không thêm ràng buộc slug mới làm hỏng keep-separate. Kiểm chứng hai trường hợp đổi name độc lập qua upstream update và scanner replace; sau đó export/backup → restore và storage migration phải qua verifier, tìm kiếm FTS đúng và các liên kết không đổi.

## AG-02 — Tải vào nhóm không còn hoạt động

Trong download_checked, kiểm tra nhóm còn active ngay trong transaction ở nhánh insert sử dụng group_uuid, sau thời gian chờ download. Nhóm không tồn tại hoặc đã soft-delete trả lỗi validation có thể chọn lại, giữ context thao tác; không tự chuyển nhóm im lặng. Nhánh replace giữ nhóm của Skill hiện có và không bị chặn bởi group input không sử dụng.

Kiểm chứng nhóm bị xóa trong lúc HTTP đang chờ, UUID nhóm giả, nhóm hợp lệ, replace giữ nhóm và keep-separate. Kết quả không có Skill ẩn trong nhóm deleted, không có lỗi FK thô đi thẳng tới người dùng và không xóa draft lựa chọn.

## AG-03 — Replace do trùng tên thiếu backup

Xác định chính xác nhánh replace và Skill active sẽ thay trước khi ghi: chốt workspace/root, target UUID, package hash và revision. Sau khi gói tải về đã đạt validation/risk gate, tạo và xác minh backup theo luồng hiện có; trước transaction commit phải kiểm tra lại đích vẫn đúng UUID/hash/revision. Nếu đích đổi hoặc bị xóa thì dừng và yêu cầu người dùng xem lại, không ghi sang một Skill trùng slug khác.

Áp dụng cho replace từ xung đột tên và upstream update; giữ expected_commit/expected_hash. Backup chỉ tạo một lần cho đúng lần thay thế thực tế; fresh download, keep-separate hoặc validation thất bại không tạo backup thay thế vô ích. Nếu retry đã có backup hợp lệ thì dùng đúng bản đó; nếu đích thực sự đổi cần thao tác mới, không dùng backup của phiên bản khác.

Kiểm chứng replace không explicit UUID vẫn có backup khôi phục được; fail backup không đổi Skill; concurrent edit/rename/delete trước commit bị chặn; cùng một lần retry không nhân backup; keep-separate không ảnh hưởng bản gốc. Không giữ DB lock trong thời gian tạo backup.

# Thiết kế sửa lỗi đồng thời và an toàn: AG-04 đến AG-06

## AG-04 — Watcher ghi ngoài điều phối dataset

Rà watcher.rs cho cả nhánh event và watcher error/overflow, cùng lifecycle migrate/restore/switch_storage trong commands/transfer và scan_cache rescan epoch. Chuẩn hóa physical path trước so sánh self-write theo helper đã xác minh. Callback chỉ ghi qua dataset generation phù hợp và DB lock theo thứ tự hiện có; gọi UI callback sau khi thả DB lock.

Khi không lấy được dataset read guard, giữ một dấu pending/overflow có giới hạn thay vì return làm mất event. Sau khi thao tác độc quyền kết thúc, dùng cơ chế rescan epoch hiện có để yêu cầu quét lại đúng dataset; khi swap root thì rebind watcher và xử lý pending theo generation, không chuyển path/ID cũ sang workspace mới. Rà lifecycle để nguồn cũ không mất dấu thay đổi và nguồn mới không bị gắn dữ liệu của nguồn cũ.

Kiểm chứng lịch event → giữ khóa migration → swap/release có kiểm soát, cả event thường và overflow; sau đó có rescan cần thiết, không ghi nhầm root và không deadlock. Chứng minh self-write không tạo cảnh báo giả chỉ vì /var và /private/var khác chuỗi.

## AG-05 — Đường dẫn chứa .. và alias chưa được xác minh

Rà canonicalize_best_effort, is_symlink_or_escapes_root và các caller source_policy/source_registry/fs mutation. Giải quyết prefix tồn tại bằng filesystem trước, xử lý tail chưa tồn tại theo quy tắc rõ ràng; không thu gọn mù symlink/.. vì làm đổi nghĩa đích thực. Ở boundary ghi/đọc cần quyền, nếu không chứng minh được containment thì chặn an toàn; metadata liên kết vẫn hiển thị theo chính sách hiện có.

Giữ hành vi symlink chỉ đọc và chỉ đọc nội dung trong root đã cấp quyền; không nới allow_sensitive, không đọc ngoài quyền. Không lowercase toàn bộ đường dẫn hoặc tạo lại physical_key/consumer hàng loạt. Test prefix symlink, symlink đứt, .. trong tail, root alias, /var ↔ /private/var và case-sensitivity đúng volume; xác nhận read-only alias hợp lệ không bị chặn nhầm. Không suy output helper thành đã khai thác đọc trái phép.

## AG-06 — Khôi phục bản sao xung đột thiếu tính nguyên khối

Trong cloud_sync::sync_restore_conflict_backup, inspect CAS và kiểm tra hash, parsed/validation_error, safety_reasons trước khi chấp nhận gói. Sau đó transaction gồm store_package_metadata_tx, insert Skill với metadata/source/group theo hành vi restore hiện có, FTS và commit. Giữ fallback nhóm active/Chưa phân nhóm sẵn có ở restore, không áp chính sách AG-02 của download sang restore ngoài ý muốn.

Lỗi giữa bất kỳ SQL/FTS nào rollback toàn bộ; backup gốc còn nguyên, không tạo Skill nửa chừng hoặc tự cài lên Agent. Kiểm chứng CAS còn nhưng thiếu packages metadata, package cảnh báo/không hợp lệ, hash sai, nhóm đã xóa và lỗi SQL/FTS được chèn có kiểm soát. Sau thành công có UUID mới hợp lệ, truy vấn và tìm kiếm được, PRAGMA integrity_check/foreign_key_check qua.

# Thiết kế sửa vòng đời GitHub: GH-R1 đến GH-R3

## GH-R1 — Rotation bị hủy rồi dùng lại refresh cũ

Trong github_auth::authorization, làm rõ trạng thái trước gửi, đang rotation, đã lưu và cần reconnect. Đề xuất giữ một tác vụ rotation do auth sở hữu với single-flight và timeout hiện có, độc lập việc future dataset bị hủy; request sau chờ cùng tác vụ thay vì gửi lại token cũ. Không tạo scheduler hoặc hàng đợi đăng nhập mới.

Trước POST tắt durable auto-restore và bảo đảm bundle cũ không còn được một lượt khác dùng để refresh. Rotation còn chạy thì không có POST thứ hai; thất bại/drop không rõ kết quả hoặc save lỗi thì bỏ bundle cũ trong RAM và chuyển reconnect. Logout/đổi account tăng auth generation trước, kết quả rotation muộn không được ghi lại Keychain/bật preference/cài session. Không giữ auth/DB guard qua network await; giữ namespace Keychain và no-secret logging.

Chuyển probe cancelled_rotation_must_not_retry_old_refresh thành regression đạt: server chỉ nhận một refresh với token cũ. Kiểm thêm logout lúc rotation, save bundle lỗi và refresh song song; trường hợp request caller bị hủy vẫn không làm hỏng quyền sở hữu tác vụ auth hoặc tái sử dụng token đã tiêu thụ. Dùng fake token/Keychain cho failure injection.

## GH-R2 — Invalidation bị đổi thành CANCELLED im lặng

Rà github_runtime::invalidate, error publication trong marketplace_refresh_index_mode, command event và catalogService/stateBridge/AppContext/Settings. Khi 401 làm session reconnect, chặn mọi publication từ lease cũ nhưng vẫn chuyển public auth status mới và tín hiệu reconnect tới UI; không để publication guard che mất nguyên nhân bằng CANCELLED. Các nhánh refresh thất bại khác cũng phải thông báo generation khi auth state đổi.

Phát trạng thái sau khi thả auth/DB lock; frontend chỉ nhận generation phù hợp, detach job/discovery cũ đúng một lần, giữ Library/draft/filter không liên quan. Không ghi lỗi auth cũ vào Library cache, không tạo vòng lặp refresh vì event. Dataset/user cancellation tiếp tục được xử lý riêng, không biến mọi CANCELLED thành popup.

Hai probe native và frontend phải đạt: HTTP 401 → backend reconnect/gen mới → UI cùng generation, có readback/event phù hợp; không còn connected cũ. Test thêm offline không đổi identity, late result của account cũ bị bỏ, và catalog public đã lưu vẫn xem được.

## GH-R3 — Request đang chờ vẫn gửi sau logout

Giữ việc resolve authorization trước khi lấy HTTP/API permit để tránh deadlock khi refresh cần /user. Sau tất cả semaphore await, kiểm tra lease ngay trước dispatch; generation đã đổi thì bỏ request, thả permit và trả cancellation/reconnect đúng ngữ cảnh. Mỗi retry đều phải lặp kiểm tra; không giữ auth lock qua HTTP.

Giữ exact-host/path allowlist, không gửi token tới raw/CDN/custom host hoặc redirect; không thay quota bucket để vượt hạn. Probe giữ hai API permit → disconnect thành công → nhả permit phải ghi nhận zero request với bearer cũ, không chỉ kiểm tra lỗi trả về sau response. Kiểm chứng đổi account, hàng đợi background/interactive và retry 5xx vẫn giữ giới hạn đồng thời.

# Thiết kế sửa UI và state: AG-07 đến AG-12

## AG-07 — Reset Discovery không về danh mục

Trong MarketplacePage/AppContext reset filter, thoát discoveryActive và làm hết quyền sở hữu kết quả discovery đang chờ khi người dùng chọn Xóa bộ lọc. Đồng bộ query, selection/session và local result state theo luồng reset hiện có; không tăng auth generation hoặc đụng catalog đã lưu.

Kiểm chứng query GitHub zero result → Xóa bộ lọc → danh mục mặc định xuất hiện; response discovery cũ về sau không đưa UI lại màn trống. Bộ lọc thường, pagination, tìm local và tải/chi tiết Skill vẫn đúng.

## AG-08 — Agent Edit chặn Global quá rộng

Đối chiếu CoreModals agentEdit với agents.rs: frontend chỉ chặn thay Global root khi có bản cài Global managed/adopted đúng phạm vi mà backend đang bảo vệ. Bản cài Project hoặc unmanaged không tự trở thành lý do khóa Global. Backend vẫn là nơi kiểm tra quyền, đường dẫn và dữ liệu mới nhất trước lưu.

Kiểm chứng Agent chỉ Project, chỉ unmanaged, có managed Global, cùng nhóm bản cài hỗn hợp và có thay đổi installation trong lúc modal mở. Không đổi UUID Agent/Project, không di chuyển bản cài hay tự gỡ root cũ.

## AG-09 — Callback phím tắt dùng state cũ

Trong guard/discard callback cho Escape và Cmd/Ctrl+K, đọc stateRef.current lúc thực thi và đối chiếu owner snapshot của editor/workspace đã xin xác nhận. Nếu owner đã thay thì hủy callback cũ an toàn; không chỉ thay s bằng stateRef.current rồi vô tình đóng editor mới. Giữ focus đích đúng khi hành động thực sự hoàn tất.

Kiểm chứng mở xác nhận → library/sync event thay AppState → xác nhận bỏ thay đổi của đúng editor vẫn đóng/điều hướng được. Chuyển workspace/editor khác rồi response cũ về không làm mất draft mới; cancel giữ nội dung và phím tắt/focus trap hiện có.

## AG-10 — Discard draft không xử lý thất bại

Biến confirmDiscard thành luồng chờ native editorDiscardDraft hoàn tất trước khi xóa editor/draft UI và chạy pending navigation. Theo dõi đúng workspace/skill/editor owner và chặn double-submit của lần discard đó. Lỗi thì giữ bản nháp và recovery, hiển thị thông báo có thể thử lại; không nuốt lỗi bằng catch rỗng.

Rà mọi caller discard, close editor và guard để không có hai cách xử lý trái nhau. Kiểm chứng busy/IPC lỗi không unhandled rejection, không mất draft/recovery; thành công mới tiếp tục điều hướng một lần. Response cũ không xóa draft hoặc modal mới.

## AG-11 — Wizard đồng bộ bật lại sau hủy

Trong cloudConnect, kiểm tra token/workspace/modal owner sau từng await có thể bị hủy, đặc biệt sau refreshFromBackendInternal. Catch/finally chỉ cập nhật message/busy của chính lượt còn sở hữu, không tắt busy của lượt khác hoặc ghi lên draft mới. Rà nút đóng và Escape cùng quy tắc.

Nếu kết nối thư mục đã commit trước khi người dùng đóng wizard, việc đóng chỉ hủy bước giao diện tiếp theo; không tự disconnect hoặc xóa kho đã tạo. Metadata kết nối đã commit vẫn được reconcile qua luồng trạng thái hiện có nhưng không tự bật cloudFirst. Kiểm chứng hủy trước chọn thư mục, sau connect, trong readback và đổi workspace.

## AG-12 — Khóa theo draft chung nuốt thao tác khác

Trong runBackendInternal và các caller Settings/trash/mpRepos/cloudBackups, tách identity chống trùng theo action/resource/row đúng nhu cầu. Cùng đích vẫn serialize hoặc disable busy rõ ràng; tác vụ độc lập không bị return null im lặng do chung object draft. Không bỏ các dataset/sync/publication lock đang bảo vệ dữ liệu.

Chỉ bổ sung busy/error feedback cho controls bị ảnh hưởng; không viết framework scheduler hay cho phép mọi mutation chạy song song. Kiểm chứng hai dòng độc lập đều được xử lý hoặc hiển thị busy có thể thao tác lại, double-click cùng dòng chỉ một mutation, hai thao tác xung đột cùng resource không vượt khóa, và completion không đóng modal mới.

# Xử lý dữ liệu đã lệch trước bản sửa

AG-01 có thể để lại slug khác name trong package hiện hữu. Công cụ repair_local_data.rs hiện chỉ có Rename display_name, Reindex, RemoveOrphan, InvalidateCache; không được gọi các mục này như thể đã hỗ trợ sửa slug. Không tự chạy repair/migration SQL hoặc đổi CAS/package để làm verifier qua.

Khi triển khai, kiểm tra fixture dữ liệu lệch và bảo đảm bản sửa ngăn phát sinh thêm. Nếu xác nhận cần sửa dữ liệu cũ, chuẩn bị phần sửa hẹp trong công cụ bảo trì hiện có theo audit → plan → apply → rollback, không thêm UI sửa dữ liệu mới: chỉ sửa slug khi package/CAS đã xác minh hash, YAML hợp lệ và UUID/hash/revision khớp snapshot được duyệt; không đoán package hoặc đổi nội dung CAS. Kiểm tra và cập nhật FTS/metadata thật sự phụ thuộc trong transaction, áp revision và dirty/paused sync theo quy tắc bảo trì hiện có để máy khác không ghi đè lại trạng thái cũ.

Trước apply phải có bản sao offline DB/CAS giữ nguyên bytes, checksum và receipt phục hồi; dữ liệu đã lệch không được làm yếu verifier của backup chuẩn để tạo bản sao giả hợp lệ. Dry-run, apply lặp, stale revision/hash, fail giữa transaction và rollback có writer mới đều phải được thử trên fixture; bản sửa đã thay đổi sau apply thì rollback từ chối ghi đè và báo rõ. Chỉ chuẩn bị nhánh bảo trì này khi có bằng chứng lỗi cũ thực sự cần xử lý, không tạo công cụ tổng quát.

Với dữ liệu máy thật, bàn giao danh sách cặp UUID/hash/slug/name và thay đổi đề xuất để user duyệt riêng trước khi mở/apply sửa. Không đưa dữ liệu thật vào QA mặc định hoặc tự chạy maintenance sau nâng cấp. Báo cáo hoàn tất phải tách code đã sửa với số bản ghi cũ đã/chưa được xử lý; không coi dữ liệu cũ đã được sửa chỉ vì code mới đúng.

# Phân loại 10 điểm LOW — đã chốt đưa vào xác minh

| ID | Cần xác minh | Nếu được xác nhận và đưa vào sửa |
|---|---|---|
| LOW-01 | Import ZIP có thực sự đọc danh sách Skill lặp theo từng mục và gây tăng chi phí | Reuse snapshot phù hợp trong lần inspect; giữ recheck freshness khi commit, không đổi thuật toán conflict |
| LOW-02 | Đọc Markdown quá cỡ trước kiểm tra giới hạn | Dùng đọc có giới hạn với trần sẵn có và kiểm lại lúc đọc; không chỉ metadata check rồi vẫn đọc vô hạn; giữ parse/risk gate |
| LOW-03 | Dataset guard qua HTTP có gây chặn migration/restore ngoài hợp đồng hiện có | Chỉ thay khi có repro; stage/network ngoài khóa rồi publication kiểm generation. Rà spawn_blocking không bị drop nhưng vẫn chạy, không tháo guard đơn thuần |
| LOW-04 | Case-sensitive root match sai trên volume APFS không phân biệt hoa/thường | Dùng identity/volume semantics hiện có, không lowercase path toàn hệ thống |
| LOW-05 | Test flock flaky thật do fixture song song | Sửa isolation/retry của fixture theo chuẩn hiện có; không đổi production retry chỉ để xanh test |
| LOW-06 | Phát hiện Agent thất bại bị nuốt lỗi | Dùng thông báo lỗi hiện có; giữ scan results và không thêm Agent adapter |
| LOW-07 | Preview file IPC muộn mở nội dung Skill cũ | Owner check workspace/skill/file/request; bỏ response cũ, giữ cache an toàn và thông báo đúng |
| LOW-08 | UI license NOASSERTION lệch backend REVIEW_REQUIRED | Đồng nhất nhãn/confirmation với backend, giữ backend gate, không nới quyền hoặc bỏ xác nhận |
| LOW-09 | Validation banner cũ tồn tại sau khi sửa field | Chỉ clear lỗi của dữ liệu/request đã hết hiệu lực, không xóa lỗi còn liên quan hoặc bỏ validation |
| LOW-10 | Sidebar overlay có thực sự làm thao tác thiết yếu không dùng được | Nếu chỉ là thiết kế thì Không cần sửa; nếu có repro che mất thao tác thì sửa tối thiểu theo layout hiện có, không redesign |

Mỗi LOW kết thúc bằng một trong các trạng thái: không cần sửa với bằng chứng, cần sửa trong phạm vi với test, hoặc cần thông tin/thiết bị để xác minh. Không biến quan sát chưa có repro thành lỗi đã chứng minh; không đưa đề nghị tạo Skill mới hoặc thêm Thùng rác vào sidebar thành tính năng của đợt này.

# Thứ tự thực hiện và phụ thuộc

| Đợt | Công việc sau khi được duyệt | Kết quả và cổng qua đợt |
|---|---|---|
| 0 | Khóa baseline/delta; dựng fixture tối thiểu cho AG; dùng lại probe GH; xác minh LOW theo phạm vi đã chốt | Danh mục ID, bằng chứng thất bại trước sửa, manifest/checkout/rollback; chưa thay dữ liệu thật |
| 1 | AG-01/02/03 cùng contract replace; AG-06 restore nguyên khối | Backup–package–Skill–FTS nhất quán, lỗi giữa chừng không để dữ liệu nửa vời |
| 2 | AG-04 watcher/dataset và AG-05 path policy | Event không mất, root/alias/quyền không đổi ngoài dự kiến; khóa không deadlock |
| 3 | GH-R1/R2/R3 | Rotation/cancel/logout/UI generation đúng cùng một contract; bốn probe GH qua |
| 4 | AG-07…AG-12; LOW được xác nhận là lỗi hiện có, ghép cùng nhóm nếu chung nguyên nhân | UI owner và khóa resource thống nhất, draft/recovery giữ được; không mở rộng flow |
| 5 | Một lượt regression tích hợp, một smoke QA gọn khi cần, review diff/evidence | Ma trận không còn lỗi chưa xử lý trong scope; bàn giao thay đổi và giới hạn, chưa tự phát hành |

AG-04/05 và GH-R1 phải được kiểm tra giao điểm dataset cancellation trước đợt UI cuối. Nếu một repro phủ nhận nguyên nhân ban đầu, dừng bản sửa của mục đó, cập nhật nguyên nhân/bằng chứng và chỉ tiếp tục trong chức năng hiện có; không áp bản vá dựa trên giả định cũ.

# Ma trận kiểm chứng và giới hạn smoke

| Nhóm | Kiểm chứng tối thiểu có ý nghĩa | Bằng chứng phải giữ |
|---|---|---|
| AG-01/02/03/06 | Fixture replace/upstream/scanner rename, group soft-delete giữa download, collision replace backup, lỗi SQL/FTS/CAS; backup→restore/migration | So sánh UUID/group/source/hash/revision/FTS/Agent bytes trước sau; checksum backup; integrity_check=ok, FK=0 |
| AG-04/05 | Barrier/interleave watcher↔swap và temp filesystem paths/symlink/..; lỗi watcher | Rescan epoch/pending đúng generation, không ghi root cũ vào root mới, không vượt quyền, không mất event |
| GH-R1/R2/R3 | Dùng lại ba Rust probe và một frontend probe; concurrency/save/delete failure mocks hiện có | Một POST refresh cũ tối đa; 0 request đã chờ gửi bearer cũ sau disconnect; backend/UI generation đồng nhất; không token trong DTO/backup/log |
| AG-07…AG-12 | Deferred IPC + mounted UI/contract test cho reset, Agent ownership, state refresh, discard failure, wizard cancel và hai action | Không unhandled rejection, không mất draft/recovery, không popup cũ, đủ mutation đúng resource và focus đúng |
| Luồng liên quan | Existing unit/regression cho Library, install/update/uninstall, linked source, trash/tombstone, export/import, backup, folder sync/checkpoint và Marketplace cache/ETag/quota | Test theo đúng source manifest cuối; diff giải thích các thay đổi ngoài file lỗi nhưng cùng caller/contract |

Sau khi test tập trung qua, chạy một lượt frontend suite, backend regression phù hợp và build/check ở checkout cuối. Worker chỉ chạy lại khi auth/contract của Worker chịu ảnh hưởng; không deploy Cloudflare. Bài ignored/benchmark/live GitHub/gói cực lớn không tự bật; mọi test không chạy phải có lý do. Nếu test đỏ do môi trường, ghi riêng và xác minh điều kiện cần, không sửa production để che lỗi fixture.

Smoke tối đa một phiên native QA tích hợp khoảng 15–20 phút, dùng Library và Agent roots tạm: mở dữ liệu → tải/thay Skill + kiểm backup → xem đúng linked state/khôi phục → kiểm discovery và đồng bộ state → ngắt/mở lại phiên nếu auth thực sự cần xác minh. Không lặp sign-in khi mocks/probe đã chứng minh thay đổi; không chờ token thật hết hạn hoặc revoke thật để ép lỗi. Không nối iCloud thật, không gỡ/cài vào Agent thật. Browser mock chỉ bổ trợ UI.

Nếu không có môi trường native/credential phù hợp, ghi chưa kiểm chứng và dừng tuyên bố hoàn tất phần đó; không lấy test mẫu thay bằng chứng native. Lỗi kiểm thử mới chỉ chạy lại nhóm bị ảnh hưởng, sau đó kiểm tra lại tích hợp khi source đã thay; không lặp smoke toàn ứng dụng sau mỗi patch.

# Điều kiện dừng, quay lui và bàn giao

Trước triển khai giữ manifest/snapshot delta đang có, ghi patch riêng từng nhóm thay đổi và dùng QA roots riêng. Không reset/clean toàn worktree. Trong QA, dùng DB snapshot/backup trước các thử nghiệm mutation; hoàn nguyên bằng bản sao đã kiểm chứng khi không có writer, không chép SQLite đang chạy hoặc để WAL dở dang.

Dừng nhóm sửa nếu thấy UUID/owner/consumer thay ngoài ý muốn, backup mất/không restore được, dữ liệu nửa transaction, đọc/ghi vượt root, deadlock, callback cũ xóa draft mới, token vào log/DTO hoặc gửi sai host. Hoàn nguyên đúng patch nhóm đó, giữ delta OAuth gốc và artifact chẩn đoán; không xóa report, package, lịch sử hoặc tombstone để làm test qua.

Hồ sơ bàn giao gồm ID lỗi → thay đổi/caller → test trước/sau → kết quả dữ liệu → diff/manifest → giới hạn. Mọi ID chính phải có bằng chứng sửa đạt hoặc bằng chứng loại khỏi lỗi; LOW theo phạm vi đã chốt. Các failure case mới được giữ làm regression, không chỉ báo tổng số test xanh. Không ghi hoàn tất nếu còn lỗi xác nhận trong scope hoặc cần native verification chưa thực hiện.

# Tự kiểm tra chất lượng và ước lượng

| Tiêu chí sẵn sàng kế hoạch | Bản điều chỉnh đã bổ sung | Điều kiện còn phải đáp ứng |
|---|---|---|
| Đủ phạm vi | 15 đặc tả chính và 10 mục triage riêng, giới hạn không thêm tính năng | Đã chốt 15 lỗi chính + xác minh 10 LOW; chờ duyệt triển khai toàn kế hoạch |
| Đủ căn cứ | Phân biệt probe GH, static AG, E2E mẫu, baseline và delta | Tái hiện AG ở đợt 0, không tự gọi là đã kiểm chứng runtime |
| Đủ chi tiết triển khai | File/caller, behavior, lỗi thất bại, phụ thuộc và test cho từng ID | Hiện thực sau phê duyệt; cập nhật nếu repro đổi nguyên nhân |
| Đủ bảo toàn dữ liệu | Contract UUID/CAS/FTS/backup/Agent, event/owner/generation, dữ liệu cũ và rollback | Đối chiếu snapshot và kiểm chứng bằng fixture/native QA |
| Đủ nghiệm thu | Ma trận evidence, điều kiện dừng và giới hạn một smoke | Không quy điểm tài liệu thành bảo đảm ứng dụng không còn lỗi |

Ước lượng triển khai kỹ thuật cho phạm vi đã chốt: khoảng 16–24 giờ làm việc cho 15 mục chính, gồm repro, sửa, kiểm thử và review; triage 10 LOW thêm khoảng 2–4 giờ. Nếu LOW được xác nhận cần sửa đáng kể hoặc AG lộ nguyên nhân khác, cập nhật ước lượng theo bằng chứng trước khi tăng phạm vi. Đây là dự kiến, không lấy ước lượng ngắn trong báo cáo Antigravity làm cam kết.

Đây là bản kế hoạch chi tiết để xét duyệt, đã thay bản brief định hướng từng chấm 5/10. Phạm vi đã được user chốt đầy đủ. Mục tiêu chất lượng là người triển khai có đủ đặc tả về dữ liệu, xử lý lỗi, kiểm chứng và giới hạn; điều này không thay cho bằng chứng thực thi sau sửa. Chỉ bắt đầu khi user yêu cầu triển khai phạm vi đã chốt.
