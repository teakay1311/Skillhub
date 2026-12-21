# Open Code Review — review bản sửa F1/F2

**Kết luận: chưa đủ điều kiện xác nhận hoàn tất toàn bộ kế hoạch.** Hai tình huống F1/F2 gốc đã qua các regression hiện có, nhưng phát hiện **1 hồi quy mới mức Medium** ở timer Marketplace. Không phát hiện Critical/High trong phạm vi đã kiểm tra.

Công cụ: Open Code Review 1.14.10, **delegation mode**. OCR chọn file/cung cấp rules; host phân tích source và thực hiện kiểm chứng. Không chạy native LLM pipeline hoặc provider setup.

## R1 — Medium: timer bỏ qua cập nhật sau khi auth unknown phục hồi thành anonymous/0

**Vị trí:** `src/components/pages/MarketplacePage.tsx:74–77`; dependency liên quan tại dòng 55 và 80.

Điều kiện tái hiện:

1. Bootstrap đọc được dữ liệu public và một repo có deadline tương lai; IPC đọc status GitHub lỗi tạm thời. Canonical auth vẫn undefined theo fallback đã thiết kế.
2. Marketplace đang mở và đã arm timer. Chưa tới hạn nên không có refresh IPC.
3. Một background status hint đi qua onGitHubChanged; coordinator đọc thành công anonymous generation 0. Repo/deadline/workspace/root/refreshing không đổi.
4. Đợi qua deadline. Mong đợi một auto refresh hợp lệ; bản hiện tại không gọi refresh.

**Nguyên nhân:** sourceSchedule dùng `generation ?? 0`, nên undefined và 0 tạo cùng dependency. Timer effect không chạy lại, vẫn giữ generation=undefined từ lúc arm. Callback mới lại so raw `current.githubConnection?.generation === generation`; khi canonical đã là 0, phép so trả false và callback bỏ qua cập nhật. Sau khi callback kết thúc, không có timer thay thế cho deadline đã qua.

**Tác động:** mất lượt tự cập nhật đúng hạn trong trường hợp phục hồi này; cần một trigger độc lập khác như online, mở lại Marketplace hoặc làm mới để cập nhật. Không có bằng chứng mất dữ liệu, không phải mọi timer đều hỏng.

**Kiểm chứng đối chiếu:** hai probe mới được viết riêng cho review, không đọc/copy source hai file test mới bị OCR loại. Probe thứ nhất chạy Marketplace effect và catalogService thật. Probe thứ hai chạy thêm AppProvider/bootstrap/event thật để chứng minh trạng thái unknown → anonymous/0 có thể đi qua chính luồng hiện có.

| Cùng probe | Snapshot trước triển khai F1/F2 | Source hiện tại |
|---|---|---|
| Marketplace timer | 1 refresh tại deadline, pass | 0 refresh, fail |
| Provider + bootstrap lỗi status + background hint + Marketplace | Status đọc 2 lần, canonical anonymous/0, 1 refresh, pass | Status đọc 2 lần, canonical anonymous/0, public repo còn 1, 0 refresh, fail |
| Tổng | **2/2 pass**, exit 0 | **2/2 tái hiện lỗi**, exit 1 |

Log: `generation-zero-baseline.log` và `generation-zero-integrated.log`; source probe: `review-generation-zero.test.tsx`. SHA256 giống nhau giữa hai lần chạy nằm trong `differential-proof.json`.

Hướng xử lý: đồng bộ cách biểu diễn/nhận diện generation giữa dependencies và ownership callback, bảo đảm chuyển tiếp unknown → 0 không làm mất timer; giữ hàng rào chống callback owner cũ. Bổ sung regression phục hồi anonymous/0. **Review này chưa sửa code.**

## Đối chiếu kế hoạch đã duyệt

Đối chiếu bản Page sequence 3 đã duyệt và source manifest của implementation. Page hiện có thêm mục bàn giao sequence 4; không dùng lời bàn giao thay cho test chạy mới.

| Yêu cầu | Kết quả review |
|---|---|
| F1 gốc: auth readback không tạo thêm refresh do effect | Regression hiện có pass trong lần chạy lại |
| F1: giữ input độc lập/mixed/deferred và callback owner cũ | Các regression hiện có pass; source phù hợp mô hình cause/observed key/eligible revision |
| Giữ timer và cập nhật đến hạn sau các chuyển tiếp auth | **Chưa đạt đầy đủ — R1** |
| F2 gốc: hint cùng generation cũ không che lý do native | Regression hiện có pass; acceptedReadId và clear lỗi tại acceptance đã có |
| F2: lỗi cũ trong lúc checking/lower-generation/shared flight | Các regression hiện có pass trong lần chạy lại |
| Bảo toàn dữ liệu liên kết | 8 snapshot fixture chạy lại giữ nguyên đúng các trường nghiệp vụ |
| Giữ phạm vi | Product source chỉ 3 file TS của implementation; review không sửa product source |

