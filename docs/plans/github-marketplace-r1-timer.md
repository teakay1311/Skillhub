# Sửa R1 timer Marketplace khi khôi phục GitHub

Bản kế hoạch chính: https://chatgpt.com/space/page_a93969c4bd5c81918a2487cab1220659

Khôi phục lượt tự cập nhật Marketplace đến hạn khi trạng thái GitHub chuyển từ chưa xác nhận sang anonymous generation 0. Chỉ xử lý R1 mới của vòng review F1/F2; bảo toàn các bản sửa trước và dữ liệu liên kết. Đây là kế hoạch đề xuất, chưa sửa code hoặc chạy thêm test.

# 1. Căn cứ và phạm vi

R1 mức Medium nằm ở `src/components/pages/MarketplacePage.tsx:55,74–80`. Chứng cứ ở `docs/qa/marketplace-f1-f2-review/`: hai probe độc lập cùng source đạt 2/2 trên bản trước F1/F2, thất bại 2/2 trên bản hiện tại. Mong đợi 1 lệnh refresh tại deadline nhưng thực tế 0; probe tích hợp đã đi qua AppProvider/bootstrap lỗi status/background event thật với IPC được mock.

Nguồn cần triển khai sau khi duyệt: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Khi lập kế hoạch, 353/353 file còn khớp manifest cuối lượt review. Trước khi sửa cần ghim lại manifest/delta để giữ các thay đổi cũ chưa commit.

Giữ bốn nguồn, kết nối GitHub tùy chọn, tìm kiếm/khám phá, cache, cập nhật thủ công/online/timer, download, Library/nhóm, Agent, editor và sync. Không thêm tính năng, dependency, native command/DTO, schema hoặc migration; không đổi Keychain/Worker. Không build DMG, commit, merge, push hoặc deploy trong đợt sửa này.

Kết quả 184/184 frontend test và build của vòng review trước là nền đối chiếu, không phải kết quả của bản sửa sắp tới. Review chỉ chứng minh lệnh IPC, không đo HTTP GitHub, độ ổn định mạng hoặc mọi chức năng trên máy thật.

# 2. Nguyên nhân và phương án nhỏ nhất

`sourceSchedule` đã dùng `generation ?? 0` và catalogService cũng dùng cách biểu diễn này cho public catalog job. Tuy nhiên, timer capture generation raw là undefined và callback lại so raw generation. Vì vậy unknown và 0 không làm dependency đổi, nhưng callback coi chúng khác nhau và bỏ qua cập nhật.

| Thời điểm | Hiện tại | Sau điều chỉnh đề xuất |
|---|---|---|
| Timer được hẹn, auth chưa xác nhận | Chữ ký lịch là 0, capture là undefined | Chữ ký và định danh timer đều là 0; canonical vẫn undefined |
| Background status xác nhận anonymous/0; repo/deadline giữ nguyên | Effect không chạy lại; capture vẫn undefined | Giữ timer đã hẹn; định danh timer vẫn khớp |
| Timer hợp lệ đến lượt chạy | 0 !== undefined nên bỏ qua | So cùng cách biểu diễn; đi qua scheduler hiện có đúng 1 lần nếu đủ điều kiện |

**Đề xuất:** chuẩn hóa riêng định danh timer ở cả hai đầu bằng cùng quy tắc `generation ?? 0`: lúc capture và lúc đọc current trong callback. Giữ phép so strict equality, active flag, workspace/root, cleanup và dependencies hiện có. Đây dự kiến là hai biểu thức trong một effect, không cần helper, ref hoặc manager mới.

**Không thay canonical auth.** Trạng thái chưa xác nhận vẫn là undefined cho đến khi coordinator chấp nhận status; không giả gán anonymous, xóa readError, cấp credential hoặc thay quyền. Cách quy đổi chỉ dùng cho định danh timer/public catalog, phù hợp cách catalogService đang dùng; native lease tiếp tục kiểm tra phiên thật.

Generation thực sự khác nhau, chẳng hạn 0 → 1 hoặc 1 → 2, vẫn đổi chữ ký lịch; timer cũ vẫn phải cleanup và không được mở request. Không bỏ guard để làm test xanh.

Không chọn phương án chỉ thêm raw generation vào dependency hoặc đổi marker unknown trong key: nó làm cleanup/rearm cho unknown → 0. Với bộ lọc chỉ nhận deadline tương lai hiện tại, việc rearm sát lúc deadline vừa qua có thể làm mất chính callback đang chờ. Giữ timer đã hẹn tránh tạo thêm nhánh bắt kịp deadline hoặc retry mới.

# 3. Hành vi cần giữ và phần liên quan

