# Kết nối GitHub và ổn định Marketplace — kết quả cuối

**Trạng thái: đã triển khai code, cấu hình dịch vụ thật và kiểm chứng lưu/khôi phục/xóa phiên Keychain trên bản QA macOS arm64.**

Baseline `18e2f1e69872782c64e7d5273247141184971b03` (v0.1.6). Nhánh `codex/github-connection-refresh`, worktree `/private/tmp/skillhub-github-connection-refresh`. Chưa commit, merge, push hoặc phát hành DMG mới. App cài đặt hiện tại không bị thay thế.

## Phạm vi triển khai

| Yêu cầu | Điều chỉnh | Bằng chứng |
|---|---|---|
| GH-01: tự động gọi lại cả nguồn còn mới | Backend phân biệt auto/manual; auto bỏ qua nguồn đầy đủ còn trong hạn với 0 HTTP; caller cũ mặc định manual; manual vẫn tuân thủ cooldown | `automatic_refresh_skips_fresh_sources_but_manual_still_checks_etag`, log backend cuối |
| GH-02: cảnh báo quota cũ và thiếu thời điểm thử lại | Trạng thái theo nguồn và deadline; hiển thị thời điểm thử lại; giữ lỗi tạm khi readback lỗi, xóa lỗi tạm khi đổi workspace/phiên | `marketplace-connection.test.ts`, `catalog-refresh.test.tsx`, state bridge và detail-race tests |
| Kết nối GitHub tùy chọn | Trình duyệt + PKCE/state, callback loopback chính xác, HTTPS exchange dùng một lần, xác minh numeric user ID, bộ token trong Keychain riêng không đồng bộ | Auth Rust tests, Worker tests và ba JSON Keychain native dưới đây |
| Vòng đời và dữ liệu | Auth generation riêng, chặn kết quả cũ trước công bố, làm mới token single-flight, lưu bundle nguyên khối, tắt auto-restore trước rotation/logout | Auth lifecycle isolated-process test; kiểm tra native mở lại app/ngắt cục bộ |
| Chỉ dữ liệu công khai | Token chỉ đến host/path API GitHub cho phép; không gửi tới raw/CDN/custom host; metadata repository phải xác nhận công khai | Runtime allowlist/private repository tests; xác minh OAuth thực trước khi lưu phiên |
| Cập nhật và quota | Theo numeric user/resource, giữ quota anonymous và secondary theo origin; lấy quota thực từ header, không polling `/rate_limit` mỗi lần render | Permission/secondary/cooldown tests; lỗi nguồn không xóa cache nguồn khác |
| Liên kết dữ liệu hiện có | Không đổi schema lõi, Skill UUID/hash/nhóm/owner/consumers/backup/iCloud; auth không vào SQLite Library/backup/sync | Auth backup/DTO tests và `native-auth-domain-integrity.json` |

Bốn nguồn GitHub mặc định được giữ nguyên. Không thêm Device Flow, PAT, quyền repository riêng tư, tính năng ngoài phạm vi hoặc cơ chế thu hồi grant trên mọi máy.

## Cấu hình dịch vụ thật