Không thể kết luận “đã sửa đầy đủ và không ảnh hưởng tính năng liên quan” khi timer còn hồi quy. F1/F2 gốc qua test không đồng nghĩa toàn bộ ma trận bảo toàn đã đạt.

## Kiểm chứng chạy mới trong review

Tất cả test/build chạy trong `/private/tmp/skillhub-f1-f2-review/probe-source`, được copy và kiểm hash từ đúng 353 source file vừa triển khai. Native IPC được mock; không mở ứng dụng với dữ liệu thật.

| Check | Kết quả | Log |
|---|---|---|
| npm test trước khi thêm probe review | **184/184 pass**, 16 file, exit 0 | frontend.log |
| npm run build, gồm tsc -b | Pass, exit 0 | build.log |
| Hai probe độc lập trên bản hiện tại | **2 fail cùng R1**, exit 1 | generation-zero-integrated.log |
| Cùng hai probe trên source-before.tar.gz của implementation | **2 pass**, exit 0 | generation-zero-baseline.log |
| git --no-pager diff --check trên worktree gốc | Pass, exit 0 | diff-check.log |

Failure của hai probe review được giữ nguyên làm chứng cứ, không tính thành test đã đạt. Đây là một lỗi với hai cách kiểm chứng, không phải hai lỗi riêng.

Snapshot `linked-data-before-after.json` được tạo lại bởi suite trong review: before, auth-only, independent, ipc-failure, lower-generation, independent-event, mixed-queue, unmount. Cả 8 snapshot có cùng items/group/package references, Agent config, installation/consumer identifiers, editor draft, stable ID mapping và workspace/sync state. Đây là fixture frontend có dữ liệu, không phải kiểm tra lại SQLite/CAS/Agent thật.

Các suite Marketplace cache/detail race/discovery, bridge, editor/discard và parity nằm trong 184 test đã chạy lại. Không phát hiện failure trong các suite đó, nhưng chúng chưa bao phủ chuyển tiếp generation undefined → 0 của timer; probe độc lập mới đã bổ sung trường hợp này cho review.

## Phạm vi OCR và exclusions

- Review mode workspace trên `/private/tmp/skillhub-github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`.
- Delta mới: 3 file chức năng TS và 2 regression test. Dùng manifest triển khai để tách khỏi công việc cũ tích lũy.
- OCR broad preview có 142 entry. Tập chọn gồm **6 source file**: AppContext, MarketplacePage, catalogService và ba caller Settings/stateBridge/tauriBackend.
- **total_files=6, reviewed_files=6, skipped_files=0, coverage_rate=100% của tập được chọn.** Đã đọc toàn bộ HEAD diff các file tracked và toàn bộ Settings added, áp dụng rule group TypeScript/React. Không phải review 100% toàn repository.
- **136 entry bị loại:** user_exclude 121 (nguồn thay đổi cũ/tài liệu QA), default_path 11, unsupported_ext 3, binary 1. Chi tiết preview.json/scope.json.
- Hai file regression TS mới bị OCR loại theo default_path: đã chạy suite, không review source của chúng trong lượt này. Hai probe review là source mới viết riêng trong bản copy cô lập.
- Preview cuối khớp đầu; checklist đầy đủ; workspace.diff tạm đã xóa sau khi đọc hết.

## Tác động hành vi và giới hạn

Thay đổi đúng dự kiến: auth-only không còn được coi là trigger lịch mới; input độc lập vẫn được phục vụ qua revision lịch hợp lệ. Settings giữ lỗi đọc trong lúc checking và chỉ giải quyết khi có acceptance hợp lệ. Hồi quy timer R1 là tác động ngoài mong muốn đã nêu riêng ở trên.

**0 native UI smoke.** Probe dùng SSR, effect callbacks thực với so dependency/cleanup, fake clock; probe tích hợp dùng AppProvider/bootstrap/event/catalogService thực và mock IPC. Không gọi đây là browser DOM/native UI hoặc live GitHub. Chưa chạy auth thật, Keychain, Agent, iCloud hoặc kiểm thử đồng bộ nhiều máy; không lặp native/backend/Worker/maintenance vì không đổi.

**353/353 product source hash giữ nguyên** trong lượt review, khớp manifest implementation. Chỉ tạo hồ sơ và probe trong QA/copy cô lập. Chưa sửa R1, commit, merge hoặc phát hành. Nên xử lý R1 và chạy lại đúng probe trước khi nghiệm thu/phát hành.
