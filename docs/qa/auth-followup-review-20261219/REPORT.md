# Kiểm tra độc lập bản sửa GitHub Connection — 19/12/2026

**Chưa hoàn tất toàn bộ: xác nhận 2 lỗi mức trung bình phát sinh trong bản sửa mới.** Cả hai probe đều đạt trên snapshot trước sửa và thất bại trên bản hiện tại. Chưa phát hiện lỗi Critical/High trong phạm vi đã đọc và kiểm thử.

## 1. Hai lỗi cần sửa

### R1 — Hủy ngay sau khi bắt đầu đăng nhập có thể bị mất tín hiệu

- **Mức độ:** Medium. Vị trí chính: `src-tauri/src/services/github_auth.rs:504–510`; liên quan `cancel():227–240`, `connect_inner():530–552`, `src/state/AppContext.tsx:480–523`, `GitHubConnectionSettings.tsx:12,31–32`.
- **Tái hiện:** bắt đầu `connect()`, cho entry point chạy một lần rồi gọi Hủy trước khi owned task được chạy. Đây là khoảng UI đã hiển thị Hủy theo ý định đăng nhập, nhưng native chưa gắn cancel handle.
- **Nguyên nhân:** `connect()` giữ EXCLUSIVE rồi nhường quyền ở `tokio::spawn`; `s.cancel` chỉ được gắn sau khi task con bắt đầu và bind listener. Quy tắc cancel rỗng mới trả thành công mà không đổi generation, nên task con không biết lượt này đã bị hủy.
- **Kết quả thực đo:** `handle_before_cancel=false`, generation `0→0`, `browser_opened_after_cancel=true`. Probe gọi Hủy lần hai để dọn invocation, kết thúc bằng CANCELLED. Không mở trình duyệt thật: callback chỉ ghi một cờ.
- **Ảnh hưởng:** luồng đăng nhập vẫn có thể mở sau Hủy; UI chờ invocation cũ và vô hiệu nút Hủy. Nếu không có callback tiếp theo, code cho phép chờ tối đa 600 giây. Không chờ hết 600 giây trong QA.
- **Hướng sửa trong phạm vi:** đăng ký operation đang khởi tạo là có thể hủy trước lần nhường quyền đầu tiên; giữ quy tắc cancel thật sự idle là no-op và giữ lifetime/serializer tới khi persistence, cleanup hoàn tất.
- **Bằng chứng:** [bản mới thất bại](early-cancel-probe.log), [bản trước đạt](baseline-early-cancel-probe.log), [probe Rust](probes/early-cancel.rs).

### R2 — Marketplace đọc được phiên mới nhưng AppContext ghi đè bằng phiên cũ

- **Mức độ:** Medium. Vị trí chính: `src/state/AppContext.tsx:402–404`; liên quan `src/services/tauri/catalogService.ts` nhánh CANCELLED/readback và bridge tính trạng thái Marketplace theo auth generation.
- **Tái hiện:** coordinator đã xác nhận `connected/generation=1`. Native chuyển sang `reconnect/generation=2`; catalog request mất lease và trả CANCELLED trước khi event trạng thái đến. Cho catalogService thực hiện readback hiện có bằng AppProvider thật, chỉ mock biên IPC.
- **Nguyên nhân:** native readback trả auth mới, nhưng `refreshFromBackendInternal` luôn ghi đè `dto.github_connection` bằng `githubRef.confirmed`, không đưa quan sát mới thành hint để coordinator đọc lại status.
- **Kết quả thực đo:** native là `reconnect/2`, UI vẫn `connected/1`; có một library readback, không có status read bổ sung. Cùng probe trên bản trước cập nhật đúng `reconnect/2`.
- **Ảnh hưởng:** khi event đến chậm hoặc bị bỏ lỡ, UI giữ phiên cũ; nếu event không đến, phải có hint khác hoặc mở Cài đặt mới hòa giải. Invalidation discovery/networkError theo generation cũng bị trì hoãn. Native vẫn có lease fence; probe không cho thấy gửi token sau logout hay mất dữ liệu.
- **Hướng sửa trong phạm vi:** dùng auth từ readback như hint cho coordinator/status IPC hiện có, trước khi bridge tính dữ liệu phụ thuộc; giữ single owner, chống response cũ và status-only không reset discovery.
- **Bằng chứng:** [bản mới thất bại](readback-probe.log), [bản trước đạt](baseline-readback-probe.log), [probe AppProvider + catalogService](probes/readback.test.tsx).