| Phần | Cần làm sau khi duyệt |
|---|---|
| src/components/pages/MarketplacePage.tsx | Chỉ đồng nhất generation ?? 0 tại capture/check của timer; giữ auto-ensure effect, sourceConfig/catalogScheduleRevision, guard và deadline |
| tests/github-marketplace-lifecycle.test.tsx | File regression đích: đưa hai probe R1 vào harness hiện có và mở rộng case timing/owner; chỉ bổ sung điểm điều khiển status IPC/clock/callback cần thiết, không tạo framework mới |
| AppContext.tsx | Chỉ xác minh: unknown giữ undefined đến acceptance, acceptedReadId/readError của F2 và cause/observed/eligible revision của F1 giữ nguyên |
| catalogService.ts và stateBridge.ts | Chỉ xác minh: auto/manual, single-flight, throttle/cooldown, RefreshResult và mapping không đổi |
| Library/Skill/group/package/Agent/editor/sync | Chỉ xác minh quan hệ và trạng thái thao tác; không sửa nghiệp vụ để xử lý timer |

Không chuẩn hóa auth toàn ứng dụng hoặc đổi chữ ký native; không bổ sung một trigger tải ngay khi đăng nhập/khôi phục status. Auth-only vẫn 0 tải tức thì; timer đã được hẹn là trigger độc lập khi đến lượt chạy. Manual, online, mount và thay đổi cấu hình nguồn tiếp tục qua luồng hiện có.

Nếu chứng cứ mới đòi hỏi sửa caller ngoài MarketplacePage, phải chỉ rõ quan hệ trực tiếp với R1 và phạm vi bổ sung trước; không tự mở rộng thành sửa scheduler/coordinator hoặc audit toàn ứng dụng.

# 4. Ma trận kiểm chứng tập trung

Đếm riêng N=marketplaceRefreshIndex, S=githubConnectionStatus, R=appReadState. Mỗi case reset fixture và ghi mốc bắt đầu cửa sổ đếm; không tính các lệnh chuẩn bị vào số tăng thêm của callback. Case dương: một repo QA enabled, needsLiveIndex=false, deadline tương lai, không inflight/cooldown, throttle cho phép khi timer chạy. Giữ repo/deadline/workspace/root qua unknown → 0 để dependency khác không che lỗi.

Hai probe tham chiếu nằm ở docs/qa/marketplace-f1-f2-review/review-generation-zero.test.tsx: probe Page timer và probe AppProvider/bootstrap IPC lỗi rồi nhận background event. Sau khi được duyệt, chuyển hai tình huống này vào tests/github-marketplace-lifecycle.test.tsx, giữ đường gọi component/provider/catalogService thật của harness. tests/github-marketplace-ordering.test.tsx, tests/github-followup.test.tsx và tests/catalog-refresh.test.tsx là regression F1/F2/caller chạy xác minh, dự kiến không sửa.

## Phục hồi generation 0 và deadline

| Case timing trong fixture chuẩn | Điều kiện đạt |
|---|---|
| R1-T1: native status được accepted tại 5.000 ms, trước T | N=0 sau recovery; tại 10.049 ms vẫn 0; callback tại D gọi 1 lần |
| R1-T2: accepted tại 10.025 ms, sau T nhưng trước D | N=0 ngay recovery; timer cũ không bị thay/hủy; callback tại D gọi 1 lần |
| R1-T3: accepted tại D−1=10.049 ms | Flush status/readback/effects mà không vượt D; N vẫn 0; thực thi callback hợp lệ tại D thì N=1 |
| R1-T4: callback vẫn pending, accepted trước khi callback thực chạy tại 10.200 ms | Log chứng minh Date.now tại callback là 10.200 ms; N=0 trước callback, N=1 sau; không chạy lặp |
| R1-T5: callback tại D và command đã settle, recovery tại D+1=10.051 ms | Đã có N=1 trước recovery; sau recovery/flush vẫn 1, không tải bù lần hai |

Quy ước thời gian tương đối: bắt đầu hẹn t0=0; deadline dữ liệu T; thời điểm callback được hẹn D=t0+min(2.147.000.000, max(250, T−t0+50)) ms. Fixture chuẩn dùng T=10.000 ms nên D=10.050 ms. Tại T hoặc giữa T và D chưa có callback là đúng; không coi đó là lỗi. Giữ nguyên công thức, khoảng đệm 50 ms, minimum 250 ms và maximum delay của sản phẩm.

Bổ sung R1-T6 để kiểm nhánh minimum: T=100 ms, D=250 ms, recovery accepted tại 150 ms. N=0 sau recovery và tại 249 ms; callback tại 250 ms mới làm N=1. Hai probe gốc phải đỏ trên source hiện tại và xanh sau sửa; các ca timing được thêm sau phê duyệt, không dùng log cũ thay kết quả mới.

