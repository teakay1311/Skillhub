# Hoàn tất R1: timer Marketplace sau phục hồi GitHub anonymous/0

Đã triển khai đúng kế hoạch được duyệt tại https://chatgpt.com/space/page_a93969c4bd5c81918a2487cab1220659. Source thực tế: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Các thay đổi tích lũy chưa commit được giữ nguyên.

## Thay đổi

1. `src/components/pages/MarketplacePage.tsx:74,77`: đồng nhất riêng định danh generation của timer bằng `generation ?? 0` khi capture và khi kiểm tra current. Timer không còn bỏ mất lượt cập nhật khi canonical chuyển từ chưa xác nhận sang anonymous/0. Giữ strict equality, active flag, root/workspace, cleanup, dependency và công thức deadline hiện có.
2. `tests/github-marketplace-lifecycle.test.tsx`: mở rộng harness hiện có ở ranh giới clock/IPC, thêm 19 ca R1. Không thêm dependency hoặc framework.

Không sửa canonical auth/coordinator, F1/F2, catalogService, native/DTO, schema, Keychain hoặc Worker. Snapshot 353 file trước/sau cho thấy đúng hai file trên thay đổi, 351 file còn lại khớp byte. Xem [patch riêng R1](r1.patch) và [manifest](source-integrity.json).

## Kết quả kiểm chứng mới

| Kiểm tra | Kết quả | Bằng chứng |
|---|---|---|
| Hai probe Page/Provider trước sửa | 2 thất bại đúng R1: N=0 thay vì N=1 tại callback | [red-probes.log](red-probes.log) |
| Cùng test R1 cuối cùng trên product gốc | 8 thất bại, 11 đạt; 32 test cũ không chọn | [red-final-matrix.log](red-final-matrix.log), [hash đối chiếu](differential-setup.json) |
| Nhóm kiểm tra tập trung | 93/93 đạt, 4 file | [focused.log](focused.log) |
| Toàn bộ frontend trên source cuối | 203/203 đạt, 16 file; gồm 19 ca R1 và toàn bộ regression cũ | [frontend.log](frontend.log) |
| TypeScript và production web build | `tsc -b && vite build` đạt, exit 0 | [build.log](build.log) |
| Dữ liệu liên kết | 28 snapshot có dữ liệu, cùng một trạng thái nghiệp vụ; gồm 20 checkpoint R1 | [linked-data-before-after.json](linked-data-before-after.json) |
| Diff whitespace | `git --no-pager diff --check` đạt | [verification.json](verification.json) |

Hai probe đã được chuyển vào harness lifecycle, chạy component/provider/catalogService thật. Bản baseline cô lập dùng cùng file test cuối, SHA-256 `5795c3bed369a0544f4a5b954b0fadc4af5dfc8f31fc729678c92dcf840b90ef`, với product nguyên gốc từ archive trước sửa. Sau sửa, cả 19 ca R1 đều đạt trong full suite. Nhóm focused được chạy trước thay đổi tương thích ES2022/các trường log trong test; full suite và build đã chạy lại trên file cuối.

## Ma trận R1

N = `marketplaceRefreshIndex`, S = `githubConnectionStatus`, R = `appReadState`. Đếm bootstrap/recovery riêng với cửa sổ callback. T là hạn dữ liệu; D là lúc callback được hẹn, gồm offset 50 ms và minimum 250 ms có sẵn. Log từng ca và gate nằm trong [r1-cases.json](r1-cases.json).

| Ca | Accepted tại (ms) | Callback thực chạy (ms) | Kết quả |
|---|---:|---:|---|
| T1: trước T=10.000 | 5.000 | 10.050 | Trước callback N=0; callback ΔN/S/R=1/0/1 |
| T2: sau T, trước D | 10.025 | 10.050 | Giữ nguyên timer, không refresh ngay; Δ1/0/1 |
| T3: D−1 | 10.049 | 10.050 | Flush recovery không vượt D; trước callback N=0, sau Δ1/0/1 |
| T4: callback pending chạy muộn | 10.200 | 10.200 | Đổi wall clock mà chưa dispatch; sau acceptance mới consume timer đúng một lần; Δ1/0/1 |
| T5: phục hồi sau job đã settle | 10.051 | 10.050 | Job cũ N=1; recovery ΔN/S/R=0/1/1, không tải bù |
| T6: minimum, T=100/D=250 | 150 | 250 | N=0 đến 249; callback Δ1/0/1 |

Các ca T1/T2/T3/T4/T6 đều xác nhận cùng timer ID và không rearm vì unknown→0. Sau callback và advance thêm 500 ms, tổng N vẫn 1. T5 giữ lỗi IPC và canonical undefined đến acceptance thật, chứng minh timer identity không giả xác nhận auth hoặc xóa lỗi.

| Hàng rào/chức năng | Kết quả |
|---|---|
| Unknown→1, 0→1, 1→2 | Timer cũ bị cleanup; gọi lại closure cũ ΔN/S/R=0/0/0. Timer phiên mới Δ1/0/1 |
| Đổi root hoặc workspace; unmount/remount | Callback/listener owner cũ Δ0/0/0; timer owner mới Δ1/0/1 |
| Disabled/chưa tới hạn/quota chưa hết hạn/throttle | Callback đi qua cơ chế auto hiện có, Δ0/0/0; throttle có seed attempt cùng owner trong 5 phút, không có rateExpired exception |
| Timer/online/auto khi job pending | Tổng native job 1; trigger trùng Δ0/0/0; completion thêm đúng một readback |
| Manual/online/mount/config và F1/F2 | Regression cũ đều đạt: mode manual/auto, single-flight, không refresh do auth-only, readError/native reason được giữ đúng |
| Cleanup cuối các ca R1 | Timer còn hoạt động=0, online listener=0 |

Fixture liên kết có Skill active, UUID/revision/package hash, package content/files, custom group, Agent, physical installation/consumer và draft chưa lưu. So sánh tại unknown, accepted/0, callback và cleanup giữ nguyên stable ID, group/package references, liên kết Skill/Agent, draft/base hash, Library root/workspace và sync settings; không dùng mảng rỗng để kết luận. Đây là fixture frontend, không kiểm tra package trên đĩa/CAS thật.

## Phạm vi bằng chứng và hoàn tác

Kiểm chứng dùng effect/dependency/cleanup thật qua SSR harness với IPC mock và clock điều khiển. Không chạy smoke native (0 lần), không đăng nhập GitHub thật, không dùng dữ liệu Library/Agent/iCloud/Keychain thật. Không suy rộng kết quả thành đã kiểm chứng mọi tính năng trên máy thật hay độ ổn định HTTP GitHub.

Không còn điểm chốt sản phẩm trong phạm vi R1. Chưa commit, merge, push, build DMG hoặc deploy. Source đã sửa nằm ở worktree nêu trên; checkout chính chỉ nhận hồ sơ bằng chứng. Hoàn tác chỉ hai file của `r1.patch`, không reset worktree hoặc xóa cache/credential. Archive nguồn trước sửa và baseline đối chiếu được giữ tại `/private/tmp/skillhub-r1-timer-implementation/`.

Lệnh tái kiểm trên worktree đã sửa: `npm test` và `npm run build`. Lọc riêng R1: `npx vitest run tests/github-marketplace-lifecycle.test.tsx -t R1`.