Hai probe nằm trong bản sao QA, không được thêm vào source ứng dụng. [baseline-proof.json](baseline-proof.json) xác nhận hai phía dùng cùng probe và source review khớp manifest sau triển khai.

## 2. Đối chiếu kế hoạch đã duyệt

| Hạng mục | Đánh giá | Căn cứ |
|---|---|---|
| NEW-01: giữ Hủy qua việc rời/mở lại Settings, canonical owner, chống kết quả cũ | Luồng chính đã sửa; chưa hoàn tất các luồng liên quan | 16 test follow-up đạt trong frontend; R1 và R2 tái hiện độc lập |
| NOTE-01: cancel idle không đổi status/generation/Marketplace lease | Trường hợp idle đạt; cần phân biệt operation đang khởi tạo | Native regression đạt; R1 là khoảng chưa có handle nhưng không thực sự idle |
| NOTE-02: policy nền không tương tác, persistence trên blocking worker, giữ serializer và generation fence | Đạt phương án tối thiểu đã duyệt trong tầng kiểm chứng | Native lifecycle, blocking-save, waiter-drop, logout và rotated-token regressions đạt |
| NOTE-03: giữ regression và test adapters chỉ trong cfg(test) | Đã thực hiện | Đọc toàn bộ hai module probe và guards ở auth/runtime/credentials; Rust all-targets check đạt |
| TEST-01: QA parent dưới Home, không phụ thuộc worktree /tmp | Đạt | `ic4_tilde_and_inverse_overlap_are_rejected` đạt từ worktree /private/tmp với QA parent được cấp rõ |

**Giới hạn Keychain đã chấp thuận không phải lỗi mới:** SESSION vẫn khóa qua OS persistence; status/cancel/disconnect có thể phải chờ Keychain chậm. Background save dùng policy không tương tác; công việc lưu chạy trên blocking worker. Kết quả này không chứng minh toàn bộ ứng dụng hết lag hay Keychain thật luôn phản hồi ngay.

