# Khép hai lỗi R1 về rescan và nguồn lịch sử

Sửa đúng hai lỗi R1 đã kiểm chứng trong review mới nhất: scan nguồn dùng chung không tự tạo lại yêu cầu quét; kết quả đọc giữ đúng phân loại category lịch sử đã được chứng minh. Đây là kế hoạch đề xuất để duyệt, chưa sửa code và chưa chạy thêm test trong lượt lập kế hoạch.

# 1. Mục tiêu, căn cứ và phạm vi

Worktree triển khai dự kiến là `codex/antigravity-v015-fixes` tại `/Users/teakay/.codex/worktrees/antigravity-v015-fixes/Skillhub`, HEAD nền `61c02e19978f0e09244c796394d17ee968a0682a`. Nhánh còn các sửa đổi chưa commit của nhiều vòng trước; khóa baseline dirty mới trước khi sửa và giữ nguyên main.

| Lỗi | Bằng chứng review gần nhất | Kết quả cần đạt |
|---|---|---|
| R1-RESCAN — Medium | Hermes personal và declared plugin root cùng target: hai scan thành công vẫn pending=[1,1]; personal-only=[0,0] | Hai scan hợp lệ trả pending=[0,0] cho ca này; target shared vẫn protected và không được ghi/xóa |
| R1-HISTORY — Low | Đổi Global root Hermes sau scan: history classifier trả personal, projection lại ownership=protected, tracked=false | Projection dùng cùng evidence lịch sử để giữ đúng namespace; nguồn mất cấu hình vẫn untracked/chỉ đọc, không tự được ghi |

Bằng chứng cục bộ: `/private/tmp/skillhub-r1r2-review-latest/REVIEW.md`, `findings.json`, `probes.rs`, `probes-focused.log`, `review-source-manifest.json`. Đây là kết quả review trước sửa. Trong lượt lập kế hoạch đã đối chiếu lại 515 file của manifest: chưa có file nào đổi kể từ review.

Baseline review: 255 test Rust + 5 repair + 92 frontend đạt; hai probe R1 bổ sung thất bại và đối chứng personal đạt; build/check đạt. Reader release p95 232,323542 ms, payload 1.823.890 bytes, fixture 429 Skill/448 target/2.109 binding. Các số này không được trình bày là bằng chứng sau đợt sửa mới.

Phạm vi chỉ gồm hai finding trên cùng phần caller/test bắt buộc để sửa đúng chúng. Giữ các bản sửa R2 đã đạt, chính sách symlink và bảo vệ nguồn, luồng cấp grant/xác nhận, UI/DTO/schema/định dạng lưu/backup/dependency. Không thêm tính năng hoặc adapter; không commit, merge, push, build DMG hay release trong đợt này. QA dùng DB/thư mục tạm, không mở Library/Agent/iCloud thật.

# 2. Phương án sửa R1-RESCAN

Nguyên nhân tại `scanner.rs:1173–1188`: `location_type` là thông tin của location/physical target đã gom từ nhiều nguồn, có thể phụ thuộc nguồn được duyệt đầu. Hàm lại so thông tin này với namespace riêng từng binding. Vì vậy location plugin hợp lệ do nguồn độc lập bị hiểu thành quyền cũ sai của Hermes personal. `scan_cache.current` xóa yêu cầu cũ cho root đã scan thành công rồi tính mismatch từ run mới, làm pending xuất hiện lại.

**Sửa phép xác định mismatch tại nguồn, giữ cơ chế hoàn tất scan.** Trong `changed_permission_roots`, lập index một lần từ roots hiện hành và nhóm các binding của cache đã validate theo `(candidate_id, physical_key)`. Khi một location mang nhãn plugin/enterprise/bundled, xét toàn bộ context liên quan đúng identity/entry/target để biết nhãn bảo vệ đó có được một nguồn độc lập hợp lệ giải thích hay không.

