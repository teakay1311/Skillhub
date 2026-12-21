# Sửa F1 và F2 trong cập nhật Marketplace và trạng thái GitHub

Bản kế hoạch chính: https://chatgpt.com/space/page_e452bb4189a4819196b30712633d3c27

Khắc phục đúng hai phát hiện F1/F2: hòa giải trạng thái GitHub không tự tạo thêm lệnh cập nhật Marketplace; snapshot cũ không tạo cảnh báo xác nhận giả. Bản kế hoạch này thay thế phương án chặn cập nhật từ mọi snapshot trước đó, bổ sung nguồn gốc lượt đọc, vòng đời lỗi và tiêu chí đo cụ thể. Chưa sửa code hoặc chạy test mới.

# 1. Phạm vi và nguyên tắc bảo toàn

Chỉ điều chỉnh F1, F2 và các caller/regression trực tiếp cần thiết. Giữ bốn nguồn GitHub, kết nối tùy chọn, tìm kiếm/khám phá, cache, tải/cập nhật Skill và các chức năng Library, nhóm, Agent, editor, đồng bộ. Không thêm tính năng, dependency, database schema, migration, native IPC hoặc DTO. Không build DMG, commit, merge, push hoặc deploy trong đợt sửa này.

Nguồn triển khai: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Trước triển khai phải so manifest với 351 file đã review, ghi nhận thay đổi mới và giữ nguyên phần công việc cũ. Hoàn tác chỉ bằng patch F1/F2.

**Nguyên tắc quan trọng:** chỉ ngăn trigger phát sinh từ auth. Metadata độc lập có deadline mới đã quá hạn vẫn được đưa qua auto ensure hiện có. Không dùng quy tắc chặn mọi snapshot, không bỏ thời hạn cập nhật hợp lệ và không tắt generation fences để tránh request.

Các dữ liệu cache/Library vẫn dùng được khi auth hoặc mạng lỗi. Một canonical coordinator tiếp tục sở hữu auth; không thêm auth manager, trạng thái đăng nhập riêng trong Settings hoặc cơ chế retry nền mới.

# 2. Căn cứ đã kiểm chứng và giới hạn

Chứng cứ vòng review gần nhất: `docs/qa/auth-r1-r2-review-20261219/REPORT.md`, `findings.json`, `differential-proof.json`, hai log ordering probes và manifest. Hai probe chạy cùng source test trên bản trước/bản hiện tại: bản trước 2/2 đạt, bản hiện tại tái hiện 2/2 lỗi.

| Phát hiện | Nguyên nhân và kết quả đã thấy | Phần không được suy rộng |
|---|---|---|
| F1 — Medium | AppContext xác nhận auth mới; detachCatalogRefresh xóa attempts; Marketplace effect phụ thuộc generation/nextRefreshAt gọi thêm refresh. Đo được 1 → 2 IPC thay vì giữ 1 | Chưa đo HTTP GitHub, không kết luận vòng lặp vô hạn |
| F2 — Low | Hint connecting/2 cũ khác canonical reconnect/2 vừa đọc thành công, làm helper tự ghi readError và che lý do native | Không chứng minh token sai hoặc mất dữ liệu |

Nguồn đã đối chiếu thêm: `marketplace.rs:237–243` chiếu quota theo subject nên auth còn có thể làm nextRefreshAt đổi ở render sau. `AppContext.tsx:468` xóa readError ngay đầu flight, trước acceptance. Hai điểm này phải được xử lý cùng nguyên nhân gốc.

Kết quả vòng review trước: frontend 150/150, auth 14/14, runtime 8/8, build/check đạt. Đây là nền đối chiếu, không phải kết quả nghiệm thu của bản sửa tương lai.

# 3. F1 — Phân biệt nguyên nhân đọc, giữ cập nhật độc lập

## 3.1 Thông tin nội bộ tối thiểu

Dùng ref/coordinator sẵn có trong AppProvider; thêm thông tin chỉ sống trong RAM, không lưu vào AppState nghiệp vụ, SQLite, Library, Keychain hoặc sync:

- Nguyên nhân đọc nội bộ: `read`, `auth`, `independent`; mặc định `read`, không đổi wrapper native hoặc request DTO.

- Hai dấu nguyên nhân của lượt đọc đang được gộp: đã gặp auth và đã nhận input độc lập, kèm ownership workspace/root/lifetime của lượt đó.