Case muộn phải tách wall clock khỏi lịch dispatch bằng điểm điều khiển của harness hiện có: giữ callback pending, ghi clock lúc recovery và lúc callback thực chạy, thực thi đúng một lần rồi đánh dấu đã tiêu thụ/cleanup. Chỉ advanceTimersByTime tới 10.200 ms có thể vẫn chạy callback đúng D, nên cách đó một mình không chứng minh callback chạy muộn. Case D+1 yêu cầu job trước đã settle; không trộn với case inflight.

## Hàng rào và chức năng hiện có

| Case giữ hàng rào/chức năng | Điều kiện đạt định lượng |
|---|---|
| Unknown → generation khác 0; 0 → 1; 1 → 2 | Tự gọi lại callback đã cleanup của timer cũ: tăng N=0; timer owner mới đủ điều kiện được phép tăng 1 tại lịch của nó |
| Đổi root/workspace, unmount/remount | Callback owner cũ tăng N=0; sau cleanup, timer/listener của owner cũ còn hoạt động=0; mount owner mới đủ điều kiện có đúng 1 job |
| Repo disabled hoặc auto gate thật sự chặn do chưa đến hạn/quota/throttle | Mỗi trigger auto bị chặn tăng N=0; fixture ghi rõ gate và thời hạn, không nới gate để test đạt |
| Hai trigger cùng owner khi một refresh job đang pending | Tổng native refresh job=1; lệnh gọi trùng tăng N=0; resolve/reject job rồi cleanup sạch |
| Manual/online/mount và bảo toàn F1/F2 | Mỗi trigger độc lập đủ điều kiện có 1 job đúng mode; auth-only trước D tăng N=0; status IPC lỗi/lý do native không bị timer identity xóa hoặc giả xác nhận |

Fixture quota âm dùng điều kiện frontend gate thực sự chặn, ví dụ repo đã có live index và nextRefreshAt còn tương lai hoặc RATE_LIMITED chưa hết hạn; fixture throttle phải ghi nhận attempt cùng owner trong 5 phút và không có ngoại lệ rateExpired. Không áp N=0 cho giới hạn chỉ native kiểm tra. Manual trước deadline vẫn giữ cách gọi manual hiện có; không ép một callback vượt quota.

Trong cửa sổ callback hợp lệ và data/auth không đổi: tăng N=1, S=0; hoàn tất catalog job được phép tăng R=1 cho readback hiện có. Các S/R do bootstrap hoặc background recovery được ghi riêng; không tính thành side effect mới của timer. Case gate chặn hoặc callback owner cũ tăng N/S/R=0 từ callback đó. Ghi riêng idle/queued job để không nhầm một lệnh được chia sẻ thành hai lệnh.

Harness phải chạy các effect theo dependency, callback và cleanup thật của component; không mock callback thành hàm tự tăng counter. Giữ timer/deadline không đổi qua unknown → 0 trong các ca chính, xác nhận không có cleanup/rearm chỉ vì chuyển tiếp này. Mock ở ranh giới IPC và clock; không thêm dependency hoặc framework.

Sau mỗi case, command/promise được resolve/reject và flush có giới hạn; gọi cleanup để không còn timer/listener của owner đã hủy. Lưu log gồm case ID, t0/T/D, thời điểm accepted/callback, generation trước/sau, owner, N/S/R và số tài nguyên còn hoạt động. Không dùng real sleep, mạng hoặc dữ liệu thật.

# 5. Dữ liệu liên kết và hồi quy

Tái sử dụng fixture có dữ liệu và snapshot đã dùng cho F1/F2, không tạo một hệ thống fixture mới. Giữ tối thiểu group tùy chỉnh, Skill active có UUID/revision/package hash xác định, package fixture có nội dung/file, Agent, installation/consumer link và editor draft chưa lưu.

So trước/sau unknown, accepted anonymous/0, callback đến hạn và cleanup: Skill vẫn trỏ đúng group/package; installation/consumer vẫn trỏ đúng Skill/Agent; stable UI ID, revision, nội dung draft/base hash, Library root và sync settings không bị timer/auth ghi đè. Kiểm fixture có dữ liệu và tham chiếu giải được, không so các mảng rỗng.

Canonical/message/quota và catalog metadata được phép đổi đúng status/snapshot đã xác nhận; không buộc toàn bộ state bất biến. Timer identity có giá trị 0 không được làm canonical từ undefined thành anonymous trước acceptance.