Giữ riêng phép so `binding.read_only != root.read_only` theo `RootIdentity`. Đây là thay đổi quyền thật và không được một nguồn khác che mất. Với phần suy từ location type, chỉ đánh dấu root personal khi nhãn protected cũ thực sự không được context bảo vệ tương ứng giải thích; không coi nhãn plugin chung là cờ của mọi binding.

Không ép location type chung phải bằng nhãn của từng nguồn và không dựa vào thứ tự nguồn đầu tiên. Location personal từ một nguồn duyệt trước cũng có thể cùng tồn tại với nguồn protected phía sau; quyền cuối vẫn phải tổng hợp theo quy tắc có nguồn bảo vệ thì chặn. So sánh namespace tách khỏi symlink/live OS guards vốn có.

| Tình huống | Pending mong muốn | Quyền đích |
|---|---|---|
| Shared personal + protected, evidence mới nhất đúng | Không tự sinh pending do nhãn location chung | Protected |
| Personal-only, evidence đúng | Không pending | Theo grant hiện có |
| Legacy personal bị gắn plugin/ownership protected sai, binding false | Vẫn pending đúng root, kể cả thiếu display cache nếu policy/registry còn evidence | Chưa nới quyền trước rescan |
| Binding read_only khác root hiện hành | Vẫn pending đúng RootIdentity | Giữ chặn theo guard hiện có |
| Scan lỗi/hủy/mất quyền hoặc chỉ scan root khác | Không xóa yêu cầu xác minh thật còn tồn tại | Giữ dữ liệu/quyền hiện có |

Giữ `scan_cache.current/finish_scan/remember_permission_changes` làm nơi quản lý pending, dirty roots, watcher và checkpoint. Không dùng `pending.clear()`, không ép `needs_rescan=0`, không bỏ kiểm legacy hoặc chỉ coi có một run completed là đã xác minh mọi root.

Helper so sánh trong pha pending tiếp tục thuần theo roots/cache đã validate; không truy vấn DB hoặc gọi ngược `scan_cache.current`, mutation guard hay resolver lịch sử từ classifier. Nếu cần chia sẻ một predicate nhỏ giữa hai caller thì tái dùng `ContextIndex`, không thêm framework quyền.

## 2.1. Pending giả đã được lưu: mở lại, scan một phần và scan toàn phần

Dùng fixture có hai root vẫn còn cấu hình: F mang pending giả đã persist từ lỗi shared, R có yêu cầu xác minh thật; thêm watcher pending độc lập. F/R là ký hiệu trong test, không phải loại trạng thái hoặc metadata mới. Chụp RESCAN_META, pending/dirty roots, watcher/checkpoint, needs_rescan và dữ liệu liên kết trước khi đóng DB.

Tái mở DB fixture và gọi lại đúng transaction startup permission-invalidation hiện có; không bật native app/watchers thật. Pending đã lưu không được tự xóa khi đọc hoặc startup chỉ vì phép suy mới đã hết mismatch. `finish_scan` vẫn là nơi retire đúng successful RootIdentity.

| Thao tác sau reopen | Pending mong muốn | Watcher và needs_rescan |
|---|---|---|
| Chỉ đọc projection/current | Giữ {F,R}; reader không ghi DB | Giữ nguyên |
| Startup permission-invalidation | Giữ {F,R}; chỉ persistence hiện có, atomic/idempotent | Giữ cảnh báo đúng state |
| Scan root khác; F lỗi/hủy/mất quyền | F và R còn pending nếu chưa được xác minh thành công | Không dọn warning không liên quan |
| Scan thành công đúng F, kể cả partial | Xóa F, giữ R | Watcher độc lập còn; needs_rescan vẫn true |
| Scan partial thành công đúng R sau đó | Không còn F/R nếu đều đã xác minh; giữ root dirty/pending khác nếu có | Partial không tự xóa watcher |
| Full scan đủ roots, không lỗi/hủy, checkpoint và epoch khớp | Pending/dirty rỗng theo outcome hợp lệ | Chỉ lúc này watcher được clear theo điều kiện hiện có; needs_rescan=false nếu không còn nguyên nhân khác |

