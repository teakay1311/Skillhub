# Kiểm chứng phát hành v0.1.3 — 17/12/2026

## Phạm vi

Gộp `fix/google-oauth` tại `a74a25b` và `codex/icloud-folder-sync` tại `a8494bd`, bao gồm toàn bộ 15 file sửa/test chưa commit của nhánh iCloud. Không thêm tính năng ngoài hai nhóm thay đổi đã được chấp thuận.

Các conflict được đối chiếu theo hợp đồng nguồn quét đã review: giữ source registry/cache/policy và cờ `allow_sensitive=true` bị từ chối theo từng item; đồng thời giữ kiểm tra overlap và storage schema mới của folder sync. Công cụ bảo trì được cập nhật sang schema 2 và bảng sync_stores. Hai bộ regression đều được giữ.

## Bằng chứng

| Kiểm tra | Kết quả | Log |
|---|---|---|
| Frontend `pnpm test` | 46/46 đạt | [frontend](qa/release-v0.1.3/integration-frontend-final.log) |
| `pnpm typecheck` | Exit 0 | [typecheck](qa/release-v0.1.3/integration-typecheck-final.log) |
| Rust `cargo test --all-targets --locked --offline` | Lần song song: 158 đạt, 1 lỗi khóa tạm thời, 1 benchmark ignored; gói 100 MiB roundtrip đạt | [lần đầu](qa/release-v0.1.3/integration-rust.log) |
| Rust chạy lại tuần tự, bỏ lặp gói 100 MiB vừa đạt | 158 library đạt, 0 lỗi, 1 benchmark ignored; 5 test bảo trì đạt | [tuần tự](qa/release-v0.1.3/integration-rust-serial.log) |
| Nhóm hồi phục đổi thư viện gây lỗi lần đầu | 2/2 đạt riêng; đồng thời đạt trong lần tuần tự | [nhóm M3](qa/release-v0.1.3/m3-recheck.log) |
| Production web + Universal build | Đạt; không thêm dependency | Log build và verification.json kèm Release |

Tổng cộng 159 test library khác nhau đã đạt qua các lượt trên. Lần song song báo `Thư viện đang bận` trước callback giả lập `QA activation`; không thay code/khóa filesystem hay nới assertion để làm xanh test. Hai test M3 và toàn bộ suite tuần tự đã đạt. Không coi lần song song đầu là một lần chạy sạch.

Gói được kiểm tra `hdiutil verify`, mount chỉ đọc, `lipo -archs`, `codesign --verify --deep --strict`, version/bundle ID và so khớp icon/LICENSE. Khởi động app 6 giây với thư viện QA riêng xác nhận schema 2, SQLite integrity `ok`, không vi phạm khóa ngoại và không còn bảng tài khoản dịch vụ cũ trong thư viện mới. Đây là kiểm tra startup, chưa phải thao tác đầy đủ trên UI native.

Binary được đối chiếu không chứa `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com/drive`, `SKILL_MANAGER_GOOGLE_CLIENT` hoặc tên tài nguyên client cũ. Mã runtime/UI/build và tài liệu hướng dẫn hiện hành không còn tích hợp cũ. Migration cùng các báo cáo/fixture/spec lịch sử được giữ làm bằng chứng và bảo vệ dữ liệu, không đóng gói vào app.

[Manifest build inputs](qa/release-v0.1.3/build-inputs.json) ghi mã nguồn/config được kiểm tra tại merge `23e68c8`; commit bằng chứng sau đó chỉ đổi tài liệu/log. Bản đóng gói cuối được build lại sau commit bằng chứng. Commit phát hành, SHA-256, kiến trúc, chữ ký và kết quả tải lại từ GitHub nằm trong `verification.json`/`SHA256SUMS` của Release.

Log đầy đủ còn ở `/private/tmp/skillhub-release-v0.1.3-20261217`.

Không sửa thư viện thật. Bộ test dùng thư mục tạm/replica cô lập. Kiểm tra packaged app dùng `SKILL_MANAGER_DATA_DIR` riêng; không kết nối kho iCloud người dùng. Chưa có phép thử đồng bộ hai Mac vật lý trong đợt phát hành này.