- OAuth App `Skillhub Marketplace`, Client ID công khai `Ov23lizHjT7wjeMVIozH`, khớp desktop và Worker.
- Callback đăng ký `http://127.0.0.1/github/callback`; wildcard và Device Flow tắt. Desktop dùng cổng loopback tạm, chỉ yêu cầu `offline_access`.
- Worker `https://skillhub-github-oauth.teakay1311.workers.dev`, phiên bản cuối `57927a06-e322-421b-ac6a-e0bfc6bcc7f8`; health `configured:true`.
- Chủ tài khoản tự nhập `GITHUB_CLIENT_SECRET` dưới loại Secret trên Cloudflare. Các lần deploy dùng `--keep-vars`. Công cụ không đọc lại giá trị secret.
- Lỗi runtime đã tái hiện bằng mã QA giả: `provider_unavailable / redirect_mode`. Với compatibility date 18/12, cần cờ `fetch_redirect_error` để dùng `redirect:"error"`; sau khi bật cờ, cùng probe nhận `bad_verification_code` từ GitHub đúng như dự kiến. Vẫn giữ chặn redirect để bảo vệ credentials. [Quy tắc tương thích Cloudflare](https://developers.cloudflare.com/workers/configuration/compatibility-flags/#reject-redirects-in-fetch).
- Lỗi trả về chỉ gồm enum/nhóm chẩn đoán cố định; không trả provider description/body, mã, verifier, access/refresh token hay secret vào thông báo hoặc artifact.

## Kiểm chứng Keychain trên native app thật — 19/12/2026

App thử nghiệm `Skillhub GitHub QA.app`, bundle ID `com.skillhub.system-consistency.qa`, debug arm64, ký ad-hoc. Dùng đúng root trong `native-qa-root.json`; watcher tắt, Agent roots trỏ QA, catalog auto-refresh tắt riêng trong fixture để không quét GitHub ngoài bài kiểm tra auth.

1. **Lưu phiên:** chủ tài khoản bắt đầu một yêu cầu mới và xác nhận ngay. `native-keychain-signin.json` ghi nhận preference `enabled`, Keychain lookup exit **0** và mục QA tồn tại. Trước đó mục này không tồn tại (exit 44). Luồng native chỉ bật preference sau khi đổi token, xác minh user và lưu bundle thành công.
2. **Mở lại:** dừng đúng PID QA, khởi động lại cùng binary SHA-256 `1944da6714a775d2482087a931ce4d2c03b7da18c1febfbfaae0579de010dbd2`. PID đổi **12825 → 25775**; preference `enabled` được ghi nguyên khối với inode mới **122501067 → 122502421**, mtime tăng; mục Keychain vẫn tồn tại. Theo đường `initialize → restore(false)`, lần ghi này chỉ diễn ra sau khi native đọc và giải mã cấu trúc bundle từ Keychain thành công, trước khi cài phiên vào bộ nhớ. Xem `native-keychain-relaunch.json`.
3. **Ngắt cục bộ:** chủ tài khoản bấm nút native “Ngắt GitHub trên máy này”. Công cụ kiểm tra độc lập preference **disabled**, Keychain lookup exit **44** (không tìm thấy mục), không chỉ dựa vào việc nút đổi trạng thái. Xem `native-keychain-disconnect.json`. Phiên QA đã được dọn; grant GitHub trên thiết bị khác không bị thu hồi.

Công cụ xác minh chỉ tra metadata Keychain, không dùng `-w`/`-g`, không đọc/xuất password/token. Sau cập nhật Codex, công cụ UI mới chưa nạp đầy đủ và github.com có quyền điều khiển bị từ chối; chủ tài khoản thực hiện xác nhận/nút ngắt, còn tiến trình, metadata Keychain và SQLite được công cụ kiểm tra độc lập. Khôi phục phiên sau restart được chứng minh bằng đường code và metadata ghi lại; không coi đây là ảnh chụp UI sau restart.

Yêu cầu mở từ tối 18/12 đã hết TTL 10 phút khi tiếp tục hôm sau; không tái dùng hoặc kéo dài mã cũ. Bài kiểm tra thành công dùng yêu cầu mới, giữ nguyên TTL bảo mật.

## Kiểm thử và dữ liệu liên quan

- Frontend **95/95** qua; sau chốt cô lập workspace/phiên cuối, **54/54** kiểm thử liên quan qua. Build giao diện thành công.
- Lượt backend toàn bộ: **268** lib tests qua, **1** bài phụ thuộc đường dẫn Home chạy riêng qua, **5** repair/migration qua. Bài Home dùng binary QA từ thư mục dưới Home; không sửa tính năng ngoài phạm vi để làm test qua. Bốn ignored giữ nguyên; không chạy gói raw cực lớn/probe GitHub rộng.
- Sau bổ sung lỗi an toàn: auth Rust **3/3**, Worker **5/5**, `cargo check --locked --all-targets` qua. Không chạy lặp toàn ứng dụng khi không có thay đổi liên quan.
- Một lượt benchmark release trước thay đổi thông báo lỗi: reader 429 Skill / 448 target / 2.109 binding p95 **243,21 ms**, history reader p95 **11,62 ms**, đều qua ngưỡng sẵn có.
- `native-auth-domain-integrity.json`: skills, groups, installations, catalog_repos, catalog_entries, scan_roots, agents, sync_stores khớp hash trước/sau; integrity **ok**, lỗi khóa ngoại **0**, watcher **0**. Không mở Library thật, không dùng Agent root thật hoặc kết nối iCloud trong smoke này.
- Native QA trải qua một flow thành công sign-in → cold process restart → local disconnect. Các lần trước thất bại do cờ runtime và yêu cầu hết hạn được giữ làm bằng chứng, không tính là flow thành công.

## Giới hạn và bàn giao

- Đã kiểm chứng native arm64 debug ad-hoc; chưa phát hành installer Universal/notarized hay thay ứng dụng đang cài. Không tuyên bố kiểm chứng runtime trên Intel.
- Rotation, save/delete failure và generation races được kiểm tra bằng fixture/mocks; không chờ token thật hết 8 giờ hoặc thu hồi grant thật để ép lỗi.
- Mã nguồn ở worktree/nhánh nêu trên. `source-manifest.json`, `scope.json`, `implementation.patch`, `changed-sources.zip`, `SHA256SUMS` cho phép review/khôi phục; patch chỉ chứa source/docs/tests thay đổi so với baseline. Main tracked và báo cáo điều tra cũ được giữ nguyên.