Đo zero DB writes riêng cho reader bằng total_changes và snapshot liên quan. Startup được phép ghi metadata invalidation/log hợp lệ như hiện tại, nhưng không đổi Skill/FTS/owner/consumers/grant/bytes nguồn; gọi startup lặp không tạo invalidation mới vô cớ. Không áp điều kiện zero writes của projection sang transaction startup.

Thêm một ca checkpoint/epoch đổi sau lúc bắt đầu scan để chứng minh full scan cũ không xóa watcher mới. Nếu root bị gỡ cấu hình, giữ semantics lọc pending/root untracked hiện có; không dùng việc root biến mất làm bằng chứng cho phép ghi nguồn lịch sử.

Quy tắc RESCAN là một chiều đối với nhãn location: giữ phát hiện binding flag thay đổi; chỉ xem nhãn protected cũ là nghi vấn của nguồn personal khi không có context bảo vệ đúng identity giải thích. Không dùng phép so đối xứng old_location_protected != aggregate_current_protected, vì location personal được duyệt trước vẫn có thể thuộc physical target shared hợp lệ đang protected.

# 3. Phương án sửa R1-HISTORY

Nguyên nhân tại `scanner.rs:1206` và nhánh untracked `1325–1330`: projection chỉ có `ContextIndex::from_roots`. Policy/registry đã có builder `with_history`, nên cùng một category có evidence lịch sử đủ lại cho hai kết luận namespace khác nhau khi root hiện hành bị gỡ.

**Dùng builder context có evidence lịch sử một lần cho pha projection.** Ưu tiên tái dùng `source_registry::context_index(conn, roots)`/`bindings` và `ContextIndex::with_history` đã có. Đối chiếu với đầy đủ binding của cache đã validate; không chỉ lấy một Agent, binding đầu hoặc tập đã lọc chỉ còn writable. Chỉ hợp nhất bổ sung khi luồng hiện có thực sự cần; dedup theo RootIdentity/entry và giữ thông tin bảo vệ, không lấy bản personal để ghi đè nguồn protected.

Index phải bao quát các nguồn cùng physical target để nguồn protected/read-only/symlink hoặc provenance chưa rõ còn hiệu lực tiếp tục thắng. Giữ các guard malformed/future/unresolved và identity của registry/policy. Không dùng cờ read_only=false, ancestor path hoặc owner UUID đơn lẻ làm chứng cứ nguồn personal.

Điều kiện nhận category lịch sử giữ nguyên: Agent Hermes còn tồn tại và categorized; run v2 hợp lệ, thành công gần nhất có parent/child cùng Agent/root UUID/scope/Project; parent/containment không mơ hồ; binding và live entry/target/physical identity khớp; không có context độc lập bảo vệ chưa được giải quyết. Thiếu Agent/capability/cache/parent hoặc identity lệch thì giữ protected/unresolved theo luồng hiện có.

Áp dụng cùng index trong cả nhánh untracked và tracked, giữ `live_path_guard` riêng. Không đặt mọi ownership protected thành unmanaged/adopted chỉ vì có một bằng chứng personal; evidence cũ sai cần pending/rescan vẫn theo cơ chế hiện có. Không tạo grant từ owner UUID hoặc cache.

**Phân loại personal không đồng nghĩa được đọc/ghi lại nguồn đã mất cấu hình.** Với ca history đủ nhưng root không còn hiện hành: `tracked=false`, `has_writable=false`; giữ việc xóa `skill_md/files/content_hash/description` khi không còn nguồn đọc hợp lệ. Không tự xóa nhu cầu rescan, sửa availability hoặc mở thao tác adopt/update/uninstall ngoài guard hiện hành.

Projection phải chỉ đọc: không gọi `source_registry::ensure`, reconcile, save metadata hoặc migration. Kiểm `total_changes` và snapshot DB trước/sau các reader; không tạo vòng `projection → history → scan_cache → projection`. Lỗi query phải theo cơ chế lỗi hiện có, không nuốt lỗi thành personal.

## 3.1. Thứ tự dùng evidence và xử lý cache/registry/policy khác nhau

