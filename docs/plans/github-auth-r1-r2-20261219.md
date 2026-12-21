# Sửa R1 và R2 trong kết nối GitHub của Skill Hub

Bản kế hoạch chính: https://chatgpt.com/space/page_326e604118a88191b022a2cb0fc28db1

Ảnh chụp kế hoạch đã được người dùng duyệt, sequence 4. Lập kế hoạch hoàn tất; chưa bắt đầu sửa code.

Khắc phục trọn hai lỗi R1/R2 trong phạm vi kết nối GitHub hiện có: Hủy nhắm đúng lượt đăng nhập, kể cả khi lệnh Connect chưa bắt đầu chạy; Marketplace hòa giải phiên GitHub qua một owner duy nhất và tiếp tục dùng được dữ liệu công khai khi đọc status thất bại. Chưa sửa code, chạy test hoặc triển khai.

# Phạm vi, căn cứ và quyết định đã duyệt

Giữ nguyên chức năng, giao diện thao tác, nguồn GitHub, OAuth/Cloudflare, quyền GitHub, quota, Keychain policy, Library, CAS, installer và đồng bộ. Không thêm command, dependency, database schema hoặc migration.

**Phương án đã duyệt để sửa đủ R1:** bổ sung cặp tham số tùy chọn `intentId` và `expectedGeneration` vào đúng hai command IPC nội bộ đang có: `github_connect`, `github_cancel_connect`. Đây là thông tin nối đúng lượt Connect–Cancel giữa giao diện và native; không phải tính năng, credential hoặc quyền truy cập mới. Người dùng đã duyệt kế hoạch và phương án này trong hội thoại. Contract chi tiết dưới đây là phương án đã chốt.

Source triển khai: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Giữ toàn bộ thay đổi cũ ngoài delta R1/R2. Manifest 351 file vẫn khớp lượt review tại thời điểm chỉnh kế hoạch.

| Căn cứ | Điều đã biết | Phần chưa được coi là đã kiểm thử |
|---|---|---|
| R1 | Probe đã chứng minh Cancel sau first poll nhưng trước owned task bị mất. | Code sửa mới chưa được thực thi. |
| Thứ tự IPC của R1 | Tauri macros 2.8.1 bọc lời gọi command async trong respond_async_serialized; command Cancel hiện là sync. Vì vậy thứ tự gọi JS không chứng minh thứ tự bắt đầu chạy native. | Cần regression điều khiển lịch chạy cho Cancel trước native first poll, không dựa vào event. |
| R2 | Probe dùng AppProvider + catalogService thật đã chứng minh readback reconnect/2 bị ghi đè bằng connected/1. | Cần kiểm lại các nhánh bootstrap, status IPC lỗi và số lượt đọc sau sửa. |

Chứng cứ review nằm trong `docs/qa/auth-followup-review-20261219/` của dự án. Đọc hạ tầng Tauri là phân tích nguồn, không phải một lần smoke native. Không lấy kết quả test cũ làm kết quả của bản sửa tương lai.

Giới hạn đã duyệt được giữ: SESSION khóa qua OS persistence, nên status/cancel/disconnect có thể chờ Keychain chậm. Không hứa đóng cửa sổ trình duyệt đã mở hoặc hủy một OS save đang chạy ngay lập tức.

# 1. R1 — Hủy theo đúng lượt, không phụ thuộc event

Hai thời điểm đều phải được xử lý: **Cancel trước native Connect first poll** và **Cancel sau registration nhưng trước owned task chạy**. Chỉ đưa registration lên trước spawn giải quyết được thời điểm thứ hai.

1. **Frontend gắn identity vào operation hiện có.** AppContext tạo một UUID cho lượt Connect, chụp generation đã được coordinator xác nhận và gửi cùng cặp giá trị cho Connect/Cancel. Giữ cặp này qua Settings remount, không tạo state auth riêng trong Settings. Nếu đang chuẩn bị status mà chưa gửi Connect, Hủy dừng ý định cục bộ và không gửi Connect sau đó.

2. **Native ghi nhớ Hủy đến sớm cho đúng identity.** Trong SESSION, giữ active intent và tập pending-cancel theo generation, chỉ trong RAM. Targeted Cancel chưa thấy đúng active handle thì ghi nhận cặp id/generation; không đổi status, generation, token, preference hoặc lease Marketplace. ACK lúc này nghĩa là native đã giữ tín hiệu, không phải invocation Connect đã kết thúc.