Sau sửa chạy nhóm R1 trong tests/github-marketplace-lifecycle.test.tsx và hai tình huống probe gốc đã chuyển vào đó. Chạy một lượt toàn suite frontend hiện có rồi npm run build (gồm TypeScript build); các file regression F1/F2, cache/detail/discovery, bridge, editor/discard vẫn được giữ. Ghi số test thực tế sau bổ sung, không mặc định con số 184 cũ là kết quả mới. Chỉ lặp/mở rộng khi có sửa mới hoặc failure cần xác minh.

**Smoke native dự kiến 0.** Không đăng nhập thật hoặc dùng Keychain/Agent/Library/iCloud thật; không chạy lại native/backend/Worker/maintenance khi không đổi. Kết quả harness là kiểm chứng frontend, không được mô tả thành browser DOM/native UI hoặc live GitHub. Nếu có khoảng trống nền tảng bắt buộc, báo lý do và chốt trước một smoke cô lập.

# 6. Trình tự, bằng chứng và hoàn tác

| Bước sau khi được duyệt | Đầu ra | Thời gian |
|---|---|---|
| 1. Ghim manifest/delta, port hai probe | Đỏ đúng R1, không nhầm source hoặc mất công việc cũ | 10–15 phút |
| 2. Đồng nhất timer identity | Chỉ sửa phần capture/check cần thiết, giữ ownership/deadline/canonical | 5–10 phút |
| 3. Kiểm chứng tập trung và suite/build | Ma trận timing/fences, dữ liệu liên kết và hồi quy đạt | 15–20 phút |
| 4. So source và bàn giao | Patch riêng, log mới, snapshot fixture, giới hạn rõ | 5–10 phút |

Tổng dự kiến **35–55 phút**. Hai file dự kiến điều chỉnh là src/components/pages/MarketplacePage.tsx và tests/github-marketplace-lifecycle.test.tsx. Giữ nguyên các caller, kiểu dữ liệu và dependency ngoài phạm vi này; mọi nhu cầu mở rộng phải có chứng cứ trực tiếp với R1.

Hồ sơ cần có approved plan, manifest trước/sau, delta riêng R1, log hai probe đỏ→xanh, số IPC và mốc thời gian từng case, snapshot dữ liệu liên kết, kết quả suite/build và danh sách phần chưa kiểm chứng. Bằng chứng review cũ chỉ làm nền; không gọi đó là test của bản sửa mới.

Hoàn tác chỉ patch R1; không reset worktree, xóa cache/nghiệp vụ hoặc thay credential. Chưa nghiệm thu nếu callback cũ lọt qua, timer hợp lệ còn bị mất, có refresh tức thì do auth hoặc test/build có failure chưa giải thích.

# Phần cần duyệt

Phạm vi và yêu cầu nghiệp vụ đã rõ; không có quyết định sản phẩm mới cần chốt. Chuẩn hóa định danh timer là phương án kỹ thuật đề xuất, không thay nghĩa canonical auth hoặc quyền GitHub.

Người dùng đang yêu cầu lập kế hoạch; chỉ sau khi duyệt và yêu cầu triển khai mới bắt đầu sửa/test. Lượt này đã đối chiếu source/chứng cứ và tạo tài liệu; 353 file thuộc manifest nguồn vẫn giữ nguyên.

# Tự đánh giá kế hoạch

**Mức đầy đủ thiết kế sau điều chỉnh: 10/10.** Kế hoạch đã đóng hai chi tiết còn thiếu của bản 9,5/10: thời gian T/D và thứ tự callback có số đo cụ thể; file regression, gate dương/âm, số IPC và cleanup có điều kiện nghiệm thu rõ.

| Khoảng trống cũ | Điều đã làm rõ | Cách kiểm chứng sau khi triển khai |
|---|---|---|
| Chưa tách rõ deadline dữ liệu và callback | T=10.000, D=10.050; case trước/sát/qua hạn, callback thực chạy muộn và minimum T=100/D=250 | Log thời gian thực tại acceptance/callback cùng N trước/sau; không đổi sản phẩm để khớp test |
| Chưa chỉ định file/gate đủ cụ thể | Một file component và một file regression; N/S/R theo cửa sổ đếm; owner/gate/single-flight/cleanup rõ | Hai probe đỏ→xanh, case âm 0, callback hợp lệ 1, một inflight job và tài nguyên owner cũ 0 |

Đánh giá 10/10 nói về độ đầy đủ của thiết kế và tiêu chí kiểm chứng, không phải chứng nhận ứng dụng đã hết lỗi. Chỉ sau triển khai và kiểm chứng mới xác nhận hành vi thực tế; lượt điều chỉnh này không sửa code hoặc chạy test và không thêm quyết định sản phẩm mới cần chốt.