Phân biệt hai kết luận: namespace của nguồn và quyền quản lý bản cài. Root hiện hành quyết định context namespace đúng identity; grant/base_ownership và các guard policy/registry vẫn quyết định có được mutation hay không. Bảng dưới chỉ cụ thể hóa cơ chế hiện có để hai caller nhất quán, không thay chính sách quyền.

| Evidence gặp nhau | Cách sử dụng | Điều không được suy ra |
|---|---|---|
| Root hiện hành và binding khớp Agent/root UUID, scope/Project, entry/target/physical identity | Dùng declared-root context; category kế thừa cha; live system/OS checks giữ riêng | Root personal không tự tạo grant |
| Nhiều nguồn cùng target, có một nguồn protected/read-only/symlink hoặc unresolved còn hiệu lực | Tổng hợp toàn bộ; giữ bảo vệ/chặn của nguồn đó | Không chọn riêng binding personal để loại nguồn bảo vệ |
| Cache personal mới hơn nhưng registry/policy còn evidence protected chưa được bác bỏ | Cache phục vụ projection; không ghi đè protection chỉ theo timestamp. Giữ chặn/cần xác minh theo guard hiện có | Mới hơn không đồng nghĩa có quyền nới bảo vệ |
| Registry hiện có hợp lệ và cache cũ khác nội dung | Tái dùng registry view/context builder làm evidence hiện hành của registry; cache không tự thay record đã xác minh. Vẫn giữ policy/grant/unresolved guard còn hiệu lực | Không chọn nguồn dữ liệu thuận lợi để nâng ownership |
| Chỉ có history category đủ điều kiện mục 3 | Dùng successful v2 gần nhất đúng identity có parent/child và live checks; giữ untracked/read-only nếu root đã mất | History personal không phục hồi quyền đọc/ghi hoặc owner grant |
| Evidence trùng đúng identity/entry/target | Dedup ở tập quyết định, giữ thông tin nguồn cần thiết; không đếm thành hai consumer hoặc ghi lại dữ liệu chỉ để dedup | Không gộp theo tên Agent/Skill hoặc chỉ theo path |
| Evidence lệch physical identity, entry bị thay, metadata malformed/future hoặc mâu thuẫn chưa xác minh | Giữ unknown/protected/blocking theo luồng hiện có; query errors được truyền ra | Không nuốt lỗi hoặc mặc định personal |
| Registry không có record hiện hành hợp lệ | Tái dùng fallback policy/observations/cache validated của registry view, giữ marker malformed/unresolved nếu có | Không coi việc thiếu record là bằng chứng personal |
| Protected evidence cũ đã được scan thành công đúng root thay thế trong registry/policy | Dùng kết quả reconcile/apply_scan đã commit theo guard hiện có; không hợp nhất ngược cache protected cũ vào snapshot quyết định | Không giữ chặn vĩnh viễn do union toàn bộ lịch sử |

Chỉ một scan thành công mới hơn, đúng RootIdentity và xác minh entry/target còn hiệu lực hoặc nguồn bảo vệ đã được loại bỏ theo guard hiện có mới được cập nhật protection evidence. Scan failed/cancelled, scan root khác, Agent bị xóa hoặc cache bị lọc không phải bằng chứng một alias/protected entry đã biến mất. Projection không ghi reconcile hoặc xóa record để làm dữ liệu khớp. Việc gỡ alias được người dùng xác nhận và validate theo luồng unlink hiện có vẫn giữ nguyên; phần bổ sung này không thay cơ chế mutation đã có hoặc bắt mọi thao tác phải đi qua một flow mới.

Ở cùng RootIdentity/entry, giữ luật thứ tự run hiện có (started_at/rowid và last_outcome_run_uuid nơi đang dùng); không tạo đồng hồ hoặc field version mới. Với nhiều context, giữ từng nguồn riêng dù cùng path, và kiểm physical identity trước khi hợp nhất. Bản mới hơn chỉ được thay evidence của chính root đã được xác minh, không retire protection của root khác.

