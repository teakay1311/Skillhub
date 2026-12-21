# Điều tra Marketplace/GitHub trên v0.1.6

**Kết luận: kết nối GitHub vẫn hoạt động, nhưng ứng dụng dùng truy cập ẩn danh có quota thấp; hai nguồn lớn đang giữ lỗi RATE_LIMITED nên chưa thay danh mục đi kèm. Có hai điểm cần điều chỉnh trong ứng dụng: tự làm mới gọi cả nguồn chưa đến hạn và trạng thái/hướng dẫn chờ chưa phản ánh thời hạn. Không có giới hạn cứng 646 Skill trong code.**

## 1. Phạm vi và cách thu thập

Đã xác minh app cài tại `/Applications/Skill Manager.app` là v0.1.6, bundle ID `com.skillhub.skillmanager`. Source đang ở main commit `18e2f1e69872782c64e7d5273247141184971b03`. Đọc SQLite bằng URI mode=ro, query_only và transaction chỉ đọc; không gọi Database::open, seed, migration hoặc mở ứng dụng. Chỉ lấy metadata Marketplace, không sao chép database hoặc nội dung Skill của người dùng.

Kiểm tra mạng dùng curl hệ thống với TLS verification bình thường, không Authorization và không dùng tài khoản/token gh. Tổng cộng ba endpoint công khai: rate_limit, một repository metadata và một repository search. Sau khi thấy core còn ít quota đã dừng mọi request GitHub; các probe còn lại chạy Node và mock HTTP ở localhost với DB tạm. Không chạy smoke UI hoặc quét toàn GitHub.

## 2. Vì sao luôn thấy 646

[local-catalog-state.json](local-catalog-state.json) được lấy lúc 23:52:03 ngày 18/12/2026 (UTC+7):

| Nguồn | Skill trong DB | Dữ liệu hiện hành | Trạng thái |
|---|---:|---|---|
| anthropics/skills | 20 | live | Đã kiểm tra |
| openai/plugins | 131 | bundled | RATE_LIMITED; chưa lập chỉ mục live đầy đủ |
| vercel-labs/agent-skills | 9 | live | Đã kiểm tra |
| github/awesome-copilot | 486 | bundled | RATE_LIMITED; chưa lập chỉ mục live đầy đủ |
| Tổng | **646** | 29 live + 617 bundled | 4 nguồn |

Đây là tổng số bản ghi đã lưu, không phải giới hạn số Skill ứng dụng cho phép và không phải toàn bộ Skill trên GitHub. Hai nguồn live chứng minh ứng dụng đã kết nối trực tiếp thành công. Hai nguồn còn lại giữ snapshot để danh mục vẫn dùng được khi cập nhật bị chặn. Nếu upstream chưa đổi thì nguồn cập nhật thành công vẫn có thể giữ nguyên số lượng.

Ảnh chụp đang ở danh mục lưu; ô tìm kiếm trống nên nút “Tìm trên GitHub” bị vô hiệu hóa theo điều kiện tối thiểu hai ký tự (`MarketplacePage.tsx:117`). Gõ vào ô trước hết lọc danh mục local; bấm nút mới gọi tìm repository trực tuyến. Dữ liệu trực tuyến được đưa vào danh sách Skill sau khi xác minh SKILL.md; UI không hiển thị danh sách thô mọi repository do API trả về (`MarketplacePage.tsx:30–38`, `marketplace.rs:1593–1623`). Vì vậy tìm được repo không đồng nghĩa đã hiển thị được Skill.

## 3. Quota thật và phép đo mạng

Theo [GitHub REST rate limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api), truy cập không xác thực có quota chính 60 request/giờ theo IP; các chương trình cùng IP có thể dùng chung. Đăng nhập GitHub trên trình duyệt hoặc gh không tự xác thực HTTP client riêng của ứng dụng. Client hiện chỉ gửi User-Agent/Accept (`github_runtime.rs:29–39`), không có luồng token/login.

