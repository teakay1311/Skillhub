# Review R1 Marketplace: chưa phát hiện lỗi mới

**Kết luận:** thay đổi R1 hiện tại thực hiện đúng phương án đã duyệt và đạt các điều kiện kiểm chứng frontend của kế hoạch. Chưa phát hiện lỗi mới có bằng chứng trong phạm vi này. Không có hạng mục R1 còn thiếu được xác nhận qua lượt kiểm tra; không coi đây là chứng nhận mọi chức năng trên máy thật.

## Phạm vi và Open Code Review

Dùng [open-code-review-delegate](</Users/teakay/.codex/plugins/cache/open-code-review/open-code-review-codex/1.0.0/skills/open-code-review-delegate/SKILL.md>), CLI `open-code-review v1.14.10`, **delegation/workspace mode**. OCR chọn file và cung cấp rule; host thực hiện phân tích, không chạy pipeline LLM riêng của OCR.

Source được kiểm tra: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Đối chiếu manifest trước/sau triển khai để tách R1 khỏi các thay đổi cũ chưa commit. R1 chỉ đổi hai biểu thức trong `MarketplacePage.tsx:74,77` và bổ sung test trong file lifecycle đã có; 351 file khác giữ nguyên so với trước sửa R1.

| Độ phủ | Kết quả |
|---|---:|
| Tổng inventory workspace | 161 file |
| Reviewable được chọn cho R1 và caller | 5 |
| Đã đọc review / bỏ qua | 5 / 0 |
| Coverage trên các file được chọn | 100% |
| Excluded | 156: 141 user_exclude, 11 default_path, 3 unsupported_ext, 1 binary |

Năm file đã review toàn bộ workspace diff là `MarketplacePage.tsx`, `catalogService.ts`, `stateBridge.ts`, `tauriBackend.ts` và `AppContext.tsx`. Phần cumulative diff cũ được đọc làm ngữ cảnh; kết luận sửa mới căn cứ delta riêng R1, không gán các thay đổi tích lũy thành thay đổi vòng này.

`tests/github-marketplace-lifecycle.test.tsx` bị OCR loại theo `default_path`; mã test này được **thực thi**, không được tính là đã đọc review nguồn. Không vượt exclusion bằng cách đọc bản sao test. Reviewer tự viết 12 probe trong bản sao QA riêng. Vì vậy coverage 100% nói về 5 file được OCR chọn, không có nghĩa đã đọc 161/161 file hoặc 2/2 file delta R1.

Đã đọc đủ 997 dòng cumulative workspace diff qua bốn đoạn liên tiếp, áp dụng rule group 1 và xóa file diff tạm sau khi đọc. [Checklist](checklist.json), [preview](preview.json), [rules](rules.json), [phạm vi](scope.json), [delta R1](product-r1.diff).

## Phát hiện và ảnh hưởng hành vi

**Critical/High/Medium/Low: 0 phát hiện mới được xác nhận.** Danh sách comment chuẩn OCR nằm trong [findings.json](findings.json).

Thay đổi hành vi có chủ đích: trước sửa, một timer được tạo khi canonical auth chưa xác nhận bị bỏ qua nếu GitHub kịp phục hồi thành anonymous generation 0. Sau sửa, cùng timer vẫn chạy một lần đúng lịch qua scheduler hiện có. Capture và kiểm tra current cùng dùng `generation ?? 0`, khớp chữ ký `sourceSchedule` và `catalogService.workspace()`; phép so strict equality và các guard không bị bỏ.

Đây là thay đổi định danh timer/public catalog. Canonical auth vẫn chỉ được gán tại nhánh chấp nhận native status trong `AppContext.tsx:511–514`; không sửa coordinator/readError, không cấp credential hoặc thay quyền. `mpEnsureCatalog` tiếp tục qua `refreshMarketplaceCatalog`, giữ auto/manual, gate, throttle và single-flight. Root/workspace, active flag, cleanup và công thức deadline vẫn nguyên vẹn. Bằng chứng ở `MarketplacePage.tsx:55,69–80`, `catalogService.ts:10–35`, `AppContext.tsx:492–544,1421–1424`.

## Kiểm chứng mới của lượt review

Tất cả test/build dưới đây chạy lại trên bản sao khớp 353 hash source, không dùng log triển khai cũ thay cho kết quả review.

| Kiểm tra | Kết quả | Bằng chứng |
|---|---|---|
| Suite frontend hiện có | **203/203 đạt**, 16 file, exit 0 | [frontend.log](frontend.log) |
| TypeScript + production web build | **Đạt**, `tsc -b && vite build`, exit 0 | [build.log](build.log) |
| Probe độc lập trên bản sửa | **12/12 đạt** | [independent-current.log](independent-current.log) |
| Cùng probe trên product trước R1 | **5 thất bại đúng R1, 7 đạt** | [independent-baseline.log](independent-baseline.log) |
| 19 ca R1 có sẵn | Đều đạt trong suite chạy lại | [lifecycle-evidence.json](runtime/lifecycle-evidence.json) |
| Dữ liệu liên kết | **28 snapshot có dữ liệu, không đổi** | [linked-data-before-after.json](runtime/linked-data-before-after.json) |
| Nguồn trước/sau review | **353/353 hash giữ nguyên** | [source-integrity.json](source-integrity.json) |