QA dùng các cặp mâu thuẫn hữu hạn: cache personal/registry protected, cache protected/registry đã được scan đúng root xác minh personal, policy còn alias live, metadata future/malformed, và physical key/inode thay. Kỳ vọng phải tách namespace label khỏi mutation guard; không đòi giữ sai namespace plugin khi history personal đã được chứng minh, nhưng cũng không cho bỏ chặn unresolved.

# 4. Các phần liên quan cần điều chỉnh hoặc kiểm lại

| File/phần | Công việc dự kiến | Ranh giới |
|---|---|---|
| `scanner.rs::changed_permission_roots` | Sửa so nhãn location chung với context từng nguồn; nhóm/index evidence một lần | Giữ legacy mismatch thật, RootIdentity và kiểu trả về |
| `scanner.rs::current_scan_result` | Dựng context có lịch sử và dùng cho cả hai nhánh projection | Giữ grouping, tracked/readability, content redaction và API chỉ đọc |
| `source_policy.rs::ContextIndex` | Tái sử dụng namespace/history builder; có thể thêm counter history nhỏ chỉ trong cfg(test) | Giữ provenance, grant/base_ownership, live/alias protection; không resolver mới |
| `source_registry.rs` | Tái dùng view/context_index; chỉ thêm snapshot nội bộ chỉ đọc nếu cần giữ marker competing/malformed/unresolved | Không thêm lưu trữ hoặc normalize/write từ reader |
| `scan_cache.rs`, startup `commands.rs` | Kiểm current/finish/startup không tái tạo pending giả, vẫn giữ pending thật | Mặc định không sửa semantics hoặc caller startup |
| `agents.rs`, `linked_sources.rs`, `installer.rs` | Kiểm category inheritance, declared root, preview/validate/apply và shared protection | Không mở quyền hoặc thay flow xác nhận/cài/gỡ |
| `antigravity_regressions.rs` và test hiện có | Đưa hai probe và đối chứng vào QA, tham số hóa; tái dùng fault/snapshot helper | Không thêm framework/hook nếu fixture hiện có đủ |
| Frontend/state bridge, R2 upload/sync | Chạy hồi quy liên quan và kiểm contract/hash | Không có lý do đã xác minh để sửa TS/DTO/R2 |

Mục tiêu tối thiểu là sửa `scanner.rs` và regression test; `source_policy.rs`/`source_registry.rs` chỉ được chỉnh nếu cần nối đúng evidence đã có. Danh sách trên không phải cho phép refactor mọi file. Mọi file thực sự đổi phải có liên hệ rõ với R1-RESCAN hoặc R1-HISTORY trong báo cáo bàn giao.

# 5. Giữ dữ liệu liên kết và tính năng hiện có

Đối chiếu theo danh tính, không theo tên hiển thị: Skill UUID/group/package hash/revision/state; FTS; physical key/canonical path/owner/ownership/presence; Agent consumers với scope/Project; policy/grant/registry; pending/needs_rescan và bytes/inode nguồn. Thêm case nguồn shared, scope và nguồn lịch sử để tránh dữ liệu của Agent khác bị thay theo Agent đang xem.

Reader projection phải giữ snapshot DB nguyên vẹn. Rescan thành công chỉ thay evidence/quyền/pending đúng phạm vi được phép trong transaction hiện có; không tự đổi UUID, group, package hash, owner, physical identity hoặc gỡ bản cài. Khi test có thao tác quản lý hợp lệ, chỉ đối chiếu những trường đúng semantics thao tác đó, không đòi mọi timestamp/revision luôn bất biến.

Tái dùng tám biến thể fault hiện có (có/không display cache × startup/policy/registry/SQL muộn) và các kiểm integrity_check/foreign_key_check. Sau lỗi, phần liên kết thuộc cùng transaction phải rollback; giữ bytes/inode Agent. Không đổi đơn vị commit batch hiện có hoặc đòi rollback các item đã commit trước đó.

Giữ các luồng import/editor/draft/FTS, group/trash/purge/orphan, selected alias unlink, shared consumers, install/update/uninstall, backup/restore/storage move, Marketplace và R2 sync. Chỉ kiểm nhóm liên quan bằng test hiện có; lỗi ngoài phạm vi nếu phát hiện được ghi riêng, chưa tự sửa.