Theo [GitHub Search API](https://docs.github.com/en/rest/search/search), tìm kiếm ẩn danh có quota riêng 10 request/phút và chỉ trả tối đa 1.000 kết quả mỗi truy vấn. Đây là giới hạn của GitHub, không phải tổng số repo GitHub hoặc giới hạn 1.000 Skill.

[live-github-curl.json](live-github-curl.json), khoảng 23:53:26 ngày 18/12/2026:

- `/rate_limit`: HTTP 200, core dùng 56/60, còn 4.
- `/repos/anthropics/skills`: HTTP 200, core còn **3/60**; reset theo header là **00:48:23 ngày 19/12/2026, UTC+7**.
- `/search/repositories`: HTTP 200, trả repository; search bucket còn 8/10 tại phản hồi đó.

Cần phân biệt hai bucket: tìm thấy repo tiêu search quota, nhưng xác minh một repo mới cần metadata, commit và tree — tối thiểu khoảng 3 request core khi chưa cache, rồi các request raw để đọc SKILL.md. Với 3 core còn lại, khám phá nhiều repo dễ bị ngắt giữa tìm kiếm và xác minh. Raw-content request không được cộng như core API request; raw host cũng có thể trả lỗi/giới hạn riêng.

Không có HTTP status/body/header gốc tại đúng thời điểm chụp ảnh; DB chỉ giữ mã RATE_LIMITED và hạn chờ. Do đó đã xác nhận app từng gặp đường xử lý rate limit và hiện quota core rất thấp, nhưng **chưa xác định lỗi trong ảnh là primary, secondary hay raw host**. Không khẳng định toàn bộ 56 lượt IP đã dùng đều do ứng dụng. Các reset trên là kết quả đo lúc điều tra, không phải bảo đảm mọi lỗi sẽ hết vào giờ đó.

Một phép thử bằng urllib Python thất bại vì CA của Python trên máy, không dùng làm bằng chứng ứng dụng lỗi TLS. Curl hệ thống xác minh TLS bình thường và thành công; cả hai kết quả được giữ để phân biệt lỗi công cụ với lỗi sản phẩm.

## 4. Hai điểm cần sửa trong ứng dụng

### GH-01 — Medium: auto refresh gọi lại cả nguồn chưa đến hạn

`catalogService.ts:31` quyết định chạy nếu có bất kỳ nguồn đến hạn/cần live index; dòng 43 gọi `marketplaceRefreshIndex()` không truyền repoId. Backend `marketplace.rs:373` chọn tất cả nguồn enabled. Backend chỉ bỏ qua cooldown RATE_LIMITED đang hiệu lực, không bỏ qua một nguồn live đầy đủ còn mới 24 giờ trong lượt tự động này.

Probe UI dùng chính module production: fixture gồm một nguồn fresh + một nguồn due. Auto refresh gọi backend với danh sách args rỗng — nghĩa là tất cả nguồn. Xem [ui-probes-result.json](ui-probes-result.json), [ui-probes.ts](ui-probes.ts).

Probe backend được thêm **chỉ trong bản sao QA** và chạy với mock HTTP: nguồn `qa/catalog` đã cập nhật, next_refresh_at còn 24 giờ; thêm nguồn `qa/due` rồi gọi đường chung. Kết quả phát sinh **2 request thừa** đến `/repos/qa/catalog` và `/repos/qa/catalog/commits/main`, bên cạnh request nguồn đến hạn. [mixed-due-refresh.log](mixed-due-refresh.log) ghi đường request; [backend-probe.rs](backend-probe.rs) là probe có thể chạy lại trong module catalog_ready_tests của bản sao.

[local-state-followup.json](local-state-followup.json) còn cho thấy last_checked_at của hai nguồn live tiếp tục tăng trong khi hai nguồn kia vẫn RATE_LIMITED. Quan sát này không phân biệt người dùng bấm refresh thủ công với timer; probe/call graph mới là bằng chứng cho đường tự động.

**Hướng sửa:** giữ riêng ý nghĩa auto refresh và refresh thủ công; auto chỉ gọi đúng nguồn đến hạn/cần xác minh, giữ single-flight và cooldown hiện có. Refresh tất cả do người dùng yêu cầu vẫn giữ khả năng force theo chính sách, không bỏ qua thời hạn GitHub. Không sửa bằng cách xóa cache hoặc tăng concurrency.

### GH-02 — Low: không hiển thị hạn thử lại, trạng thái rate chỉ dựa vào lỗi đã lưu

`stateBridge.ts:317` gán connection=rate khi một repo còn lastErrorCode=RATE_LIMITED, không xét nextRefreshAt đã qua hay chưa. Probe với deadline đã hết vẫn trả rate. Đây là trạng thái lỗi cũ còn lưu, không phải phép đo quota thời gian thực; nhãn hiện tại khiến người dùng khó phân biệt.

Backend có retry_after_secs, nhưng `extractErrorMessage` tại `tauriBackend.ts:416` chỉ trả title/message/code; modal `MarketplaceModals.tsx:494` chỉ nói chờ và thử lại, không hiện giờ còn lại hoặc phạm vi nguồn bị ảnh hưởng. Một nguồn rate còn làm banner chung trông như toàn GitHub đã mất kết nối, dù các nguồn khác đã live.

**Hướng sửa:** giữ hạn thử lại theo nguồn, hiện giờ/thời gian còn chờ và phân biệt “đang cooldown” với “lần cập nhật trước bị giới hạn, hiện có thể thử lại”. Không tự xóa lỗi hoặc tuyên bố đã cập nhật chỉ vì hết giờ; chỉ thành công HTTP/commit mới xác nhận trạng thái nguồn.

## 5. Phạm vi xử lý phù hợp

Ưu tiên GH-01 để giảm request thừa và GH-02 để thông báo chính xác. Giữ bốn nguồn hiện có, dữ liệu live/snapshot, thao tác tải/nhập Skill, checkpoint, pin commit và chính sách bảo vệ. Không cần thêm Agent hoặc thay iCloud/Thư viện cho vấn đề này.

Giữ chế độ dùng ngay không đăng nhập theo lựa chọn đã duyệt đồng nghĩa vẫn phải tôn trọng quota và phân trang GitHub. Xác thực GitHub tùy chọn có thể nâng quota nhưng là một lựa chọn phạm vi riêng, chưa triển khai hoặc tự thêm trong lượt này. Không có cơ sở hứa hiển thị toàn bộ GitHub không giới hạn chỉ bằng đổi giao diện hoặc bỏ cảnh báo.

## 6. Tính toàn vẹn

**Chưa sửa code, cấu hình hoặc dữ liệu ứng dụng.** Cả 722 file tracked giữ nguyên SHA-256 so với trước điều tra; chỉ thêm thư mục báo cáo này, không commit/push. Không xóa cache để thử. DB dùng query-only; khi app đang chạy, nó vẫn có thể cập nhật metadata theo luồng hiện hành của chính app.

[findings.json](findings.json) tách finding ứng dụng, giới hạn GitHub và điều chưa chứng minh. SHA256SUMS bảo vệ các artifact. Đây là điều tra tập trung Marketplace/GitHub, không phải audit toàn ứng dụng.
