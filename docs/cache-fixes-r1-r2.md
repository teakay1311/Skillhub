# Sửa hai lỗi cache Marketplace R1/R2

Triển khai theo [kế hoạch đã duyệt](https://chatgpt.com/space/page_bc9768e956c08191bb31c7495b59ed7e), trên nhánh `codex/marketplace-ready`, nền `4182dce`. Báo cáo chỉ mô tả đợt sửa cache này; các thay đổi Marketplace trước đó được giữ nguyên. Chưa commit/merge/push hoặc phát hành DMG.

## Vấn đề

R1: nguồn vừa được GitHub xác nhận cùng commit/304 vẫn bị prune vì ngày nội dung cũ; metadata sau eviction còn giữ lịch 24 giờ, làm frontend bỏ qua tự nạp lại.

R2: refresh đang chờ HTTP có thể nhận 304 sau khi cache đã bị prune/fallback; kiểm tra cấu hình nguồn chưa đủ để xác nhận dữ liệu cache vẫn còn. Kết quả cũ ghi `complete=true`/`Đã kiểm tra` lên catalog rỗng hoặc ghi provenance cũ lên fallback.

## Môi trường và bằng chứng trước sửa

macOS arm64, Rust/Tauri và React/TypeScript theo lockfile hiện có. Không thêm dependency, không đổi schema hoặc định dạng sync/backup. Toàn bộ dữ liệu runtime kiểm tra nằm dưới `/private/tmp/skillhub-cache-fixes-20261217`.

Hai nguyên nhân được xác nhận bằng test trước sửa: tuổi cache không dùng thời điểm xác nhận thành công; publication dùng trạng thái cache chụp trước HTTP. Năm test mới ban đầu đều thất bại trên code cũ, được lưu ở `qa/cache-fixes-r1-r2/red-tests.log`; không hạ assertion để làm test qua.

## Điều tra và sửa nguyên nhân

1. `catalog_cache.rs`: helper freshness dùng lần kiểm tra GitHub thành công hợp lệ, fallback ngày nội dung cho legacy; ngày lỗi mạng hoặc lịch retry không làm mới tuổi cache. Metadata không đủ bằng chứng thời gian không bị dùng để xóa cache tùy tiện. Giữ ngưỡng 100 MiB/24 giờ, bundled floor và live_empty.
2. `catalog_cache.rs`: reset eviction/fallback trong cùng transaction, xóa xác nhận/ETag/reference/blob map không còn đúng và lịch thông thường. Chỉ giữ `RATE_LIMITED` với deadline hợp lệ còn hiệu lực.
3. `catalog_cache.rs`: đối soát metadata cũ một lần qua marker `catalog_cache_prune_fix_v1` trong transaction seed/bootstrap. Giữ entries/ID/hash/config, không nâng cache chưa đầy đủ thành đầy đủ chỉ vì số lượng khớp; giữ live_empty. Bỏ blob map cũ để tránh ghép Markdown snapshot vào commit live mới. Marker rollback cùng metadata nếu SQL lỗi.
4. `marketplace.rs`: chụp representation gồm commit/count thực tế/complete/provenance, đối chiếu lại trong transaction trước publication. Nếu cache đổi, chỉ retry nguồn đó tối đa một lần sau khi nhả lock/transaction. Nếu tiếp tục đổi, trả `CATALOG_CACHE_CHANGED`, giữ dữ liệu thắng tranh chấp và đi qua readback hiện có. Không dùng `CANCELLED` thay cho tranh chấp cache.
5. `marketplace.rs`: ghi freshness và trạng thái thành công cùng transaction, trên metadata vừa đọc lại. Giữ generation/workspace/source revision guards, partial success và deadline rate limit đang hiệu lực. Không giữ dataset lock qua HTTP.

## Ngăn tái diễn và kiểm chứng

Bổ sung 9 test Rust và 2 test frontend cho các nhánh freshness, eviction/rate limit, metadata repair, ETag/blob reuse, SQL rollback và thứ tự HTTP → prune/fallback → publication. Test race dùng Notify/barrier; không dựa vào sleep ngẫu nhiên. Test dùng ngưỡng nhỏ qua helper `prune_with`, không lặp fixture 100 MiB cho từng ca.

Một fixture test cũ được cập nhật để làm hết hạn cả ngày nội dung và lần xác nhận thành công, phù hợp ngữ nghĩa TTL mới. Các assertion về fallback, ID, hash, commit và request count được giữ nguyên; ca mới đã chứng minh cache vừa được xác nhận không bị prune.

| Kiểm tra | Kết quả | Bằng chứng |
|---|---|---|
| Trước/sau sửa | 5 test mới ban đầu bắt lỗi; sau sửa nhóm catalog đạt 19/19 | [red-tests.log](qa/cache-fixes-r1-r2/red-tests.log), [catalog-final.log](qa/cache-fixes-r1-r2/catalog-final.log) |
| Rust toàn bộ targets | 178 test thư viện đạt, 1 benchmark ignored có sẵn; 5 test maintenance đạt; không lỗi | [rust-final.log](qa/cache-fixes-r1-r2/rust-final.log) |
| Frontend/typecheck/build | 55 test đạt; typecheck và build production đạt | [frontend-final.log](qa/cache-fixes-r1-r2/frontend-final.log), [typecheck.log](qa/cache-fixes-r1-r2/typecheck.log), [web-build.log](qa/cache-fixes-r1-r2/web-build.log) |
| Native offline | Có 643 entry, 4/4 nguồn báo GITHUB_OFFLINE và chưa có last_checked; tìm web-design ra 2 Skill, xem overview/SKILL.md/danh sách tệp được | [native-offline-proof.json](qa/cache-fixes-r1-r2/native-offline-proof.json), [ảnh chi tiết](qa/cache-fixes-r1-r2/native-offline-detail.png), [files](qa/cache-fixes-r1-r2/native-offline-files.txt) |
| Native sau bootstrap | Click Marketplace → AX có 20/643 dòng trong upper bound **595 ms**, dưới mục tiêu 2 giây | [native-navigation-timing.json](qa/cache-fixes-r1-r2/native-navigation-timing.json), [AX catalog](qa/cache-fixes-r1-r2/native-online-catalog.txt) |
| Refresh và modal | Refresh GitHub thành công; modal bộ lọc vẫn hiện, chọn Coding và hủy an toàn | [native-refresh-modal.png](qa/cache-fixes-r1-r2/native-refresh-modal.png), [AX](qa/cache-fixes-r1-r2/native-refresh-modal.txt) |
| Phục hồi dữ liệu QA cũ và mở lại | Marker repair=1; cả 4 nguồn đã kiểm tra GitHub thành công. Skill UUID/hash/source_json/group/state và cấu hình/revision nguồn giữ nguyên; backend reader trả Đã tải và đúng local UUID. Không tải/cài thêm package | [upgrade-before.json](qa/cache-fixes-r1-r2/upgrade-before.json), [upgrade-after.json](qa/cache-fixes-r1-r2/upgrade-after.json), [backend proof](qa/cache-fixes-r1-r2/upgrade-backend-proof.json) |
| Toàn vẹn và phạm vi | SQLite integrity=ok, không lỗi khóa ngoại; snapshot giữ SHA256; main sạch và DMG v0.1.3 giữ checksum; không còn tiến trình QA | [scope-proof.json](qa/cache-fixes-r1-r2/scope-proof.json), [backend proof](qa/cache-fixes-r1-r2/upgrade-backend-proof.json) |

**Chưa xác minh mốc cold start 5 giây.** Bộ observer AX không xuất kết quả thời gian hợp lệ và đã được dừng; không dùng thời gian khởi tạo backend hoặc thời gian tool để thay cho cold start của ứng dụng. Bằng chứng duyệt offline và số đo navigation 595 ms là hai kiểm tra độc lập đã đạt. Theo giới hạn kế hoạch, không kéo dài smoke hoặc tự sửa startup ngoài R1/R2; xem [native-timing-unavailable.json](qa/cache-fixes-r1-r2/native-timing-unavailable.json).

Offline được mô phỏng bằng proxy hỏng chỉ trong tiến trình QA; không tắt mạng hệ thống. Đã đối chiếu DB rằng cả 4 nguồn thực sự báo GITHUB_OFFLINE, trong khi catalog vẫn hiện. QA app có bundle ID com.skillhub.skillmanager.marketplaceqa để tách dữ liệu WebView; đã đóng sau kiểm tra. Phiên native chỉ dùng kho tạm mới và bản sao fixture QA của đợt trước, không dùng thư viện thật.


## Phạm vi bảo toàn và giới hạn

Code production của đợt này chỉ đổi `catalog_cache.rs` và `marketplace.rs`; chỉ bổ sung test tại `catalog_ready_tests.rs` và `catalog-refresh.test.tsx`. Không cần sửa UI production, DTO, commands, stateBridge, generator, snapshot 643 Skill, CAS/library, Agent installer hoặc thuật toán iCloud/backup/restore.

Marker repair là cục bộ và chạy một lần; code cũ có thể bỏ qua nó, nhưng chạy lại binary còn hai lỗi có thể tạo trạng thái sai mới. Khi offline chỉ hạ xác nhận không đáng tin và bảo toàn nội dung; không thể suy chắc provenance live/bundled chỉ từ SHA/count. Không reset dữ liệu thật để xử lý giới hạn rollback này.

Kết quả hồi quy chứng minh các luồng đã chạy, không phải bảo đảm mọi chức năng đều không thể lỗi. QA native là bản arm64 debug ký ad hoc có bundle ID riêng, chưa notarize và không phải installer universal mới.

## Hoàn tác

Checkpoint trước sửa lưu ở `/private/tmp/skillhub-cache-fixes-20261217/checkpoint/`, kèm HEAD/diff và SHA256. Nếu cần, đảo riêng các hunk R1/R2 sau khi đối chiếu thay đổi mới của người dùng. Không reset cả worktree, không xóa DB/package/thư viện/bản nháp và không hủy phần Marketplace đã triển khai trước đó.