# 6. Ma trận kiểm chứng tập trung sau khi được duyệt

| Nhóm | Ca cần có | Tiêu chí đạt |
|---|---|---|
| RESCAN — ca gốc và thứ tự | Hai nguồn shared; personal-only; đảo thứ tự Agent/nguồn; scan lặp hai lần | Shared pending=[0,0], personal=[0,0]; quyền shared vẫn protected; không phụ thuộc nguồn đầu tiên |
| RESCAN — phạm vi xác minh | Scan một phần/root khác; lỗi/hủy/mất quyền; watcher/checkpoint và thay cấu hình | Không xóa pending thật của root chưa được xác minh; không tái tạo pending giả khi evidence đủ; không dọn warning không liên quan |
| RESCAN — legacy | Nhãn plugin/ownership protected sai + binding false; thay read_only thật; có/không cache; 8 fault variants sẵn có | Đúng tập RootIdentity pending; chỉ rescan thành công mới reconcile; rollback/idempotency đạt |
| HISTORY — ca gốc | Scan Hermes custom → đổi Global root bằng API → đọc projection nhiều lần; so registry/classifier | Namespace/ownership nhất quán theo evidence đủ; tracked=false, writable=false, không phục hồi nội dung hoặc ghi DB |
| HISTORY — nguồn cạnh tranh/thiếu evidence | Protected hiện hành/lịch sử; thiếu Agent/capability/cache/parent; identity/inode thay; malformed/future/unresolved | Không nới bảo vệ hoặc suy grant; giữ read-only/blocking theo guard hiện có |
| Luồng liên quan | Mixed batch personal/protected; alias unlink; cập nhật/gỡ; Global/Project restore; metadata/draft/FTS; R2 regressions | Target protected không đổi bytes/inode; nguồn khác/UUID/group/hash/consumer scope không bị thay ngoài ý định |
| Pending đã persist | {F,R}+watcher → reopen/startup → partial/full/fail/cancel/checkpoint đổi | Chỉ successful root tương ứng retire pending; reader zero writes; warning khác còn nguyên |
| Evidence mâu thuẫn | Cache/registry/policy trùng hoặc khác thời điểm; alias live; malformed/physical identity lệch | Áp đúng mục 3.1; không gộp identity khác hoặc tự nới quyền |
| History cost | 12 Skill/2 category/8 completed runs, root đã đổi; fast path đối chứng | Nhánh history thật được gọi; builder không lặp theo binding; hai gate reader đạt |

Đưa hai probe review thất bại và đối chứng personal đang có vào regression QA chính thức, tham số hóa các biến thể thay vì nhân nhiều fixture. Cần có ít nhất một ca legacy personal-only vẫn đỏ nếu ai đơn giản xóa toàn bộ phép so location type; test shared không được xanh bằng nới quyền đích protected.

Sau khi nhóm đích xanh, chạy một lượt Rust all-targets mặc định song song, một `cargo check --all-targets`, một lượt frontend suite sẵn có để giữ contract state bridge/scope/parity. Giữ bỏ đúng test ZIP 100 MiB ngoài phạm vi; không chạy benchmark rộng, live GitHub/iCloud hoặc UI smoke mới. Frontend production build chỉ cần nếu phát sinh sửa TS/config; theo phương án hiện tại không dự kiến sửa phần đó.

Vì reader thêm đường lấy evidence lịch sử, chạy một lượt reader release có kiểm soát trên fixture cũ: 429 Skill/448 target/2.109 binding, payload ≤3 MiB, p95 ≤250 ms. Không chạy cùng workload nặng; không nới ngưỡng/bớt fixture/lặp đến khi tình cờ xanh. Nếu thất bại, giữ log, tìm nguyên nhân và chỉ chạy lại sau thay đổi liên quan hoặc có bằng chứng nhiễu.

## 6.1. Kiểm chứng nhánh lịch sử thật với fixture hữu hạn

