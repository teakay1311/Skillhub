# Review bản sửa GitHub R1/R2 — 2026-12-19

**Kết luận: chưa đủ điều kiện xác nhận hoàn tất toàn bộ kế hoạch.** Hai đường lỗi gốc đã qua kiểm chứng, nhưng phát hiện thêm **F1 Medium** và **F2 Low** có tái hiện đối chiếu trước/sau. Không phát hiện Critical/High trong phạm vi đã kiểm tra.

Review bằng **Open Code Review 1.14.10, delegation mode**: OCR chọn file và cung cấp rules; host thực hiện phân tích và kiểm chứng. Không sử dụng native LLM pipeline của OCR.

## F1 — Medium: hòa giải auth vẫn mở thêm lệnh cập nhật Marketplace

- Vị trí mới dẫn tới hành vi: `src/state/AppContext.tsx:395` (readback gọi coordinator); chuỗi liên quan `AppContext.tsx:481–491`, `catalogService.ts:81–84`, `MarketplacePage.tsx:53–60`.
- Điều kiện: Marketplace đang hiển thị; nguồn enabled còn đến hạn hoặc needsLiveIndex; đã cập nhật thử trong vòng 5 phút; readback mang generation mới hơn, không có event/click/mount/online độc lập.
- Tái hiện: dùng AppProvider và catalogService thật; gửi cập nhật ban đầu rồi gọi lại để xác nhận throttle; chuyển native/hint từ connected/1 sang reconnect/2; chờ refreshFromBackend; render Marketplace và chạy callback effect thật nếu dependency đổi.
- Đo được: **1 lệnh ban đầu → 1 sau readback → 2 sau effect trang**. Cùng probe trên snapshot trước sửa: **1 → 1 → 1**.
- Nguyên nhân: coordinator xác nhận generation mới và gọi detachCatalogRefresh; helper xóa cả attempts. Generation đổi cũng đổi sourceSchedule, nên effect gọi mpEnsureCatalog và mở thêm native refresh.
- Tác động: không đáp ứng mục budget của kế hoạch: “không phát sinh marketplaceRefreshIndex mới do hòa giải auth”. Bộ kiểm chứng chỉ dùng owner/readback chưa bao phủ effect của trang.
- Hướng xử lý cần xem xét: giữ fence/invalidation của tác vụ thuộc phiên cũ, nhưng không để riêng hòa giải readback tự mở lại lịch cập nhật; kiểm lại manual/online/due refresh để không chặn các trigger hợp lệ.
- Giới hạn bằng chứng: **đếm lệnh IPC marketplaceRefreshIndex**, không khẳng định GitHub đã nhận hai HTTP request. Native cooldown có thể chặn HTTP; không có bằng chứng vòng lặp vô hạn.

## F2 — Low: báo lỗi đọc auth giả và che lý do native

- Vị trí: `src/state/AppContext.tsx:397–399`; nơi hiển thị: `GitHubConnectionSettings.tsx:28`.
- Điều kiện: snapshot chậm còn connecting/2, nhưng native và canonical đã là reconnect/2, có thông báo từ chối; status IPC tiếp theo đọc thành công reconnect/2.
- Kết quả mong đợi: giữ canonical mới và hiện lý do native. Kết quả thực tế: canonical vẫn đúng, nhưng helper tự ghi “Chưa xác nhận được trạng thái GitHub mới…”. Settings ưu tiên thông báo này nên che lý do thật.
- Đối chiếu: cùng probe, bản trước `activityMessage=''`, `showsNativeReason=true`; bản mới có cảnh báo giả, `showsNativeReason=false`.
- Nguyên nhân: dùng cùng predicate state/subject khác nhau để phát hiện hint cần kiểm tra và để kết luận sau kiểm tra; hint cùng generation cũ vẫn bị coi là chưa hòa giải dù status hiện tại đã xác nhận thành công.
- Hướng xử lý cần xem xét: sau status read có hiệu lực, phân biệt snapshot cùng generation đã cũ với quan sát thực sự mới hơn chưa được xác nhận; giữ nguyên thông báo native và fallback khi IPC thực sự lỗi.
- Mức độ Low: bằng chứng chứng minh thông báo sai; không chứng minh token sai, đăng nhập bị chặn hoặc dữ liệu mất.

## Đối chiếu kế hoạch