- Dấu lịch đã quan sát và revision lịch được phép kích hoạt, ví dụ observedScheduleKey và eligibleScheduleRevision. Chỉ truyền một revision chỉ đọc qua Context nội bộ cho Marketplace.

Chữ ký lịch dựa trên workspace/root và danh sách repo ID/enabled/nextRefreshAt theo thứ tự ổn định; không dùng tham chiếu object/array và không coi auth generation là một lịch mới. Generation vẫn nằm trong các hàng rào kết quả của catalogService/discovery/detail/native lease.

## 3.2 Gắn nguyên nhân tại caller

| Caller/nguồn | Phân loại |
|---|---|
| Coordinator yêu cầu đọc lại catalog vì generation/subject đổi | auth |
| Readback sau CANCELLED hoặc GITHUB_RECONNECT của catalog | auth; truyền qua callback TS nội bộ của catalogService |
| Catalog thành công/lỗi thông thường, public readback | read |
| Bootstrap, mutation/event độc lập hợp lệ vốn yêu cầu cập nhật dữ liệu | independent; giữ dấu nguyên nhân cả khi việc đọc đang deferred |
| Mount/config/online/manual/timer của Marketplace | Trigger độc lập hiện có; không bị chặn bởi dấu auth-only |

`independent` phải xuất phát từ caller/input thật. Follow-up hoặc retry nội bộ của coordinator không được tự đổi thành independent. Giữ nguyên RefreshResult, mã lỗi/cooldown và single-flight; thay callback cause không đổi kết quả CANCELLED=skipped hoặc các lỗi catalog khác.

## 3.3 Giữ nguyên nhân qua queue và apply

1. Lượt read thấy/nhận auth generation hoặc subject đổi phải ghi nhận auth ngay cả khi caller ban đầu là read. Follow-up mang cause auth xuyên suốt; không mở một lượt read mặc định mới làm mất nguồn gốc.

2. Request queued hợp nhất các dấu nguyên nhân bằng phép OR theo đúng owner; input độc lập đến trước hoặc sau auth đều không bị ghi đè. Retry do revision/read ID giữ các dấu chưa được áp dụng.

3. Chỉ snapshot vượt kiểm tra request ID, catalogRevision, workspace/root và lifetime mới được công bố lịch. Snapshot bị loại không tăng revision hoặc thay baseline. Dấu của Library/provider cũ không được dùng cho Library/provider mới.

4. Lịch được phép kích hoạt nếu có input độc lập, hoặc lượt đọc không gặp auth. Chỉ tăng eligibleScheduleRevision khi chữ ký lịch thực sự đổi. Input độc lập không đổi lịch không tự tạo request mới.

5. Mỗi accepted apply đều hấp thụ chữ ký mới vào observedScheduleKey, kể cả auth-only không tăng revision. Tiêu thụ dấu nguyên nhân sau apply hợp lệ hoặc kết thúc/hủy owner; không mang một input độc lập đã dùng sang các lượt auth sau. Read tiếp theo có cùng lịch không được phát lại thay đổi auth cũ.

Mục đích: auth-only qua hai render vẫn 0 refresh; một chain read mới sau khi auth ổn định nhận deadline độc lập mới quá hạn vẫn kích hoạt như trước. Mixed chain có input độc lập thật được phục vụ, không bị blanket suppression.

## 3.4 Điều chỉnh Marketplace effect và timer

Effect auto ensure dùng eligibleScheduleRevision, productionMode, workspace/root và chữ ký cấu hình repo ID/enabled; bỏ việc dùng trực tiếp raw auth generation/nextRefreshAt làm trigger của effect này. Vì vậy canonical đổi trước và quota projection đổi sau đều không tạo request từ auth-only.

Giữ timer riêng theo deadline hiện tại, online listener và thao tác làm mới. Timer tương lai được arm/rearm; deadline bị xóa, repo tắt, owner đổi hoặc unmount phải cleanup timer cũ. Callback đã đến hạn nhưng chạy muộn vẫn được xử lý qua scheduler hiện có; callback thuộc workspace/provider cũ không mở request cho owner mới.

Không bỏ generation khỏi catalogService.current/signature, discoveryEpoch hoặc detail owner. Không giữ một cờ chặn cả generation, không chỉ bỏ qua một render và không thay throttling/quota để xử lý F1. Không thêm trigger tải sau login; hành vi mở Marketplace sau login tiếp tục được mount trigger phục vụ.

# 4. F2 — Acceptance và lỗi đọc có vòng đời rõ ràng

