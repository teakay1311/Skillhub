# Kết quả sửa F01 + S01 — Skill Hub

Đã triển khai vào checkout hiện tại, nhánh `codex/f01-s01-approved`, trên HEAD nền `2618d5770348977a2fad2a74c0c333e173efad98`. Chưa commit, merge, push hoặc phát hành. Phạm vi: hai mục đã duyệt và các nhánh gọi trực tiếp liên quan; không thêm tính năng, dependency runtime hoặc đổi schema/backend.

## 1. Cần sửa — đã xử lý

| Mục | Vị trí | Lỗi và nguyên nhân đã xác minh | Điều chỉnh thực tế |
| --- | --- | --- | --- |
| F01 — detail loading | `src/state/AppContext.tsx:879`, `src/components/pages/MarketplaceDetailPane.tsx:13` | IPC detail đã reject nhưng UI suy ra loading chỉ từ `contentLoaded=false`. Toast hết hạn thì pane vẫn như đang tải. | Một state tạm cho pane, phân biệt loading/error với khả năng có nội dung; lỗi tồn tại qua cả hai tab và sau khi đóng toast. Không có nút, timer hay auto-retry mới. |
| F01 — readback và ownership | `src/services/tauri/stateBridge.ts:19`, `:432`; `src/types/models.ts:129` | Readback tạo object catalog mới; owner chỉ theo key không đủ để loại kết quả cũ. Review phát hiện thêm đường mở catalog từ Library khi discovery còn bật. | Owner gồm workspace/root/auth/source/session/key/commit, token riêng mỗi lần mở; dùng `mpGet` xác định đúng mục hiển thị. Giữ pending/error qua readback cùng revision; revision khác kết thúc view cũ và không tự fetch revision mới. |
| F01 — shared download | `src/state/AppContext.tsx:881` | Detail và download dùng chung request nhưng hai catch có thể báo trùng hoặc báo sau khi đổi context/unmount. Review có probe fail rõ ràng. | Giữ một request cho cùng identity; token mở pane không nằm trong request identity. Request sở hữu cờ thông báo để báo lỗi một lần; kiểm tra context/lifetime. Download A vẫn dùng snapshot A khi đang xem B. Callback dọn map chỉ xóa đúng promise của mình. |
| S01 — dependency dev | `package.json:29`, `pnpm-lock.yaml`, `tests/github-followup.test.tsx:196` | Audit trước sửa có cảnh báo ở Vitest/mocker và Tinypool gián tiếp. Đây là rủi ro dev dependency; chưa chứng minh đường khai thác ứng dụng native. | Ghim Vitest **4.1.12**, cập nhật graph liên quan và loại Tinypool. Vite **6.4.6**, specifier/version/integrity/snapshot của graph production giữ nguyên. |

Cách tái hiện F01 trước sửa: mở một summary chưa có body, cho detail trả `REVISION_MISMATCH`, `RATE_LIMITED` hoặc `GITHUB_OFFLINE`; chuyển SKILL.md/Tệp rồi đóng toast. Code cũ vẫn hiển thị loading dù request đã kết thúc. Regression đầu tiên có **10 fail / 5 pass**; hai test cleanup bổ sung cũng fail trên baseline. Không giữ các assertion cũ chỉ xác nhận sự tồn tại của bug.

Cách tái hiện các nhánh review: bật discovery chỉ chứa B rồi từ Library mở catalog A; hoặc mở A đồng thời tải A và reject request chung; hoặc đổi root/workspace/auth/session/revision/unmount trước khi reject. Có **10 ca regression fail** trước lượt sửa review cuối cùng, sau đó toàn suite đạt.

