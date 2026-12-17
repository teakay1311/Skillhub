# Marketplace sẵn sàng sau khi cài đặt

Triển khai trên nhánh `codex/marketplace-ready`, nền `4182dce` (v0.1.3). Chỉ thay đổi luồng catalog Marketplace; chưa merge, push hoặc phát hành installer mới.

## Hành vi đã triển khai

1. Khởi tạo catalog từ snapshot được đóng gói, không cần đăng nhập hoặc gọi GitHub. Gói chứa 643/1.090 Skill ứng viên đủ điều kiện kiểm tra cấu trúc, an toàn và giấy phép phân phối. Bốn nguồn giữ nguyên: anthropics/skills (17), openai/plugins (131), vercel-labs/agent-skills (9), github/awesome-copilot (486). Snapshot 6.852.699 byte; 447 mục bị loại có lý do trong `src-tauri/resources/marketplace-snapshot.report.json`. Giữ nguyên notices và điều khoản nguồn trong `marketplace-NOTICES.txt`.
2. Mở Marketplace tự kiểm tra GitHub ở nền khi đến hạn, dùng chung một request với thao tác làm mới. Hiện catalog và thông báo inline; không chiếm modal hoặc xóa bản nháp. Lần thành công tiếp theo cách 24 giờ; lỗi thông thường thử lại sau 5 phút, rate limit theo GitHub. Sự kiện online kiểm tra lại thời hạn, không bỏ qua cooldown.
3. Chốt commit thật trước khi đọc tree/Markdown; commit ETag và blob SHA tránh tải lại dữ liệu không đổi. Chỉ công bố nguồn đã đọc xong bằng transaction. Nguồn lỗi giữ cache, nguồn thành công vẫn được cập nhật. Refresh catalog không tự tải package hay cài lên Agent.
4. Dữ liệu local giữ đúng repo/path/commit: ID entry ổn định, package hash chỉ giữ khi đúng cùng phiên bản; trạng thái tải được đối chiếu thư viện trong cùng SQLite read transaction. Kết quả cũ bị bỏ khi đổi workspace/storage hoặc nguồn bị tắt/xóa/đổi revision. Không giữ dataset lock qua thời gian HTTP.
5. Seed chỉ áp dụng nguồn mặc định đang bật, chưa index và chưa có entry. Không bật lại nguồn đã tắt/xóa, không ghi đè cache cũ hoặc catalog live rỗng hợp lệ. Prune trên 100 MiB xử lý trọn nguồn quá 24 giờ, có bundled fallback cho nguồn mặc định đang bật; không tạo vòng lặp prune–seed. Không đổi schema, dependency, định dạng sync/backup hoặc logic iCloud/Agent.

## Bằng chứng kiểm chứng

Các file dưới [qa/marketplace-ready](qa/marketplace-ready/) được lưu từ lần chạy thực tế ngày 2026-12-17.