Giữ điều kiện cần xác minh hint: generation mới hơn hoặc cùng generation nhưng state/subject khác canonical. Hint thấp hơn, thiếu auth khi đã có canonical hoặc chỉ đổi quota không tự tạo status read.

Thêm acceptedReadId private trong githubRef hiện có. Coordinator chỉ cập nhật marker khi status thực sự vượt các kiểm tra lifetime, readId, revision và không kéo lùi generation; đặt cùng nhánh chấp nhận canonical, không đặt trong finally hoặc ngay khi nhận IPC response.

## Quy tắc thực hiện

1. Bỏ việc clear readError ở đầu flight. Khi bắt đầu đọc, chỉ cập nhật checking/dirty/revision; lỗi chưa được giải quyết vẫn được giữ trong lúc chờ.

2. Reconcile chụp owner/lifetime và readId trước khi yêu cầu status. Sau await, một acceptedReadId mới lớn hơn readId đã chụp, còn đúng owner, mới là bằng chứng fresh acceptance. Khi dùng chung flight, response đầu bị superseded không đủ; dirty follow-up hợp lệ mới được tính.

3. Chỉ nhánh accepted mới được xóa lỗi đọc auth đã giải quyết. Không xóa owner.message của thao tác thật hoặc status.message native. Sau đó reconcile vẫn phải so generation của hint đang xét: nếu hint còn cao hơn canonical thì giữ/đặt lỗi chưa hòa giải trước khi hoàn tất readback.

4. Fresh canonical bằng hoặc cao hơn generation hint có quyền quyết định; khác state/subject của hint cùng generation không tạo lỗi xác nhận giả. Không nhận raw hint làm confirmed và không đổi thứ tự ưu tiên thông báo trong Settings để che lỗi.

5. IPC lỗi cập nhật readError bằng lỗi thật; lower-generation/superseded không tiến marker hoặc xóa lỗi cũ. Nếu không có acceptance và chưa có lỗi rõ, helper đặt thông báo chưa xác nhận hiện có. Bootstrap chưa canonical vẫn dùng undefined; public cache/Library hợp lệ tiếp tục apply.

Giữ một inflight status, một dirty follow-up trong burst ổn định, fingerprint dedup của chain và các lifetime/request/workspace/root/catalogRevision fences. Readback có thể await status; status xếp readback phải tiếp tục fire-and-forget để tránh chờ vòng. Không thêm DTO state, modal nền, polling hoặc retry tự động.

Settings/bootstrap/event subscription chỉ cần xác minh; cùng-generation status-only không reset discovery hoặc mở catalog readback.

# 5. File cần sửa, file cần xác minh

Phạm vi dự kiến gồm ba file chức năng TS và regression trực tiếp liên quan. Việc thêm catalogService.ts so với bản trước phục vụ truyền nguyên nhân readback F1, không thay đổi nghiệp vụ cập nhật.

| File sửa | Nội dung |
|---|---|
| src/state/AppContext.tsx | Nguyên nhân/ownership của read chain, lịch quan sát/revision được phép kích hoạt, truyền revision qua Context; acceptedReadId và vòng đời readError |
| src/components/pages/MarketplacePage.tsx | Dùng revision được phép cho effect auto ensure; giữ config/mount/online/manual/timer và cleanup |
| src/services/tauri/catalogService.ts | Callback readback nhận cause nội bộ phù hợp CANCELLED/GITHUB_RECONNECT và các nhánh hiện có; giữ RefreshResult/throttle/quota/fences |
| Regression TS auth/Marketplace hiện có | Đưa hai probe vào suite; mở rộng harness effect/timer, queue/mixed cause và fixture có dữ liệu |

| Phần chỉ xác minh | Ràng buộc |
|---|---|
| stateBridge.ts và marketplace.rs | Mapping repo/quota theo subject; canonical trước bridge; không đổi native quota/DTO |
| GitHubConnectionSettings.tsx và bootstrap/events | Hiển thị đúng lý do, bắt kịp trạng thái và cleanup; cause không rơi khi deferred |
| Discovery/detail/download | Dữ liệu pinned/phiên cũ không apply sau auth đổi; trạng thái Thư viện/tải vẫn liên kết đúng |
| Library/group/Agent/editor/sync | UUID/revision/quan hệ và draft giữ nguyên; không sửa scanner/installer/sync để xử lý auth |