Hai bản chạy probe độc lập chỉ khác `src/components/pages/MarketplacePage.tsx` trong 353 file gốc. File probe giống hệt, SHA-256 `4268798a34b471f77dfe5df8c099dd2aad872288bcea5556c3ee55f0a6d5907b`. Năm ca trước hạn, sau T, sát D, chạy muộn và minimum đều tái hiện N=0 trên product cũ, đạt N=1 trên bản sửa; các fence tiếp tục đạt ở cả hai phía. [Đối chiếu hash](differential-proof.json), [mã probe độc lập](review-r1-independent.test.txt).

Probe độc lập chạy effect/dependency/cleanup thật của MarketplacePage và catalogService; chỉ mock context/IPC và clock. Ca muộn giữ timer pending, đổi wall clock tới 10.300 ms rồi mới dispatch, xác nhận thời điểm callback thực chạy. Các ca generation và root/workspace còn gọi closure cũ trước khi effect cleanup, xác nhận guard kiểm tra current state. Cuối mỗi ca đều kiểm tra map timer, online listener và `vi.getTimerCount()` bằng 0.

## Đối chiếu kế hoạch đã duyệt

| Yêu cầu | Bằng chứng của lượt review | Đánh giá |
|---|---|---|
| Đồng nhất riêng timer identity tại capture/check | Delta chỉ hai biểu thức `?? 0`; không đổi dependency/công thức | Đạt |
| Unknown→0 không refresh ngay, giữ timer gốc | Hai probe Page/Provider và T1/T2/T3/T4/T6: recovery N=0, timer ID giữ nguyên | Đạt |
| T=10.000/D=10.050, phục hồi 5.000; 10.025; 10.049 | T1/T2/T3: trước callback 0, callback ΔN/S/R=1/0/1 | Đạt |
| Callback thực chạy muộn và minimum | T4 callback 10.200; probe độc lập callback 10.300. T6: T=100/D=250/recovery=150 | Đạt |
| D+1 sau job đã settle không tải bù | T5: N tổng 1, recovery thêm N=0 | Đạt |
| Unknown→1, 0→1, 1→2 không dùng timer cũ | Closure cũ N=0; owner mới N=1 khi đến hạn; probe độc lập kiểm trước cleanup | Đạt |
| Đổi root/workspace/unmount/remount | Timer/listener cũ không mở IPC; current owner vẫn cập nhật | Đạt |
| Disabled, chưa tới hạn, quota và throttle | Các gate R1: ΔN/S/R=0/0/0; throttle có attempt cùng owner, không rateExpired exception | Đạt |
| Một job khi timer/online/auto cùng owner | R1-single-flight: tổng N=1, trigger trùng thêm 0 | Đạt |
| Giữ F1/F2, manual/online/mount/config | Các ca auth-projection, independent-triggers, same-generation, read-error và shared-flight đạt | Đạt |
| Giữ dữ liệu liên kết | 28 snapshot; script review kiểm tra liên kết không rỗng và so trạng thái nghiệp vụ | Đạt trong fixture frontend |
| Giữ phạm vi, không thêm tính năng/dependency | Hai file delta đúng kế hoạch; package/native/coordinator không đổi trong vòng R1 | Đạt |

N=`marketplaceRefreshIndex`, S=`githubConnectionStatus`, R=`appReadState`; tách cửa sổ bootstrap/recovery khỏi callback. Log Provider xác nhận bootstrap IPC lỗi vẫn có public data, canonical giữ undefined đến acceptance thật. F2 vẫn giữ lỗi khi checking/lower/failure và chỉ xóa sau acceptance; native reason vẫn hiển thị, không có refresh do auth-only.

Script review kiểm tra từng snapshot có Skill, group, Agent, physical installation/consumer, UUID/revision/package hash, content/files và draft chưa lưu; owner Skill/Agent, stable ID map, group reference và draft/baseHash đều khớp. Toàn bộ business snapshot gồm Library root/workspace/sync settings bằng nhau. Không suy rộng fixture này thành đã kiểm tra filesystem/CAS hoặc iCloud thật.

## Giới hạn và trạng thái bàn giao

Đây là kiểm chứng frontend bằng SSR effect harness và native IPC giả lập, không phải browser DOM hoặc native UI. **0 smoke native**, không đăng nhập GitHub, không truy cập Keychain/Library/Agent/iCloud thật và không kiểm tra HTTP GitHub trực tiếp. Không có bằng chứng regression trong các luồng liên quan đã kiểm; chưa thể khẳng định mọi chức năng ngoài phạm vi hoặc mọi tình huống máy thật đều hết lỗi.

Review không sửa code/test trong worktree gốc, không commit/merge/push, build DMG hoặc deploy. Probe chỉ nằm ở `/private/tmp/skillhub-r1-timer-review/`. Tất cả 353 file nguồn gốc giữ nguyên sau review. Có thể tiếp tục quy trình phát hành sau khi người dùng yêu cầu riêng.