3. **Connect kiểm tín hiệu trước side effect.** Kiểm generation và pending-cancel trước khi bắt đầu lượt; sau khi có EXCLUSIVE, kiểm lại rồi cùng một SESSION write lock đăng ký active ID + Notify + Lease. Nếu đã Hủy hoặc generation không còn khớp, trả CANCELLED mà không bind listener, HTTP, mở browser hay lưu credential. Không tách chụp Lease và đăng ký handle thành hai giao dịch có thể bị logout chen giữa.

4. **Dùng một handle đến terminal.** connect_inner nhận lại đúng Lease/Notify, không tạo/gắn lại handle sau Hủy. Giữ kiểm tra trước session POST, browser, exchange và commit. Publish hint sau khi thả SESSION; EXCLUSIVE tiếp tục được owned task giữ tới hết persistence và cleanup, kể cả bên gọi bỏ chờ.

5. **Giữ an toàn khi trễ/lặp/lỗi.** Active Cancel chỉ hủy đúng identity; Cancel cũ không được hủy lượt mới. UI giữ trạng thái đang Hủy tới khi invocation Connect gốc terminal; lỗi IPC giữ nguyên khả năng thử lại đúng lượt, không báo thành công giả hoặc tạo ID mới khi retry.

## Contract IPC đề xuất

`intentId` và `expectedGeneration` là một cặp: thiếu một trường, ID sai định dạng, hoặc generation ở tương lai thì trả lỗi validation có sẵn. Tái sử dụng API UUID đang dùng và crate uuid hiện có; không thêm thư viện. Không log hoặc lưu cặp này vào Library/Keychain/sync.

| Tình huống | Native phải làm | Status/generation/lease |
|---|---|---|
| Không truyền cặp tham số, không có login active | Giữ hành vi legacy idle no-op | Giữ nguyên |
| Targeted Cancel đúng generation, Connect chưa đăng ký | Ghi pending ID một lần; lặp cùng ID không chiếm thêm chỗ | Giữ nguyên |
| Connect mang ID đã pending-cancel | Tiêu thụ tín hiệu, kết thúc CANCELLED trước side effect | Không đăng nhập/lưu phiên |
| Targeted Cancel khớp active ID | Take đúng handle, đổi generation một lần, notify; dọn pending của generation cũ | Dùng quy tắc active cancel hiện có |
| Targeted Cancel không khớp active ID | Không chạm active khác; chỉ ghi pending cho đúng cặp hợp lệ | Không ảnh hưởng lượt khác |
| Connect mang generation cũ | Trả CANCELLED, không đăng ký lượt mới | Giữ phiên mới |
| Cancel mang generation cũ | No-op có kiểm soát, không tác động phiên/lượt mới | Giữ nguyên |

Pending-cancel có giới hạn **16 ID khác nhau cho mỗi generation**. Khi đầy, ID mới phải nhận lỗi rõ qua AppResult; không ACK rồi bỏ tín hiệu và không đẩy ID còn hiệu lực ra ngoài. ID trùng vẫn được nhận. Khi generation đổi, các ID cũ được dọn vì mọi Connect cũ đã bị expectedGeneration chặn; không dùng TTL có thể hết hạn rồi làm request trễ sống lại.

Không đổi kiểu status DTO, event hoặc nghĩa legacy cancel khi idle. Command Cancel có thể trả AppResult<()> thay vì unit để phản ánh lỗi validation/capacity; đường thành công frontend vẫn nhận void. Caller legacy không có cặp tham số vẫn được hỗ trợ; giao diện mới dùng targeted contract cho operation nó sở hữu. Sau khi mất toàn bộ provider, Hủy một native login đã active tiếp tục dùng đường legacy hiện có.

# 2. R2 — Một canonical owner, fallback cụ thể khi status lỗi

Sửa cả `refreshFromBackendInternal()` và bootstrap trong AppContext. Auth lấy trực tiếp từ `envelope.data` chỉ là hint; không dùng auth cũ trong backendSnapshot sau merge như một quan sát mới.

1. **Chọn khi cần xác minh.** Hint generation mới hơn, hoặc cùng generation nhưng state/subject khác canonical, đi qua `githubConnectionStatus` hiện có. Hint thấp hơn không kéo lùi auth. Nếu chưa có canonical, thực hiện một lần status read; snapshot thiếu auth/khớp canonical hoặc chỉ đổi quota không tự tạo status read mới.