Đã thử đọc lại [Page kế hoạch](https://chatgpt.com/space/page_f03924d66f348191a9ee821f5865e1d5), kết nối trả `page_read_forbidden`, xem [page-access.json](page-access.json). File `approved-plan.md` của lượt triển khai chỉ chứa ghi chú, **không có toàn văn như REPORT cũ mô tả**. Đối chiếu dựa phạm vi/phê duyệt trong hội thoại, acceptance matrix và snapshot; không xác minh được sửa đổi Page sau phê duyệt. Đây là giới hạn hồ sơ, tách khỏi hai lỗi ứng dụng.

## 3. Kiểm chứng đã chạy ở lượt review này

| Kiểm tra | Kết quả | Bằng chứng |
|---|---|---|
| Frontend, gồm auth, editor/discard, bridge, Marketplace/detail race/cache, parity | **137/137**, 14 file | [frontend.log](frontend.log) |
| Backend đầy đủ, gồm fixture dưới Home, 100 MiB roundtrip, scanner, installer, sync, transfer và auth | **288 đạt, 0 lỗi, 4 ignored, 0 filtered** | [backend.log](backend.log) |
| Maintenance apply/rollback | **8/8 ở lượt native permissions** | [maintenance-native-permissions.log](maintenance-native-permissions.log) |
| OAuth Worker unit tests | **5/5** | [worker.log](worker.log) |
| TypeScript + Vite build; Rust all-targets check | Đạt | [frontend-build.log](frontend-build.log), [cargo-check.log](cargo-check.log) |
| Auth lifecycle xuất bằng chứng dữ liệu | **1/1**, không cộng lặp vào số backend | [auth-data.log](auth-data.log), [data-before-after.json](data-before-after.json) |
| Hai probe phát hiện lỗi | **Bản trước 2 đạt; bản mới 2 thất bại** | Các log/probe tại mục 1 |

Lượt maintenance đầu trong sandbox đạt 7/8, một test báo `Library busy; close Skill Hub first`. Giữ [log lỗi ban đầu](maintenance.log); cùng bộ 8 test chạy lại với quyền filesystem native đạt. Chưa quy nguyên nhân chính xác của lần lỗi đầu và không coi đó là lỗi mới đã xác nhận do delta này. Lệnh bảo trì được tài liệu triển khai khuyến nghị chạy tuần tự (`--test-threads=1`).

Bốn ignored đã có sẵn: bench_m1, hai reader benchmark và live anonymous GitHub catalog contract. Không chạy benchmark/live contract ngoài phạm vi. Bộ backend lượt này thực tế bao gồm case 100 MiB; tham số skip đã truyền không khớp tên test, nên filtered=0. Lệnh thực thi được giữ nguyên trong [commands.json](commands.json).

**Dữ liệu liên kết:** fixture có một Skill active revision 4 và CAS package thật trong thư mục tạm. Snapshot các bảng skills/packages/groups/agents/physical_installations/agent_consumers/sync_stores/skills_fts, cùng UUID/revision/group/state và bytes SKILL.md giữ nguyên qua rotate/restore/failure/logout/cancel; `integrity_check=ok`, `foreign_key_errors=0`. Không có bản cài Agent thật trong fixture.

Đây là kiểm tra source, test tự động và probe cô lập, không phải chứng nhận mọi tính năng trên dữ liệu thật. Không đăng nhập GitHub, không dùng Keychain thật, không thao tác Library/Agent/iCloud thật; smoke UI native **0 lượt**. Không build DMG, commit, merge, push hay deploy ở lượt review.

## 4. Phạm vi open-code-review và tính toàn vẹn

- Chế độ **delegation**, OCR CLI v1.14.10; OCR chọn file/resolve rules, host đọc và phân tích. Không dùng pipeline LLM riêng hoặc native analysis.
- Source: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Delta mới nhất là 11 file so với snapshot trước triển khai, không phải toàn bộ dirty worktree tích lũy.
- Preview rộng phát hiện 140 mục. Sau giới hạn delta mới nhất và 5 file luồng liên quan: **total_files=13, reviewed_files=13, skipped_files=0, coverage_rate=100% số được chọn**; **127 mục bị loại**. Không diễn giải 100% này thành kiểm tra toàn ứng dụng.
- 127 exclusions gồm 114 user_exclude (tài liệu QA và 32 file delta cũ không đổi ở lượt này), 9 default_path, 3 unsupported_ext, 1 binary. Ba TS test thay đổi ở lượt này thuộc default_path: đã thực thi nhưng không tính là source đã review. Danh sách đầy đủ: [preview.json](preview.json), [scope.json](scope.json); trạng thái từng `(path,status)`: [checklist.json](checklist.json).
- Đã đọc hết diff của 8 file tracked được chọn và toàn văn 5 file added/untracked, áp dụng rules Rust/TypeScript. Diff tạm đã xóa sau khi đọc đủ; giữ hash trong [review-integrity.json](review-integrity.json).
- Hash **351/351 file source giữ nguyên** sau review. Chỉ tạo probe trong bản sao QA và tài liệu/bằng chứng review. Hai bản sao và snapshot nguồn lớn giữ tại `/private/tmp/skillhub-auth-followup-review-20261219`; hồ sơ gọn được sao vào thư mục QA của dự án, có SHA256SUMS.

**Bước tiếp theo trong phạm vi:** lập bản sửa tập trung cho R1 và R2; chưa nên kết luận kế hoạch đã nghiệm thu toàn bộ chỉ dựa các bộ test hiện có đều xanh.