Không đổi AppState nghiệp vụ, native IPC/DTO, Rust, Keychain policy hoặc Worker theo phương án này. Nếu implementation buộc phải chạm các phần đó, dừng mở rộng, đưa bằng chứng và cập nhật kế hoạch trước; không tự thêm ngoài phạm vi.

# 6. Fixture và dữ liệu phải giữ

Tái sử dụng một fixture frontend có ít nhất 1 group tùy chỉnh, 1 Skill active, 1 package có hash xác định trong fixture, 1 Agent, 1 physical installation, 1 consumer và 1 editor draft chưa lưu. Mọi thành phần phải có dữ liệu; liên kết không chỉ tồn tại dưới dạng chuỗi rỗng hoặc tham chiếu không giải được.

| Nhóm trường so trước/sau | Điều kiện đạt |
|---|---|
| Skill UUID, revision, state, group UUID, package hash; group/package trong fixture | Không đổi; group/package tham chiếu phải giải đúng; stable UI ID còn trỏ cùng Skill UUID |
| Agent UUID/config; physical key/path/owner Skill; consumer Agent/physical/scope | Không đổi; chuỗi Skill → installation → consumer → Agent giữ hợp lệ |
| Editor Skill UUID/text/base hash/dirty; lựa chọn/modal của thao tác không liên quan | Không bị auth hoặc catalog readback ghi đè hoặc tự đóng |
| Library root/workspace và sync settings | Không đổi trong case auth; case đổi Library có chủ đích chỉ nhận dữ liệu của root/workspace mới |

Chụp các trường trước và sau auth-only, cập nhật lịch độc lập, mixed queue, IPC lỗi, lower-generation và unmount. Fixture được dùng trong provider/bridge thật của harness, không mock readback thành hàm tự gán auth.

Các trường được phép đổi theo kết quả hợp lệ: canonical auth/message/quota, repo metadata, catalog mới và nội dung thuộc đúng workspace; discovery/detail cũ chỉ bị loại khi generation/identity đổi thật. Status-only cùng generation không reset chúng. Không dùng so toàn bộ state bất biến để cấm các cập nhật đúng này.

Bằng chứng mới của lượt sửa TS là snapshot/quan hệ fixture frontend và source manifest. JOIN/integrity/FK/CAS native của vòng review trước được ghi là bằng chứng nền, không báo lại như đã chạy mới. Không đọc/ghi dữ liệu Keychain/Agent/Library/iCloud thật.

# 7. Nghiệm thu có số đo — F1

Đếm riêng N=marketplaceRefreshIndex, S=githubConnectionStatus, R=appReadState. Mỗi case reset fixture và log số tăng thêm sau bước chuẩn bị. Các case dương đặt rõ repo enabled, đến hạn, không cooldown, không inflight, throttle cho phép; case âm đặt rõ nguyên nhân bị chặn. Đếm IPC không được mô tả thành số HTTP thực nhận tại GitHub.

## Auth-only và dữ liệu độc lập

| Case/điều kiện | Kết quả bắt buộc |
|---|---|
| Probe gốc đã có N=1; chỉ auth generation đổi; chạy toàn bộ effect đến settle | N vẫn 1; tăng thêm 0; catalog readback tự xếp thêm không quá 1 |
| Auth canonical đổi ở render trước, nextRefreshAt giữ nguyên/đổi/bị xóa ở render sau | Tăng N=0 ở cả hai render; observed key hấp thụ đủ, eligible revision không tiến vì auth-only |
| Chain mới độc lập sau auth nhận deadline mới đã quá hạn; điều kiện cho phép | Tăng N=1, mode auto; giữ hành vi cập nhật hiện có |
| Read độc lập tiếp theo nhận y hệt lịch vừa hấp thụ từ auth | Tăng N=0; không phát lại projection auth cũ |
| Auth và input độc lập thực sự bị gộp, theo cả hai thứ tự; lịch đổi và đủ điều kiện | Tăng N=1, không phải 0 hoặc 2; dấu độc lập không mất và không tái sử dụng sau apply |

## Trigger hiện có và timer