2. **Giữ thứ tự áp dụng.** Ghi fingerprint hint đã thử vào chain trước await. Sau status read, kiểm lifetime, request/read ID, workspace/root và catalogRevision; chỉ kết quả còn sở hữu mới được apply. Chỉ coordinator cập nhật owner.confirmed; bridge nhận canonical trước khi tính các trường phụ thuộc.

3. **Giữ quan hệ dữ liệu.** Generation/identity đổi thật mới dùng invalidation hiện có cho discovery/networkError và xếp đọc lại catalog. Status-only cùng generation không reset discovery, không tải catalog qua mạng. Public catalog/Library phải vẫn thuộc đúng workspace/root.

4. **Không chờ vòng.** Readback được chờ status read, nhưng nhánh status yêu cầu catalog readback phải tiếp tục fire-and-forget. Không await ngược readback đang chờ status. Nối các callback bằng ref hiện có hoặc helper cục bộ tối thiểu; không tạo manager/state owner thứ hai.

5. **Kết quả lỗi phân biệt với dữ liệu.** Auth-status IPC lỗi không được biến một catalog read thành network failure giả, mở modal nền hoặc tự retry. Các quy tắc từng tình huống ở bảng sau là điều kiện bắt buộc cho implementation và test.

## Quy tắc bootstrap, lỗi và caller

| Tình huống | Auth đưa vào bridge | Dữ liệu Library/catalog và kết quả caller |
|---|---|---|
| Có canonical, status xác nhận được mới hơn/hiện tại | Canonical đã được coordinator chấp nhận | Apply dữ liệu còn đúng ownership; invalidation theo generation/identity |
| Hint thấp hơn canonical | Giữ canonical mới, không đọc status chỉ vì hint cũ | Apply dữ liệu public còn đúng request/workspace; không hồi sinh auth/discovery cũ |
| Chưa có canonical, status đọc thành công | Status hiện tại từ IPC | Bootstrap Library/catalog theo fence hiện có |
| Chưa có canonical, status IPC lỗi | undefined; không giả nhận anonymous, connected hoặc snapshot hint là confirmed | Vẫn render Library/public cache hợp lệ; Settings hiện readError theo luồng có sẵn, thao tác đòi status xác nhận tiếp tục bị chặn |
| Có canonical, status IPC lỗi hoặc trả quan sát chưa đủ để hòa giải hint mới | Giữ canonical đã xác nhận, đánh dấu nội bộ chưa hòa giải và readError | Vẫn apply dữ liệu public hợp lệ; không nhận auth hint là confirmed, không tự reset discovery theo hint chưa xác nhận |
| Readback request/workspace/provider đã cũ | Không apply kết quả của owner cũ | Bỏ snapshot không còn sở hữu; giữ dữ liệu hiện tại và hàng rào của luồng đổi Library |
| Catalog command CANCELLED | Hòa giải auth theo cùng quy tắc | Giữ RefreshResult=skipped; không dựa event để cập nhật đúng khi status đọc được |
| Catalog command thành công nhưng status IPC lỗi | Giữ auth như các nhánh lỗi trên | updated chỉ có nghĩa dữ liệu index đã cập nhật; không đồng nghĩa auth đã xác nhận |
| Catalog thực sự lỗi, offline hoặc quota | Không đổi phân loại lỗi vì status phụ thất bại | Giữ mã lỗi/cooldown và fallback cached catalog hiện có |

Khi status không xác nhận được, chỉ đánh dấu trạng thái nội bộ của coordinator; không thêm một state DTO hoặc banner sản phẩm mới. Trước bridge, luôn thay raw auth hint bằng canonical hoặc undefined để không tự nhận snapshot là auth đã xác nhận. Error auth nằm trong readError; lỗi catalog gốc được giữ riêng theo các trường có sẵn.

## Giới hạn số lần đọc có thể đo

Một chain là lần readback hiện tại và các lượt nó tự xếp thêm vì cùng một quan sát auth; chain kết thúc khi các promise đó đã settle. Fingerprint tối thiểu gồm generation/state/subject và chỉ lấy từ auth thật trong envelope.