| Phạm vi | Kết quả | Bằng chứng |
|---|---|---|
| Rust toàn bộ targets | 169 test thư viện đạt, 1 test có sẵn ignored; 5 test maintenance đạt | `rust-final.log` |
| 10 test catalog chuyên biệt | Seed/idempotence, nguồn tùy chỉnh/tắt/xóa/live-empty, rollback, prune/reopen, checksum/an toàn, ETag/blob/hash/ID, toggle ABA, đổi storage hủy refresh, restore revision, snapshot reader nhất quán đều đạt | `catalog-tests.log`, chạy lại trong `rust-final.log` |
| Frontend | 53 test đạt, gồm single flight, partial error, draft/modal/filter, đổi workspace, dữ liệu nguồn và thao tác từ nguồn còn tốt | `frontend-final.log` |
| Typecheck/build web | Đạt | `typecheck-final.log`, `frontend-build.log` |
| Build native macOS arm64 | `.app` debug đóng gói và ký ad hoc thành công, có notices; không notarize | `native-build.log` |
| Khởi tạo backend offline | 643 entry, đủ Markdown/manifest, thư viện rỗng, không gọi mạng; 1.113 ms ở lần đo này | `offline-proof.json` |
| Native tự cập nhật | Chỉ mở Marketplace, không nhấn Refresh, không dùng harness refresh: cả 4 nguồn có `last_checked_at`, không lỗi | `native-auto-proof.json`, `native-auto-open.json` |
| Native tìm kiếm/chi tiết | Tìm `web-design` trả 2 Skill; mở chi tiết có repo/path/commit/license/risk | `native-auto-search.json`, `native-detail.json`, `native-marketplace-verified.png` |
| GitHub/tải thật | Refresh 4 nguồn trong 3.387 ms; tải `vercel-labs/agent-skills/skills/deploy-to-vercel`, trạng thái `Đã tải`, UUID/hash còn đúng sau mở lại; không cài Agent | `online-proof.json`, `post-download-integrity.json` |
| Toàn vẹn dữ liệu QA | `integrity_check=ok`, không lỗi khóa ngoại, bốn nguồn kiểm tra thành công | `online-proof.json`, `post-download-integrity.json` |
| Bảo toàn bản phát hành cũ | Main vẫn `4182dce`, checkout gốc sạch; SHA256 DMG v0.1.3 vẫn `b1951eafb578aaec79a01c64830548562d3daf3bed819f405e9a1ef396b43389` | `scope-verification.json` |

Giới hạn: số đo offline là thời gian backend khởi tạo, không phải chứng nhận thời gian render toàn ứng dụng. Trong phiên quan sát native, lần đầu cửa sổ/WebView chưa cung cấp nội dung; sau khi cửa sổ sẵn sàng đã xác minh duyệt/tìm kiếm/chi tiết và auto refresh. Thử sandbox chặn mạng không tạo được bằng chứng UI offline đáng tin cậy; bằng chứng offline ở đây là đường backend production không gọi mạng và test tự động. Không thay đổi Wi-Fi hoặc thư viện người dùng. Đây là kiểm tra native arm64, chưa phải QA installer universal/notarized. Không chạy smoke lặp toàn ứng dụng.

`online-proof.json.sources` ghi trạng thái trước refresh (gồm lỗi offline của pha mô phỏng trước); trạng thái sau refresh nằm trong `post-download-integrity.json`. `native-auto-proof.json` dùng fixture mới, chứng minh auto refresh độc lập với harness mạng. Các tiến trình QA đã đóng sau kiểm tra.

## Chạy lại có kiểm soát

```sh
pnpm test
pnpm typecheck
pnpm build
cargo test --manifest-path src-tauri/Cargo.toml --all-targets --locked --offline -- --test-threads=1
```

Generator chỉ dành cho phát triển, không chạy lúc mở ứng dụng:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --example build_marketplace_snapshot -- --fetch /tmp/skillhub-catalog-sources /tmp/marketplace-snapshot.json
```

Kiểm tra nguồn, báo cáo loại trừ và notices trước khi thay snapshot trong `src-tauri/resources/`. Generator dùng parser/validator của ứng dụng; không thêm dependency hoặc token.

Harness mạng chỉ nhận thư mục QA tuyệt đối có prefix và marker riêng, không dùng thư viện mặc định:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --example verify_marketplace -- offline /tmp/Skillhub-QA-marketplace-new /tmp/catalog-offline.json
cargo run --manifest-path src-tauri/Cargo.toml --example verify_marketplace -- online /tmp/Skillhub-QA-marketplace-new /tmp/catalog-online.json
```

Rollback mã nguồn bằng cách quay về nền `4182dce`; catalog mới chỉ dùng bảng catalog và app_meta đã có, không migrate dữ liệu thư viện. Không xóa package, UUID, nhóm hoặc thư mục dữ liệu khi rollback.
