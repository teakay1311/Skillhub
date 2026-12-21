# Triển khai R1/R2 kết nối GitHub — 19/12/2026

**Đã triển khai R1/R2 theo kế hoạch được duyệt, gồm targeted Connect/Cancel và hòa giải auth readback/bootstrap. Hai regression gốc đỏ trước sửa, xanh sau sửa.** Kiểm chứng mới đạt ở các tầng nêu dưới đây; chưa thay ứng dụng đang cài hoặc phát hành.

## Nguồn, phê duyệt và phạm vi

- Người dùng đã duyệt kế hoạch cùng phương án `intentId`/`expectedGeneration`, sau đó yêu cầu “Hãy triển khai kế hoạch”. Toàn văn đầu vào được lưu tại [approved-plan.md](approved-plan.md), không phải ghi chú trỏ lại hội thoại.
- Source: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`.
- Snapshot trước sửa gồm 351 file, khớp manifest của vòng review. Vòng này sửa đúng 6 file; 345 file khác giữ nguyên byte. [change-scope.json](change-scope.json), [source-integrity.json](source-integrity.json), [implementation.patch](implementation.patch).
- Không thêm command, dependency, schema, migration hoặc quyền GitHub. Giữ dịch vụ OAuth/Cloudflare, quota, nguồn GitHub và các nghiệp vụ Library/Agent/installer/sync/maintenance. Chưa commit, merge, build DMG, push, deploy hoặc thay bản cài.

## R1 — Hủy theo đúng lượt đăng nhập

`github_auth.rs` lưu active intent và tập pending-cancel chỉ trong RAM. Hai command hiện có nhận cặp optional args đã duyệt; caller không truyền args vẫn dùng đường legacy. Wrapper TypeScript giữ đúng camelCase, có test đi tới biên `window.__TAURI_INTERNALS__.invoke`.

Targeted Cancel tới trước first poll được giữ cho đúng UUID/generation, không đổi status/token/preference/Marketplace lease. Connect kiểm pending/generation trước cạnh tranh serializer và kiểm lại khi đăng ký active ID + Notify + Lease trong cùng SESSION write lock, trước await/spawn đầu tiên.

Owned task dùng lại đúng handle và giữ EXCLUSIVE tới hết commit/cleanup. Cleanup kiểm identity của handle; Hủy/logout không thể làm task đăng ký lại hoặc khôi phục phiên cũ. Các nhánh tăng generation dọn pending cũ. Pending tối đa 16 ID, ID lặp không chiếm chỗ; tràn/sai cặp/future generation trả lỗi có cấu trúc, không ACK mất tín hiệu.

AppContext giữ cặp ID/generation trong operation hiện có qua remount và retry Cancel. Hủy khi còn chuẩn bị status, chưa gửi Connect, chỉ dừng ý định cục bộ; không phát IPC Connect muộn. Sau Cancel ACK, UI vẫn chờ invocation Connect gốc terminal trước khi bỏ trạng thái đang Hủy.

| Chứng cứ | Trước sửa | Sau sửa |
|---|---|---|
| Probe gốc sau first poll/trước owned task | `handle_before_cancel=false`, generation 0→0, browser callback vẫn chạy | Handle đã đăng ký; generation 0→1; browser không chạy; CANCELLED |
| Targeted Cancel trước native first poll, không event | Chưa có contract ở bản cũ | `event_hints=0`, `browser_calls=0`, `http_calls=0`, `credential_saves=0`; lease giữ nguyên |
| Nhầm/trễ/lặp/capacity | Chưa có cơ chế phân biệt lượt | Wrong/stale ID giữ lượt khác; duplicate idempotent; 16/17 trả đúng kết quả; generation dọn pending |
| Bỏ chờ/setup/logout/late commit | Các hàng rào cũ cần giữ | Regression mới và cũ đạt; serializer giữ tới cleanup, không tái tạo phiên sau logout |

Log: [r1-before.log](r1-before.log), [auth-verified.log](auth-verified.log).

## R2 — Hòa giải auth trước bridge, giữ dữ liệu public khi status lỗi

`reconcileReadbackAuth` trong AppContext xét auth thật của envelope trước khi merge, đưa hint khác generation/state/subject qua coordinator status hiện có. Snapshot/event không tự trở thành canonical. Fingerprint được đánh dấu đã thử trước await và dùng lại trong cả chuỗi queued read, kể cả khi lần đọc status lỗi.

Readback/bootstrap truyền canonical hoặc undefined vào DTO trước bridge. Khi chưa có canonical và status lỗi, Library/public catalog hợp lệ vẫn render, auth chưa xác định và Settings hiện readError. Catalog success vẫn chỉ mang nghĩa dữ liệu index đã cập nhật; không đổi thành network failure giả vì status phụ lỗi. CANCELLED tiếp tục trả skipped.

Generation/identity đổi thật mới invalidate discovery/networkError và xếp đọc lại catalog. Trước snapshot đầu tiên không tạo catalog readback thừa; khi lần đầu xác nhận auth sau bootstrap đã thất bại, cảnh báo của phiên chưa xác định được dọn và dữ liệu được hòa giải lại. Status-only cùng generation giữ discovery.

Mọi await mới có kiểm lifetime/request ID/workspace/root/catalog revision. Readback có thể chờ status, nhánh status xếp readback bằng fire-and-forget nên không chờ vòng. Khi Library đổi trong lúc đang chờ, snapshot cũ bị bỏ và lượt mới đã queued được phục vụ. Bootstrap vẫn tiếp tục recovery/subscription sau khi chuyển qua một lượt đọc mới hợp lệ.

| Chứng cứ | Kết quả mới |
|---|---|
| Probe AppProvider + catalogService thật, không có event | Cả CANCELLED và GITHUB_RECONNECT cập nhật native/UI thành reconnect/2 |
| Auth đổi trong catalog đã có snapshot | 1 status read, 2 data reads tổng cộng, 0 network refresh |
| Burst trùng khi status đang chờ | 1 inflight, tối đa 1 dirty follow-up trong burst ổn định |
| Queued cùng hint bị lỗi | 1 lần thử status cho chain, không tự retry; giữ canonical/cache và readError |
| Bootstrap chưa canonical/status lỗi | Public Skill/group vẫn có; auth undefined; không modal lỗi nền hoặc polling |
| Same-generation, delayed event, unmount, Library swap | Không hồi sinh auth cũ, không apply snapshot sai owner hoặc reset discovery sai |

Log: [r2-before.log](r2-before.log), [frontend-all.log](frontend-all.log). Các assertion dùng owner/provider và callback readback thật, chỉ giả lập biên IPC.

## Kiểm chứng cuối trên source mới

| Kiểm tra | Kết quả | Log |
|---|---|---|
| Toàn bộ frontend, 14 file | **150/150**; gồm 29 case auth follow-up | [frontend-all.log](frontend-all.log) |
| Native auth | **14/14** | [auth-verified.log](auth-verified.log) |
| Native GitHub transport, gồm 401 và queued logout | **8/8** | [runtime-verified.log](runtime-verified.log) |
| TypeScript + Vite build | Đạt | [build-verified.log](build-verified.log) |
| Rust all-targets check | Đạt | [cargo-check.log](cargo-check.log) |
| Whitespace diff check | Đạt | [diff-check.log](diff-check.log) |

Không cộng các lượt test lặp hoặc subprocess con vào số test đạt. Đây là 22 test native thuộc phạm vi liên quan, không phải tuyên bố chạy lại toàn bộ backend. Không lặp 100 MiB, maintenance hay Worker unit tests vì các phần đó không đổi; hash được đối chiếu. Không chạy benchmark/live contract hoặc smoke UI native; **smoke=0**.

### Dữ liệu liên kết

Fixture bắt đầu trước login, có 1 group tùy chỉnh, 1 Skill revision 4, 1 CAS package gồm SKILL.md và file phụ, 1 bản cài giả, 1 consumer và 1 editor draft. Bảng agents thực tế có 6 hàng gồm registry được helper seed và Agent QA; không có thao tác quét/cài vào Agent thật. JOIN Skill→group/package, installation→Skill và consumer→Agent/installation trả 1 quan hệ đầy đủ.

Đã so rows và bytes ở 8 checkpoint: login, rotation, restore, save failure, commit join failure, delete failure, logout, cancel. UUID/revision/group/state/package hash, Agent config, installation/consumer, editor journal, CAS và file bản cài giữ nguyên. `integrity_check=ok`, `foreign_key_errors=0`. [data-before-after.json](data-before-after.json).

Credential/preference giả thay đổi theo kết quả auth như dự kiến; không đưa chúng vào bất biến nghiệp vụ. Test vẫn kiểm DTO, backup ZIP, preference/quota files không chứa token giả. Không suy ra đã kiểm thử iCloud nhiều máy, OS Keychain thật hoặc filesystem/permissions của Agent thật từ fixture này.

## Những lỗi trong quá trình kiểm tra đã được xử lý

- Hai log `*-before.log` đỏ là lỗi sản phẩm đã được tái hiện trước sửa, không phải lỗi còn mở.
- Lượt frontend focused đầu có hai test cũ gọi Connect rồi Hủy ngay trong lúc metadata chưa xác nhận; hành vi mới đúng là chưa phát Connect. Đã seed status trước hai case kiểm native finalization, giữ assertions và thêm case riêng xác nhận local preparation không phát IPC.
- Một test wrapper thử spy vào ESM export `invoke` bị từ chối vì namespace không configurable. Đã kiểm ở biên invoke thực của Tauri qua window stub, gồm default args và casing; không thay code sản phẩm để chiều harness. Log lỗi được giữ.
- Đã bổ sung case queued Library change và khôi phục auth sau bootstrap lỗi, kiểm các nhánh ownership/fallback mới. Kết quả cuối không còn test thất bại trong các bộ đã chạy.

## Bàn giao và giới hạn

Ma trận từng yêu cầu/case/log nằm trong [acceptance-matrix.json](acceptance-matrix.json); [CHECKS.md](CHECKS.md) ghi lệnh chạy lại và [summary.json](summary.json) ghi kết quả máy đọc được. Bản này là triển khai và tự kiểm chứng; chưa có vòng open-code-review độc lập mới sau sửa.

Kết nối Pages ở lượt triển khai trả `page_read_forbidden` cho cả Page và comments. Tiếp tục theo bản đầy đủ đã được duyệt và chỉ thị triển khai trong hội thoại; không đổi quyền, tạo Page thay thế hoặc tự ý mở phạm vi. Chưa đồng bộ kết quả triển khai vào Page kế hoạch: [page-access.json](page-access.json).

SESSION chờ OS persistence vẫn là giới hạn đã duyệt. Các test dùng child process, fake credential store và loopback; không đăng nhập, gọi OAuth Worker live, dùng Keychain/Library/Agent/iCloud thật hoặc thay ứng dụng đang chạy.

Chứng cứ gọn được sao vào `docs/qa/auth-r1-r2-implementation-20261219/` của dự án với SHA256SUMS. Snapshot nguồn đầy đủ và patch hoàn tác giữ tại `/private/tmp/skillhub-auth-r1-r2-implementation-20261219`; chỉ hoàn tác đúng delta R1/R2, không reset toàn bộ worktree hoặc bỏ các sửa cũ.