| Kịch bản kiểm chứng ổn định | Giới hạn cần assertion |
|---|---|
| Nhiều hint trùng khi status read đầu đang chờ; sau đó không có thay đổi bên ngoài nữa | Tối đa 1 status IPC đồng thời và tối đa 1 dirty follow-up: tổng không quá 2 |
| Envelope queued lặp cùng hint đã thử, kể cả lần trước bị lỗi | 0 status read bổ sung do chính chain đó |
| Status xác nhận generation/identity đổi một lần | Không quá 1 catalog readback bổ sung ngoài lượt đang đọc; không phát sinh marketplaceRefreshIndex mới do hòa giải auth |
| Status-only cùng generation | 0 catalog readback/network refresh phát sinh chỉ vì thay đổi status |
| Status IPC lỗi, không có input mới | Không timer/poll; 0 retry sau khi chain settle |
| Provider unmount | 0 apply/rerender từ tác vụ cũ sau cleanup; task test được settle hoặc abort/join |

Event, action hoặc mount độc lập mới có thể mở một lần xác minh mới. Giới hạn tổng hai status reads áp dụng đúng burst trùng ổn định nói trên, không được dùng để bỏ mất một thay đổi auth thật đến sau đó. Readback gọi lại từ chính coordinator không tự mở budget mới.

# 3. Phần cần sửa và phần chỉ cần xác minh

| File/luồng | Phạm vi điều chỉnh |
|---|---|
| src-tauri/src/services/github_auth.rs | Active/pending intent trong RAM, kiểm generation/identity, đăng ký trước yield, dùng chung handle, cleanup và các nhánh tăng generation |
| src-tauri/src/commands.rs | Truyền cặp optional args cho đúng hai command; trả lỗi Cancel có cấu trúc; không đổi command khác |
| src/services/tauri/tauriBackend.ts | Optional args cùng tên/casing và type trong wrapper Connect/Cancel; giữ các wrapper khác |
| src/state/AppContext.tsx | Gắn identity vào operation hiện có; cancel trước/sau dispatch; hòa giải readback/bootstrap, dedup/budget và fences |
| Native/TS regression hiện có | Giữ hai probe gốc, thêm case targeted cancel và các nhánh R2 thiếu; mở rộng một fixture dữ liệu |

`GitHubConnectionSettings.tsx`, `catalogService.ts`, `stateBridge.ts`, runtime 401/queued logout và lib/bootstrap là caller cần xác minh. Giữ UI labels, event DTO và RefreshResult hiện có. Chỉ sửa caller nếu integration test chứng minh cần; không sửa nghiệp vụ scanner/installer/sync/editor/maintenance để xử lý auth.

Mọi file sửa phải gắn với R1, R2 hoặc một regression/bảo toàn dữ liệu tương ứng trong ma trận bàn giao. Không gộp các sửa cũ, format hàng loạt, nâng version, build DMG, commit, merge, push hoặc deploy trong đợt triển khai này.

# 4. Fixture chứng minh dữ liệu liên kết thực sự được giữ

Dùng **một fixture cô lập được tái sử dụng**, tạo qua helper/luồng QA hiện có. Tất cả đường dẫn CAS và bản cài giả nằm dưới một TempDir; không scan hoặc đụng Agent/iCloud/Library thật.

| Thành phần phải có dữ liệu | Ràng buộc cần xác nhận trước khi bắt đầu auth |
|---|---|
| 1 group tùy chỉnh + 1 Skill active revision đã biết | Skill.group_uuid trỏ đúng group; Skill.package_hash có package thật |
| 1 package CAS + bản cài giả | SKILL.md và file phụ có bytes/checksum đã biết, đường dẫn nằm trong TempDir |
| 1 Agent + 1 physical_installation | owner_skill_uuid trỏ đúng Skill; canonical_path trỏ đúng bản cài giả |
| 1 agent_consumer | Liên kết đúng physical_key và agent_uuid; scope hợp lệ |
| 1 editor draft của Skill | Nội dung chưa lưu đã biết, giữ liên hệ đúng Skill; không thay journal bằng luồng auth |

Assert số hàng từng thành phần lớn hơn 0 và JOIN Skill→group/package, installation→Skill, consumer→Agent/installation trả đúng quan hệ. Không chấp nhận chứng cứ chỉ so các bảng rỗng.

Chụp snapshot nghiệp vụ trước và sau login giả, Hủy, rotation, restore, logout và nhánh lưu credential lỗi: UUID, revision, state, group, package hash, Agent config, installation/consumer keys, editor draft cùng CAS/bản cài bytes giữ nguyên. So PRAGMA integrity_check=ok, foreign_key_check không có lỗi và byte hash không đổi.