S01 được tái hiện bằng audit lockfile và graph trước/sau. Lần chạy Vitest 4 đầu tiên có bốn failure do helper gọi lại `spyOn` nhưng lịch sử spy được giữ. Chỉ thêm `mockReset()` tại ranh giới pha snapshot; giữ toàn bộ assertion/case cũ. Thay đổi này phù hợp [hướng dẫn migration chính thức của Vitest 4](https://v4.vitest.dev/guide/migration.html#changes-to-mocking).

## 2. Bằng chứng nghiệm thu

| Kiểm tra | Kết quả | Bằng chứng |
| --- | --- | --- |
| Baseline frontend trước sửa | 240/240, Vitest 3.2.7 | `baseline-frontend.log` |
| Frontend bàn giao trong checkout hiện tại | **266/266**, 19 tệp, không skip | `delivery-frontend.log` |
| Typecheck và production build | exit 0 | `delivery-typecheck.log`, `delivery-build.log` |
| Worker | **5/5**, không skip | `delivery-worker.log` |
| Rust `--all-targets --locked --offline -- --test-threads=1` | **305 lib + 8 repair = 313 pass**, 0 fail, 4 ignored, 0 filtered | `rust-all-targets.log` |
| Frozen install | Thành công trong QA và checkout bàn giao; store riêng, không sửa config toàn cục | `s01-frozen-exact.log`, `delivery-frozen-install.log` |
| npm audit toàn bộ / production | **0 / 0 cảnh báo** tại lần kiểm tra | `dependencies-audit.json`, `dependencies-production-audit.json` |
| Graph dependency | Không còn Tinypool; cả 6 snapshot production cùng version, integrity và graph; Vite không đổi | `dependency-integrity.json`, `lock-delta.json` |
| Review độc lập | Hai finding Important và toast trên trang khác được xử lý; không còn mục hoãn | `review-summary.md`, `final-review-red.log` |
| Native smoke | **Một phiên thành công, hai luồng tập trung**, ứng dụng QA đã thoát | `native-observations.md`, `native-integrity.json` |

Nghiệm thu chính dùng Node 22.23.1 đã có trên máy; chạy lại lệnh mặc định khi bàn giao cũng nhận Node 22.23.1 và đạt 266/266. Đầu phiên PATH từng trả Node 24.21.0; không cài/nâng Node, pnpm hay sửa cấu hình toàn cục. Build JavaScript bàn giao trùng byte với bundle đã kiểm tra native.

Bốn Rust test ignored được giữ đúng chủ đích: `r1_final_history_reader_12_skills_2_categories_8_scans`, `bench_m1`, `live_marketplace_catalog_contract`, `warm_reader_429_skills_448_targets_2109_bindings`. Không chạy lại ba benchmark vì delta không sửa reader/cache/timing. Không coi ignored là passed; native đã thực hiện refresh thật, nhưng không thay thế bằng tuyên bố rằng ignored live-contract test đã chạy.

## 3. Hai luồng native và dữ liệu liên kết

1. Summary catalog → đổi revision trong **database QA cách ly** để tạo race xác định → mở detail báo “Phiên bản danh mục đã thay đổi.” → đóng toast → cả SKILL.md/Tệp vẫn có lỗi, không loading. Dùng nút Làm mới hiện có: GitHub trả revision mới `719bc4d…`; đóng/mở lại A tải được đúng body và tệp `LICENSE.txt`, `SKILL.md`.
2. Chuyển A→B→A sau khi nạp: đúng tên/body mỗi mục; đọc Library vẫn **429 Skill**; AI Agents vẫn có **10 Agent** với nguồn QA, Hermes 44, alias 317, nguồn trực tiếp 448. Số IPC chính xác được chứng minh ở regression, không suy ra từ tốc độ UI native.

Database QA `integrity_check=ok`, `foreign_key_check=[]`. **15 bảng được bảo vệ** (gồm skills/packages/groups/physical_installations/agent_consumers/scan/cloud/profile/backup) có cùng số hàng và hash. **819 tệp và symlink** package–source không đổi. UUID/đường dẫn/capabilities của Agent giữ nguyên: chỉ `detected`, `detected_version`, `ready` đổi do auto-probe sẵn có khi mở trang AI Agents. Khôi phục các giá trị probe suy ra từ code seed **trong bản sao hàng ở bộ nhớ** tái tạo chính xác hash bảng trước đó; không restore database.

Catalog/app_meta thay đổi khi refresh là dự kiến. Giới hạn bằng chứng: chỉ lưu hash toàn bảng app_meta trước smoke, không lưu baseline từng key; vì vậy không khẳng định mọi key app_meta bất biến. Các bảng dữ liệu liên kết được so riêng như trên. Phiên native dùng fixture mới, không mở editor; cuối phiên có 0 draft. Truy vấn hash loại các bảng FTS cũng không bao gồm `editor_drafts`, nên không tuyên bố đã so hash draft trước/sau trong native; các test editor/draft hiện có vẫn nằm trong suite đầy đủ đã đạt. Hai data root mặc định của ứng dụng thật vẫn không tồn tại; mọi Agent root của phiên native nằm trong QA.

## 4. Không cần sửa / không mở rộng

- Rate limit GitHub trong refresh thật: UI giữ danh mục đã lưu và hiện thời điểm thử lại. Không đổi quota, cooldown hay tự retry.
- Không sửa backend, auth flow, cloud, installer hoặc chức năng khác vì delta không yêu cầu. Không chạy lại smoke OAuth/iCloud/toàn app.
- Không còn lỗi **Cần sửa đã kiểm chứng** trong phạm vi F01 + S01 và các luồng liên quan đã nghiệm thu. Kết quả không phải bằng chứng ứng dụng không thể còn lỗi ở mọi điều kiện.

## 5. Bảo toàn và phục hồi

Chỉ **9 tệp source/test/manifest/lock** của bản sửa được áp dụng bằng patch so với preimage đã lưu; thêm báo cáo và evidence JSON này. Giữ nguyên **1.253 tệp baseline khác** và cả **5 tệp untracked có trước**. Ba tệp có phần sửa chung với công việc trước (`AppContext.tsx`, `models.ts`, `stateBridge.ts`) được đối chiếu hash với bản overlay QA, không reset/restore từ HEAD. Cache `tsconfig.tsbuildinfo` do build tạo lại đã được trả về preimage. `node_modules` cũ vẫn giữ riêng tại QA root; bản dependency hiện tại cài đúng lockfile mới.

Bằng chứng và preimage riêng tư được lưu bền tại:
`/Users/teakay/.codex/visualizations/2026/12/23/01a2a191-4692-7312-bbc2-ab67e8c61b65/f01-s01-repair/`

Có `changes/F01.patch`, `changes/S01.patch`, hash trước/sau, preimage từng tệp và `SHA256SUMS`. QA runtime còn ở `/private/tmp/skillhub-repair-8hb0nthm/`; không phụ thuộc thư mục tạm để giữ bằng chứng nhỏ và patch phục hồi.

Phục hồi chỉ dùng hunk của mục cần hoàn tác sau khi đối chiếu hash. Nếu code đã đổi thêm thì xử lý hunk thủ công; không chạy reset/clean/restore cả tệp theo HEAD. Hoàn tác S01 theo cặp manifest/lock cùng helper tương thích, giữ F01; nếu advisory quay lại thì S01 được ghi chưa hoàn thành. Không tự thực thi rollback.

Các quyết định khi triển khai:
- Giữ patch/preimage và worktree, thay cho commit rồi xóa bằng chứng. Nếu bản sao lưu mất, việc tách sửa của phiên này khỏi công việc cũ sẽ khó hơn; có checksum và bản sao bền để giảm rủi ro.
- Giữ một activity log hợp lệ theo `notifyInternal` hiện có, kiểm tra đúng một lần. Loại log hoàn toàn sẽ thay đổi lịch sử hiển thị; báo trùng cũng được regression chặn.
- Nâng toast của pane ẩn từ Minor lên Important vì kế hoạch yêu cầu owner của pane đang hiển thị. Chặn toast ngoài Marketplace, vẫn giữ lỗi trong pane khi quay lại; đánh giá sai có thể làm giảm một thông báo nền, đã kiểm tra download độc lập vẫn được báo.

Page kế hoạch không cập nhật được vì kết nối Pages của phiên này báo `page_read_forbidden`; không thay đổi quyền chia sẻ. Nội dung đã duyệt và kết quả thực thi được giữ trong bộ bằng chứng. Không còn quyết định kỹ thuật nào cần chốt để hoàn thành phạm vi sửa này.