| Case/điều kiện | Kết quả bắt buộc |
|---|---|
| Mount hoặc cấu hình nguồn đổi, repo đủ điều kiện | Mỗi trigger riêng tăng N=1 auto; rerender/object mới cùng nội dung tăng 0 |
| Online khi đủ điều kiện; manual khi nguồn enabled nhưng chưa đến hạn | Online tăng N=1 auto; manual tăng N=1 manual theo hành vi hiện có |
| Auto khi nguồn tắt/chưa đến hạn/cooldown/throttle; request cùng owner đang chạy | Bị chặn: tăng 0; gọi trùng inflight dùng chung, tổng native job vẫn 1 |
| Timer tương lai; callback đến hạn hoặc chạy muộn; future deadline được thay hoặc xóa | Trước hạn tăng 0; deadline hợp lệ đủ điều kiện tăng 1; timer bị thay/xóa không chạy; không nhân đôi callback |
| Workspace/provider đổi hoặc unmount khi request/timer đang chờ | Không tăng N bởi callback owner cũ; 0 stale apply; timer/listener owner cũ còn hoạt động=0 |

Case âm chưa đến hạn/cooldown phải ghi rõ frontend gate hiện có thật sự chặn (ví dụ repo đã có live index, nextRefreshAt còn tương lai, hoặc RATE_LIMITED còn hạn); không áp expectation IPC=0 cho giới hạn chỉ được native chặn. Timer phải được kiểm với điều kiện throttle/cooldown cho phép và không cho phép riêng biệt; một callback hợp lệ không được coi là bắt buộc vượt quota. Auth-only chỉ điều chỉnh deadline tương lai vẫn được phục vụ khi timer thật đến hạn; không có lệnh tải tức thì chỉ vì projection.

Harness phải chạy đầy đủ các effect có thể gọi ensure và các lần rerender liên quan, thực hiện cleanup và fake timers, flush promise đến trạng thái ổn định có giới hạn. Không chỉ tìm một effect chứa chuỗi mpEnsureCatalog rồi dừng. Không thêm thư viện/khung test; tái sử dụng Vitest/React/harness hiện có, mở rộng đúng phần lịch chạy cần kiểm chứng.

# 8. Nghiệm thu có số đo — F2 và liên kết

| Case/điều kiện | Kết quả bắt buộc |
|---|---|
| Hint connecting/2; status accepted reconnect/2 có lý do native | S tăng 1 cho case không cạnh tranh; readError rỗng; Settings hiện lý do native; không thêm N hoặc R chỉ vì state-only |
| Có readError cũ; bắt đầu status read nhưng promise chưa trả | Lỗi còn nguyên trong lúc checking; marker chưa tiến; không hiện xác nhận thành công giả |
| Kết quả IPC lỗi hoặc lower-generation/superseded | Marker không tiến; không xóa lỗi cũ do bắt đầu flight; error thật được giữ; không tự retry sau settle |
| Hint generation 3; fresh status chỉ xác nhận 2; hoặc chưa canonical và IPC lỗi | Giữ canonical 2 + lỗi chưa hòa giải, hoặc undefined + lỗi thật; dữ liệu public hợp lệ vẫn apply |
| Shared flight có dirty follow-up, burst hint trùng rồi ổn định | Tối đa 1 inflight, tổng S không quá 2; chỉ accepted follow-up đủ điều kiện mới tiến marker; cùng hint queued không thêm S |

## Case liên quan phải được bảo toàn

| Case | Kết quả bắt buộc |
|---|---|
| Hint thấp hơn/khớp, thiếu auth khi đã canonical, hoặc quota-only | S tăng 0 chỉ vì hint đó; canonical không lùi |
| Generation/identity đổi thật một lần | R bổ sung không quá 1; N tăng 0 nếu auth-only; discovery cũ bị loại đúng contract |
| Status-only cùng generation; đã có discovery/detail đang mở | R/N bổ sung 0; dữ liệu/detail hợp lệ không tự mất |
| Bootstrap/unmount/Library swap và kết quả đến trễ | Không self-await hoặc stale apply/rerender; auth owner đúng; snapshot fixture còn liên kết |
| Error của thao tác connect/disconnect hoặc status.message native | Không bị quy tắc clear readError xóa nhầm; thứ tự ưu tiên thông báo giữ nguyên |

Đối chiếu fixture mục 6 trong các nhóm case trên. Đo số row/item lớn hơn 0, tham chiếu giải được và trường bất biến đúng; không chỉ kiểm object tồn tại hoặc so hai danh sách rỗng.

Các case error/timer phải settle hoặc hủy/join sạch, không để test treo rồi ghi nhận như pass. Nếu một case thất bại, xác định nguyên nhân và chạy lại đúng phần bị ảnh hưởng; không mở rộng thành smoke toàn ứng dụng.

# 9. Trình tự, kiểm chứng cuối và hoàn tác