Preference/credential giả được phép thay đổi đúng kết quả auth; dữ liệu catalog/discovery được so theo kết quả R2 mong đợi, không ép bất biến những trường vốn phải cập nhật. Không suy ra đã kiểm thử đồng bộ nhiều máy, quyền Agent thật hay OS Keychain thật từ fixture này.

# 5. Ma trận kiểm chứng tập trung

| Nhóm | Case bắt buộc | Điều kiện đạt |
|---|---|---|
| R1 trước native first poll | Gửi targeted Cancel trước khi poll Connect; bỏ hoàn toàn connecting event | Native nhận tín hiệu đúng ID, Connect trả CANCELLED; listener/HTTP/browser/save không chạy |
| R1 probe gốc | Cancel sau entry point trước owned task | Không đăng ký lại handle hoặc mở browser; invocation terminal và serializer cleanup |
| R1 nhận nhầm/lặp/giới hạn | Cancel ID cũ khi lượt mới active, duplicate, stale/future generation, malformed pair, pending 16/17 | Không hủy nhầm hoặc ACK mất tín hiệu; idle/early-pending không đổi lease; lỗi có cấu trúc |
| R1 hồi quy | Cancel sau Settings remount, lỗi IPC rồi retry, logout trước task, waiter drop, late commit và lỗi setup | Giữ intent đến terminal, không khôi phục phiên sau logout, không rò serializer/tài nguyên |
| R2 gốc | AppProvider + catalogService thật, CANCELLED/GITHUB_RECONNECT, không có event giúp | Canonical/UI reconnect/2 thay connected/1; derived state đúng |
| R2 fallback | Bootstrap chưa canonical, status IPC lỗi/thấp hơn hint, same hint queued, successful catalog + auth error | Đúng bảng quy tắc dữ liệu/caller; không tự nhận snapshot là confirmed hoặc mở modal nền |
| R2 cạnh tranh/budget | Burst trùng, event trễ, same-generation state, provider unmount, đổi Library khi đang await | Đúng ngưỡng số IPC; không apply cũ, không vòng await hoặc reset discovery sai |
| Dữ liệu liên kết | Fixture có dữ liệu thật theo mục 4 | Quan hệ, nội dung file và integrity/FK giữ nguyên đúng kỳ vọng |

Chuyển hai probe hiện có thành regression trước khi sửa; giữ log đỏ trên source đầu vào và xanh sau sửa. Đặc biệt R2 phải đi qua owner/provider và callback readback thật; không mock readback bằng hàm tự gán auth.

Chạy một lượt suite frontend hiện có sau sửa, bộ native auth/runtime tập trung, frontend build và cargo check --locked --all-targets. Giữ các regression Marketplace cache/detail race, bridge, editor/discard. Chỉ mở rộng backend khi file thay đổi hoặc failure cho thấy có phụ thuộc mới; không lặp 100 MiB/maintenance không đổi. Nếu phải chạy maintenance, dùng chế độ tuần tự theo tài liệu.

Smoke UI native dự kiến **0 lượt**. Không đăng nhập thật, khóa/mở Keychain hoặc dùng dữ liệu iCloud/Agent thật. Chỉ đề nghị tối đa một lượt smoke cô lập nếu có khoảng kiểm chứng nền tảng cụ thể chưa thể giải quyết bằng test tự động, và phải nêu lý do trước.

# 6. Trình tự, bằng chứng và hoàn tác

| Bước | Việc làm sau khi được duyệt | Đầu ra |
|---|---|---|
| 1 — 10–15 phút | Ghim manifest/diff, thêm hai regression gốc và case pre-first-poll | Đỏ đúng lỗi trên đúng worktree, không nhầm delta |
| 2 — 35–55 phút | Sửa targeted Connect/Cancel và atomic registration | R1 xanh ở cả hai khoảng Hủy sớm và event mất |
| 3 — 30–45 phút | Sửa coordinator readback/bootstrap/fallback/budget | R2 xanh; caller semantics và giới hạn IPC đúng |
| 4 — 35–50 phút | Fixture liên kết, hồi quy tập trung và build/check | Dữ liệu hợp lệ, không failure chưa giải thích |
| 5 — 10–15 phút | So manifest, hoàn thiện báo cáo yêu cầu–case–log | Hồ sơ mới, giới hạn thật được ghi rõ; chưa phát hành |

