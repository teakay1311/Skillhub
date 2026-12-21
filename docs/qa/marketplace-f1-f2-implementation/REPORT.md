# Kết quả triển khai F1/F2

**Đã triển khai hai lỗi theo kế hoạch đã duyệt.** Hai regression gốc đỏ trước sửa và xanh sau sửa; bộ frontend cuối cùng **184/184 test, 16 file**, build/typecheck và diff-check đều đạt. Không có failure chưa giải thích trong bộ kiểm chứng cuối cùng.

Mã nguồn sửa nằm tại `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Đây là worktree chứa toàn bộ công việc trước đó; không thay mã nguồn của checkout main trong lượt này. Không commit/merge/push/phát hành.

## Kết quả hai lỗi

| Lỗi | Điều đã sửa | Bằng chứng |
|---|---|---|
| F1: auth readback kích hoạt refresh thừa | Gắn nguyên nhân read/auth/independent tại caller, giữ qua queue/deferred theo owner; hấp thụ lịch auth-only nhưng chỉ công bố revision lịch đủ điều kiện. Marketplace không dùng raw auth generation/deadline làm trigger tức thì | Cùng probe: trước 1 → 2 lệnh, sau giữ 1. before.log và original-after.log |
| F2: readError giả che lý do native | acceptedReadId chỉ tiến khi coordinator chấp nhận kết quả; không clear readError đầu flight; fresh same-generation native status thắng hint cũ | Cùng probe: trước showsNativeReason=false, sau true; canonical vẫn reconnect/2 và activityMessage rỗng |

Đếm ở trên là lệnh IPC marketplaceRefreshIndex, không phải HTTP thực nhận tại GitHub. Không dùng kết quả mock để tuyên bố quota hoặc mạng thật đã được đo.

## Phạm vi thay đổi thực tế

| File | Thay đổi |
|---|---|
| src/state/AppContext.tsx | Private read cause/ownership, observed schedule/revision qua Context; acceptedReadId/readError; nối cause qua bootstrap, mutation và events |
| src/components/pages/MarketplacePage.tsx | Dùng revision lịch hợp lệ cùng config key; giữ online/manual/timer; cleanup và kiểm owner cho callback cũ |
| src/services/tauri/catalogService.ts | Readback callback nhận cause nội bộ cho CANCELLED/GITHUB_RECONNECT và các nhánh có sẵn; giữ RefreshResult/throttle/quota/fences |
| tests/github-marketplace-ordering.test.tsx | Hai probe review gốc làm regression |
| tests/github-marketplace-lifecycle.test.tsx | 32 case lifecycle/effect/timer, queue/ownership, acceptance/error và fixture dữ liệu liên kết |

Đúng **3 file chức năng TS sửa + 2 file test mới**. Trong 351 file source đầu vào, **348 file giữ nguyên**; manifest sau gồm 353 file. Không đổi AppState nghiệp vụ, native IPC/DTO, Rust, schema, dependency, Worker hoặc Keychain policy. Git HEAD giữ nguyên và git status chỉ phát sinh thêm hai file test ngoài inventory ban đầu.

## Ma trận hành vi đã kiểm chứng

| Luồng | Kết quả |
|---|---|
| Auth-only và quota projection ở render sau | 0 refresh tự động bổ sung; cùng lịch không bị phát lại ở read tiếp theo |
| Deadline độc lập mới quá hạn | Vẫn refresh 1 lần khi đủ điều kiện |
| Auth và input độc lập bị gộp, cả hai thứ tự | Giữ đúng 1 refresh; dấu độc lập không rò sang auth-only sau đó |
| Deferred event trong khi có write | Giữ input độc lập; lượt auth-only tiếp theo không được hợp thức hóa nhầm |
| CANCELLED/GITHUB_RECONNECT | Giữ cause auth, không auto refresh thừa; result tương ứng skipped/failed |
| Mount/config/online/manual/single-flight | Giữ trigger hợp lệ và mode auto/manual; gọi đồng thời vẫn một job |
| Chưa đến hạn/disabled/quota/throttle | Gate hiện có vẫn chặn theo điều kiện fixture; manual chưa đến hạn vẫn gọi được |
| Timer đúng hạn/chạy muộn/thay deadline/xóa deadline | Callback hợp lệ hoạt động một lần, deadline cũ không chạy, deadline mới chạy đúng lịch |
| Library swap/provider unmount | Callback owner cũ không mở request; timer/listener được cleanup; input Library cũ không cấp quyền cho owner mới |
| Job cũ hoàn tất sau auth đổi | Không clear refreshing của job mới |
| Same-generation state/subject hint cũ | Canonical native được chấp nhận thắng; lý do native hiển thị; không readError giả |
| Lỗi cũ trong lúc checking, IPC failure/lower-generation/superseded | Không clear sớm; không nhận kết quả bị bỏ là acceptance; fresh acceptance hợp lệ mới giải quyết lỗi |
| Shared status flight có dirty follow-up | Một inflight; tổng 2 status reads trong burst ổn định; response đầu không clear lỗi |
| Hint còn cao hơn canonical, quota-only, old provider, action error | Giữ cảnh báo chưa hòa giải/cache; quota-only không đọc status; không stale apply hoặc xóa nhầm lỗi thao tác |

Chi tiết số đo ở `lifecycle-evidence.json`, `acceptance-matrix.json` và log. Case auth/quota hai render có thêm một lệnh CANCELLED được test chủ động gọi để ép readback; số đó được ghi riêng là explicitCancelledCommand, không tính nhầm thành auto refresh. Probe gốc giữ nguyên cho kết quả trước/sau 2 → 1 tổng lệnh.

## Dữ liệu liên kết trước/sau

Một fixture qua provider/bridge thật có group tùy chỉnh, Skill active revision 4, package được tham chiếu trong fixture, Agent, physical installation, consumer link và editor draft chưa lưu. Các liên kết được kiểm: Skill.groupUuid giải đúng group; packageHash giải đúng package/nội dung/file; installation.ownerSkillUuid và stable UI ID trỏ cùng Skill; installation.agentUuid giải đúng Agent; draft trỏ cùng Skill.

Đã lưu **8 snapshot thực**: before, auth-only, independent, ipc-failure, lower-generation, independent-event, mixed-queue, unmount. So sánh cho thấy items/UUID/revision/group/package, Agent config, installation/consumer keys, editor text/base hash, stable ID mapping, Library/workspace và sync state giữ nguyên. Xem `linked-data-before-after.json`.

Đây là fixture frontend trong RAM, không phải bảng SQLite/CAS hoặc Agent thật. Kết quả native integrity/FK của vòng review trước chỉ làm nền và không được báo thành lần kiểm chứng mới.

## Lệnh kiểm chứng cuối

| Check | Kết quả | Log |
|---|---|---|
| Hai probe trước sửa | 2 failed đúng F1/F2, exit 1 | before.log |
| Hai probe sau sửa | 2/2 pass, exit 0 | original-after.log |
| Bộ auth/catalog/ordering/lifecycle tập trung | 74/74 pass, exit 0 | focused-final.log |
| Toàn suite frontend cuối | 184/184 pass, 16 file, exit 0 | frontend-verified.log |
| npm run build (tsc -b + vite build) | Pass, exit 0 | build-verified.log |
| git --no-pager diff --check | Pass, exit 0 | diff-check.log |

Một lượt full frontend đã chạy trước khi bổ sung lưu snapshot/kiểm tra package và mixed-queue vào fixture; lượt cuối ở trên chạy lại vì test source mới thay đổi. Không lặp native/backend/Worker/maintenance khi không đổi. Các log trung gian được giữ để truy vết, không dùng thay kết quả cuối. `commands.json` ghi lệnh, exit code và log nghiệm thu.

## Giới hạn và hồ sơ hoàn tác

**0 native UI smoke**, không đăng nhập GitHub thật và không truy cập Keychain/Agent/Library/iCloud thật. Harness SSR giữ refs/state/callbacks, thực hiện tất cả effect được ghi nhận theo dependency và cleanup, dùng fake timers; native IPC được mock. Không gọi đây là browser DOM, native UI hoặc live GitHub test.

Các regression frontend Marketplace/cache/detail/discovery, bridge, editor/discard và parity đều nằm trong suite đã qua. Bằng chứng này xác nhận các luồng liên quan được kiểm thử; không khẳng định mọi chức năng trên máy thật đã được chạy lại.

Không chạy open-code-review riêng trong lượt triển khai này. Chưa build DMG, commit, merge, push hoặc deploy. Hồ sơ có approved-plan.md, approval.json, source-before/source-after, change-scope/source-integrity, implementation.patch, command logs và snapshot fixture. Rollback chỉ delta F1/F2 trong patch; không reset worktree đang chứa công việc cũ.