| Bước sau khi được duyệt | Đầu ra | Ước tính |
|---|---|---|
| 1. Ghim nguồn và regression | Manifest/delta đúng; hai probe gốc đỏ; fixture và điều kiện đếm rõ | 15–25 phút |
| 2. Sửa F1 xuyên caller → readback → publication → page | Auth-only/mixed/độc lập và timer đạt ma trận; RefreshResult/fences giữ nguyên | 45–60 phút |
| 3. Sửa F2 tại coordinator | Marker đúng, không clear lỗi sớm; fresh status và hint chưa hòa giải tách đúng | 20–30 phút |
| 4. Kiểm chứng liên kết, hồi quy và build | Các case mục 7–8 xanh, một lượt suite frontend, npm run build/typecheck đạt | 30–45 phút |
| 5. So phạm vi và bàn giao | Patch riêng, log mới, số đo IPC/timer, snapshot fixture và giới hạn rõ | 10–15 phút |

Tổng dự kiến **120–175 phút**. Không chạy test trong lượt chỉnh kế hoạch. Sau khi triển khai chỉ chạy một lượt full frontend; chỉ lặp/mở rộng khi sửa mới, failure hoặc phụ thuộc mới đòi hỏi. Nếu Rust/Worker/persistence không đổi thì không lặp native lifecycle, full backend, maintenance/100MiB hoặc Worker tests.

**Native UI smoke dự kiến 0.** Không đăng nhập thật hoặc thao tác Keychain/dữ liệu Agent/iCloud thật. Nếu có khoảng trống nền tảng bắt buộc cần một smoke cô lập, báo bằng chứng và chốt riêng trước; không lấy smoke thay cho regression effect/timer.

Hồ sơ phải gồm manifest trước/sau, patch riêng F1/F2, hai regression đỏ→xanh, ma trận case–log–số IPC, cleanup timer/listener, snapshot liên kết trước/sau, suite/build exit code, phạm vi chưa kiểm chứng. Kết quả vòng trước chỉ làm nền; không gọi suite skipped hoặc native chưa chạy là đã đạt mới.

Hoàn tác đúng patch mới; không reset toàn worktree, xóa cache/nghiệp vụ hoặc can thiệp credential. Nếu nguồn drift, quan hệ fixture sai, kết quả old owner lọt qua hoặc có failure chưa giải thích thì chưa nghiệm thu; không che bằng đổi expectation hoặc nới budget.

# 10. Tự kiểm tra độ đầy đủ và phần cần duyệt

| Khoảng trống của bản 9/10 | Đã bổ sung trong bản này | Bằng chứng phải có sau triển khai |
|---|---|---|
| F1 chặn rộng mọi snapshot, có nguy cơ mất cập nhật hợp lệ | Cause tại caller, giữ qua queue/deferred; observed key và eligible revision; auth-only không chặn input độc lập | Auth-only 0, deadline độc lập mới quá hạn 1, mixed 1, cùng lịch phát lại 0 |
| F2 chưa chỉ rõ lúc clear readError | Bỏ clear đầu flight; acceptedReadId chỉ tiến sau guard; clear tại acceptance, kiểm lại hint trước hoàn tất | Lỗi còn khi chờ/lower-gen/drop; fresh same-gen đúng UI; hint cao hơn còn lỗi |
| Nghiệm thu còn chung chung | Ma trận IPC/ownership/timer, harness chạy đủ effect/cleanup và fixture có quan hệ giải được | Số đo cụ thể, dữ liệu bất biến/được phép đổi tách rõ, không stale apply |

Mức đầy đủ thiết kế mục tiêu **10/10**: đã có phương án cụ thể cho ba khoảng trống, phạm vi file, quy tắc dữ liệu, điều kiện đạt và rollback. Đây không phải cam kết ứng dụng đã hết lỗi hoặc mọi test chắc chắn đạt trước khi sửa.

Không còn quyết định sản phẩm mới cần chốt: yêu cầu giữ chức năng hiện có dẫn tới giữ cập nhật độc lập và chỉ loại trigger auth. Thông tin nguyên nhân/revision là chi tiết nội bộ để đáp ứng yêu cầu, không phải tính năng mới. Các lựa chọn kỹ thuật vẫn là đề xuất chờ duyệt.

Chỉ sau khi người dùng duyệt và yêu cầu triển khai mới bắt đầu code/test. Chưa sửa F1/F2 trong lượt này.