Giữ fixture reader 429/448/2.109 và bổ sung một biến thể nhỏ tái dùng helper QA: 12 Skill trong 2 category Hermes dưới root custom, 8 completed scans hợp lệ trước khi đổi Global root qua API. Chọn hai category `web/.claude/plugins` và `data/.codex/extensions` để sau khi root đổi, missing_contexts=2 và nhánh history chắc chắn được dùng. Giữ cache cuối có observations cũ cùng registry/policy hợp lệ; không giả lập builder trả sẵn personal. Category thuần như web/plugins không đủ để kiểm đường fallback này.

Trong biến thể history: đọc projection lặp, kiểm namespace đúng với registry/classifier nhưng tracked=false/has_writable=false, không hiện lại nội dung khi mất nguồn đọc hợp lệ, không thay snapshot DB hay bytes/inode nguồn. Giữ nhánh đối chứng không có missing context để chứng minh fast path không duyệt lịch sử.

Đếm chi phí phần history: đúng 2 missing category contexts; builder/history walk không quá một lần cho mỗi pha projection, không lặp theo 12 Skill/binding; history_rows_examined từ 1 đến 8 cho fixture này và dừng khi đã giải quyết đủ context. Đối chứng fast path phải có missing_contexts=0 và history walk/query=0. Không đặt trần một SQL query cho toàn reader vì registry/policy đã có các truy vấn hợp lệ khác.

Hiện chưa có counter history tái dùng trong source_policy.rs. Cho phép một counter cfg(test) nhỏ tại ranh giới builder, giới hạn theo DB/root fixture và tự dọn; không serialize cả suite, thêm dependency hoặc telemetry production. Kiểm call graph kèm số đếm để phân biệt history builder với chi phí registry view hiện có; không tạo framework fault/counter mới.

Một lượt reader release chạy nối tiếp hai fixture, không workload nặng khác; mỗi fixture dùng 1 warm-up và 5 mẫu như reader hiện có. Giữ p95≤250 ms và payload≤3 MiB cho từng fixture. Ghi kết quả riêng, không so trực tiếp thời gian hai fixture khác kích thước để kết luận nhanh hơn.

Chỉ coi hiệu năng đạt khi cả gate reader cũ và ca history thật đều đạt trên source cuối. Nếu không đạt, giữ log và thu hẹp chi phí đúng nhánh R1; không nới threshold, lặp đến khi xanh, thêm cache production hoặc refactor ngoài phạm vi khi chưa có căn cứ.

Không tạo test/hook mới cho native events hoặc upload OS trong đợt R1 này. Tiếp tục ghi rõ rằng ca service/DB không chứng nhận iCloud thật hoặc event native end-to-end; đây là giới hạn kiểm chứng từ review trước, không phải hai finding đang sửa.

# 7. Thứ tự triển khai, bằng chứng và rollback

| Bước | Công việc sau khi duyệt | Hoàn tất khi |
|---|---|---|
| 1. Khóa baseline | Đối chiếu source hiện tại với manifest review, lưu hash/diff dirty mới và hai probe gốc | Không mất sửa đổi cũ; hai lỗi tái hiện đúng trên baseline mới |
| 2. Sửa R1-RESCAN | Nối phép so namespace theo đủ context, giữ mismatch từng binding và semantics scan_cache | Probe shared/đối chứng, legacy và protected-wins đạt |
| 3. Sửa R1-HISTORY | Dùng builder lịch sử trong projection, giữ unknown/untracked/read-only và reader thuần | Probe history, nguồn cạnh tranh, thiếu evidence và zero DB writes đạt |
| 4. Nghiệm thu | Nhóm đích → rollback/data checks → một lượt hồi quy/check/frontend → reader riêng | Đạt ma trận R1, gate dữ liệu/I/O/reader; không nới kỳ vọng test để che lỗi |
| 5. Bàn giao | Report theo từng finding, log red/green, snapshot trước/sau/lặp, source manifest và diff riêng vòng này | Cả hai finding đóng bằng bằng chứng; liệt kê giới hạn/case chưa kiểm và file thực sự đổi |