Ước tính **120–180 phút** triển khai và kiểm chứng. Khi gặp failure, xác định nguyên nhân và chạy lại đúng phần cần thiết; không mở rộng thành audit/smoke toàn ứng dụng.

Lưu chứng cứ mới gồm manifest trước/sau, patch riêng R1/R2, log đỏ→xanh, số IPC đo được, snapshot fixture có số hàng/quan hệ, build/check và ma trận nghiệm thu. Không gọi test skipped/ignored là đã đạt hoặc lấy kết quả 137/288 của vòng cũ thay lần xác minh mới.

Hoàn tác bằng delta/snapshot riêng của lượt này; giữ thay đổi cũ và không reset toàn worktree. Pending intent chỉ ở RAM, không có migration hoặc sửa dữ liệu thật để phải dọn. Nếu có file hay hành vi ngoài phạm vi cần sửa, báo rõ bằng chứng và tác động trước.

# Đối chiếu mức đầy đủ sau chỉnh sửa

| Khoảng trống của bản 9/10 | Thiết kế đã bổ sung | Cách nghiệm thu |
|---|---|---|
| Hủy trước native registration | Targeted ID + expectedGeneration, pending theo generation, cap và quy tắc lỗi/legacy | Test không event, trước first poll; không side effect, không hủy nhầm |
| R2 chưa canonical/status lỗi | Bảng auth/data/caller cho từng nhánh | Integration test xác nhận dữ liệu vẫn dùng được, auth không bị giả xác nhận |
| Giới hạn đọc còn chung chung | Một inflight, một dirty follow-up trong burst ổn định, dedup cả hint lỗi | Assertion số IPC và settle không vòng lặp |
| Bằng chứng bảng liên kết có thể rỗng | Một fixture có group/Skill/package/Agent/installation/consumer/draft và JOIN hợp lệ | So dữ liệu/file trước sau, integrity/FK cùng số hàng không rỗng |

Bản thiết kế hiện đóng đủ bốn khoảng trống đã tự đánh giá. Mục tiêu 10/10 là mức đầy đủ của kế hoạch và tiêu chí nghiệm thu, không phải cam kết ứng dụng không còn lỗi trước khi triển khai. Chưa có test nào của code sửa mới được chạy và chưa có chức năng nào được tuyên bố đã sửa trong lượt lập kế hoạch này.

# Quyết định đã chốt

Người dùng xác nhận: “Tôi duyệt kế hoạch và đề xuất phù hợp nhất”. Chốt bổ sung `intentId` và `expectedGeneration` vào hai IPC nội bộ hiện có để sửa đủ R1/R2; giữ idle no-op, không phụ thuộc event/polling, không đổi quyền GitHub hay dữ liệu và vẫn hỗ trợ caller legacy.

Lập kế hoạch đã hoàn tất và không còn quyết định thiết kế cần chốt. Chưa bắt đầu triển khai: câu hỏi được duyệt ở lượt này chốt phương án trong kế hoạch; bước sửa code chỉ bắt đầu khi người dùng yêu cầu triển khai. Trạng thái done của Page ghi nhận hoàn tất lập kế hoạch, không phải R1/R2 đã được sửa hoặc nghiệm thu.

# Ghi nhận triển khai sau phê duyệt

Người dùng đã yêu cầu “Hãy triển khai kế hoạch”. Đã triển khai R1/R2 trên worktree và nhánh đã chỉ định, gồm hai trường IPC nội bộ đã duyệt. Chỉ thay 6 file; giữ nguyên 345 file nguồn khác và các thay đổi cũ của worktree.

Kiểm chứng mới: 150 test frontend, 14 native auth, 8 native transport đều đạt; TypeScript/Vite build và Rust all-targets check đạt. Fixture có dữ liệu liên kết, 8 checkpoint auth, CAS/bản cài giả và editor draft giữ nguyên; integrity/FK hợp lệ. Smoke native 0 lượt. Chưa commit/merge/build DMG/push/phát hành hoặc thay ứng dụng đang cài.

Báo cáo và log mới: [Triển khai R1/R2](../qa/auth-r1-r2-implementation-20261219/REPORT.md). Bản approved-plan trong bộ chứng cứ giữ nguyên ảnh chụp đầu vào trước sửa. Kết nối Pages hiện trả page_read_forbidden nên ghi nhận triển khai này chưa được đồng bộ lên Page; không thay đổi các quyết định thiết kế đã duyệt.