| Hạng mục | Kết quả review hiện tại |
|---|---|
| R1 gốc: Cancel sau registration, trước owned task | Đạt; handle tồn tại, browser không mở, trả CANCELLED |
| R1: Cancel trước first poll, sai ID/stale/duplicate/cap16, cleanup/waiter drop | Các regression native tập trung đạt; không HTTP/browser/save khi hủy trước first poll |
| R2 gốc: CANCELLED/readback có auth mới nhưng UI giữ phiên cũ | Regression provider/catalogService đạt; canonical cập nhật đúng |
| R2 fallback/burst/ownership | Suite hiện có đạt; không đủ kết luận toàn bộ vì F1/F2 bổ sung |
| Budget không tự gọi marketplaceRefreshIndex | **Chưa đạt — F1** |
| Same-generation state ordering và thông báo | **Chưa đạt — F2** |
| Dữ liệu liên kết | Fixture có dữ liệu giữ nguyên qua 8 checkpoint auth, JOIN hợp lệ, integrity ok, FK=0 |
| Không mở rộng phạm vi | Delta triển khai 6 file; không thêm dependency/schema/Worker change trong delta mới; review không sửa product source |

## Kiểm chứng đã chạy lại

| Check | Kết quả / bằng chứng |
|---|---|
| npm test | **150/150**, 14 file — frontend.log |
| Native github_auth | **14/14** — auth.log |
| Native github_runtime | **8/8** — runtime.log |
| Frontend build | Đạt — build.log |
| cargo check --locked --all-targets | Đạt — cargo-check.log |
| git diff --check | Đạt — diff-check.log |
| Hai probe độc lập trên bản trước | **2/2 đạt** — baseline-ordering-probes.log |
| Hai probe độc lập trên bản mới | **2/2 tái hiện lỗi** — ordering-probes.log |

Hai failure bổ sung là kết quả review được chủ động lưu lại, không được tính là test đã đạt. Probe source giống hệt giữa hai bản, SHA256 ở differential-proof.json.

Harness bổ sung dùng SSR, refs được giữ qua rerender, ghi nhận useEffect và gọi callback Marketplace thật khi dependency đổi. Logic AppProvider, bridge, catalogService, Settings và Marketplace là code thật; IPC native được mock. Đây **không phải browser DOM/native UI smoke**. Lỗi được kiểm chứng ở tầng orchestration và UI render, không phải đo live GitHub.

Fixture native có 1 Skill, 1 package, 1 group tùy chỉnh, 6 hàng Agent (registry mặc định và QA), 1 physical installation, 1 consumer, 1 editor draft; JOIN liên kết trả 1. Tám checkpoint: login, rotation, restore, save failure, commit join failure, delete failure, logout, cancel. Dữ liệu nghiệp vụ và bytes CAS/bản cài giả giữ nguyên; integrity_check=ok, foreign_key_check=0. Chi tiết data-before-after.json.

Các test frontend chạy lại bao gồm Marketplace cache/detail race, bridge, editor/discard và parity. Điều này cung cấp bằng chứng hồi quy trong môi trường test; không bảo đảm mọi chức năng của toàn ứng dụng trên máy thật đều không lỗi.

## Phạm vi và độ phủ

- Source thực tế: `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`, HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`.
- Dùng source-before/source-after của lượt triển khai để tách **6 file delta mới** khỏi thay đổi cũ tích lũy. Đối chiếu kế hoạch đã duyệt trong approved-plan.md của hồ sơ implementation.
- OCR phát hiện 140 entry: **14 file được chọn, 14 reviewed, 0 skipped, coverage 100% của tập được chọn**. Không phải 100% toàn repository.
- 126 entry bị loại: user_exclude 113 (gồm tài liệu QA và 31 file thay đổi cũ ngoài delta), default_path 9, unsupported_ext 3, binary 1. Xem preview.json và scope.json.
- File test TS mới nhất bị OCR loại theo mặc định: đã chạy suite, **không review source của file bị loại**. File Rust probe được OCR chọn là file added nên đã đọc toàn bộ.
- Đã đọc toàn bộ diff tracked HEAD được chọn và toàn bộ file added; checklist.json ghi từng path/status. Preview sau review khớp; temporary workspace.diff đã xóa.
- **351/351 source hash giữ nguyên**, khớp source-after của triển khai. Review chỉ tạo hồ sơ và probe trong thư mục QA/copy cô lập.

## Giới hạn và tác động hành vi

Hủy nay nhắm đúng identity/generation, kể cả Cancel đến trước Connect; raw auth trong readback nay đi qua canonical coordinator. Đây là hai thay đổi hành vi đúng kế hoạch. F1 là tác động phụ qua scheduler hiện có khi generation được cập nhật đúng; F2 là tác động phụ của kiểm tra snapshot cùng generation.

0 native UI smoke. Không đăng nhập GitHub thật, không đụng Keychain/Agent/Library/iCloud thật; không lặp maintenance/100MiB/Worker/full-backend ngoài phạm vi. Giới hạn SESSION có thể chờ OS Keychain chậm đã được duyệt và vẫn được giữ; không gắn lại giới hạn này thành lỗi mới.

Chưa sửa F1/F2, chưa commit/merge/push/build DMG/deploy. Bước phù hợp tiếp theo là lập kế hoạch sửa đúng hai phát hiện, kèm hai probe này làm điều kiện nghiệm thu.