Ước tính **2–3 giờ triển khai và kiểm chứng** cho phạm vi này: khoảng 15 phút khóa baseline, 60–90 phút hai điểm sửa, 30–45 phút QA/gate và 15 phút đóng gói bằng chứng. Đây là ước tính, không phải công việc đã thực hiện trong lượt lập kế hoạch.

Lưu QA của vòng mới trong thư mục riêng, giữ nguyên báo cáo review và QA cũ theo thời điểm. Snapshot rollback so sánh đầy đủ phần transaction lỗi; rescan lặp so quan hệ và permission metadata sau khi ghi rõ phần loại trừ scan bookkeeping như candidate/run IDs, last_scan_at. Observations tăng theo scan không được tính nhầm thành nhân bản Skill/consumer.

Rollback code chỉ áp dụng delta của vòng mới sau khi đối chiếu source hiện tại. Không dùng reset/checkout toàn file về HEAD vì sẽ xóa các sửa đổi trước; không tự rollback dữ liệu thật hoặc cấp lại quyền để khớp code cũ. Dữ liệu QA tách riêng nên không cần migration dữ liệu người dùng.

# 8. Điều cần chốt

Không có quyết định sản phẩm mới cần hỏi: quy tắc protected-wins, nguồn mất cấu hình chỉ đọc và không tự cấp grant đã được xác định. Phương án kỹ thuật trong tài liệu đang chờ duyệt triển khai. Nếu chỉ có thể đáp ứng bằng đổi schema/provenance format, chính sách quyền/symlink hoặc chạm dữ liệu thật, dừng phần phụ thuộc và báo phạm vi phát sinh trước khi làm.

Lượt lập kế hoạch này chỉ đọc source/log có sẵn, nghiên cứu quan hệ caller và soạn brief. Chưa sửa code, thêm test vào repository, chạy test/probe/benchmark, commit hoặc phát hành.

# 9. Tự đánh giá sau điều chỉnh: 10/10 về độ sẵn sàng của kế hoạch

Độ đầy đủ thông tin: **10/10**. Hiệu quả triển khai và kiểm soát hồi quy: **10/10**. Kiểm soát phạm vi: **10/10**. Điểm đánh giá áp dụng cho mức cụ thể và khả năng nghiệm thu của kế hoạch trong hai finding R1; không chứng nhận phần mềm không còn lỗi.

Ba khoảng trống của bản 9/10 đã được đưa vào phần thiết kế và ma trận nghiệm thu: pending persist tại mục 2.1, quy tắc evidence tại mục 3.1 và nhánh history thật tại mục 6.1. Chúng không tạo finding code hoặc tính năng mới ngoài hai lỗi R1.

| Tiêu chí | Nội dung đã hoàn thiện | Bằng chứng phải có khi bàn giao |
|---|---|---|
| Pending giả đã persist | Reopen/startup, partial/full scan, pending thật và watcher/checkpoint được tách rõ | Snapshot từng bước; exact successful roots; rollback và startup idempotency |
| Evidence không đồng nhất | Có bảng identity/nguồn/thời điểm, protected-wins và điều kiện retire protection | Ca cache/registry/policy mâu thuẫn; nguồn khác và grant giữ nguyên |
| History performance | Có fixture 12/2/8 thực sự đi nhánh history, số đếm theo pha và gate reader | Counter/call graph, zero reader writes, log riêng hai fixture trên source cuối |

Các điều chỉnh nằm trong hai lỗi R1, giữ schema/DTO/dependency, chính sách quyền và các chức năng hiện có. Tiêu chí đã đủ để nghiệm thu có bằng chứng; kết quả thực tế vẫn phải được kiểm chứng sau khi người dùng duyệt triển khai.

Lượt điều chỉnh này chỉ đọc kế hoạch/comment/source có sẵn và cập nhật brief. Chưa sửa code, tạo test/counter trong repository, chạy test/probe/benchmark, commit hoặc phát hành. Kế hoạch vẫn draft, chờ duyệt triển khai.
