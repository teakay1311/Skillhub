# Kiểm chứng chuyển đổi iCloud — v0.1.2

## Phạm vi

Chuyển lớp truyền dữ liệu từ Google Drive/OAuth sang thư mục iCloud của người dùng. Giữ cơ chế gộp phiên bản, xung đột, CAS, UUID, cài đặt Agent, ZIP và khôi phục hiện có. Không thêm CloudKit, máy chủ, tài khoản ứng dụng hoặc dịch vụ trả phí.

## Bằng chứng mã nguồn và kiểm thử

| Luồng | Kiểm chứng | Kết quả |
|---|---|---|
| SQLite v1 → v2 | `core::sync_migration::tests`: liên kết nhóm/Skill/nháp; bản phục hồi toàn kho; chạy lại không đổi; chặn journal chưa phục hồi; lỗi giữa migration rollback | Đạt |
| ZIP cũ | Định dạng sao lưu giữ v1 độc lập schema SQLite; test roundtrip, thiếu gói, archive thay đổi, phục hồi và chuyển thư mục hiện có | Đạt |
| Hai thiết bị | `services::folder_tests`: hai SQLite và hai thư mục bản sao độc lập, chuyển tệp có kiểm soát | Đạt mô phỏng |
| UUID/hash/nhóm/nháp | Gói đi A → B, UUID/hash/nhóm giữ nguyên, nháp A còn, không cài Agent tự động | Đạt |
| Xung đột | Hai thay đổi nội dung riêng; phát hiện nhiều head, từ chối lựa chọn cũ, giải quyết, bản sao khôi phục tạo UUID mới, lượt tiếp theo hội tụ | Đạt |
| Tệp đến chậm hoặc hỏng | Thiếu genesis/cha/gói chờ iCloud; ZIP hỏng báo lỗi; thư viện không bị áp dụng dữ liệu thiếu | Đạt |
| Đặt lại kho | Tiếp tục journal dở, giữ local, máy cũ tạm dừng; tie-break UUID khi reset đồng thời, từ chối epoch lùi | Đạt |
| Dọn epoch | Chỉ dọn object nhận diện được thuộc epoch cũ đã có bằng chứng; giữ epoch tương lai chưa có marker và tệp không nhận diện | Đạt |
| Kết nối/ngắt | Bookmark, ghim descriptor, chặn kho đổi nhận diện, chọn trùng thư viện/Project/Agent; ngắt giữ dữ liệu | Đạt |
| Công bố | Ghi bất biến, không ghi đè revision cùng UUID khác nội dung, retry giữ nguyên dữ liệu, hủy trước ghi | Đạt |
| Agent/Marketplace/Editor | Bộ test hiện có về exact-pair restore, Global/Project, quét, cài/gỡ, bản nháp, metadata và HTTP GitHub mock | Đạt; HTTP mock không chứng minh GitHub trực tiếp |
| Giao diện | 39 test; giữ đối chiếu nguyên văn prototype cho màn hình ngoài đồng bộ; màn hình đồng bộ mới kiểm tra riêng, không còn Google/OAuth | Đạt |

Lệnh kiểm chứng cuối:

```sh
pnpm test
pnpm typecheck
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
python3 scripts/build-macos-release.py
```

Rust: **99 passed, 0 failed, 1 ignored** (ca bỏ qua là benchmark `bench_m1`, không phải chức năng). Giao diện: **39 passed**. Typecheck và frontend build đạt. Một lượt Rust trước đó gặp khóa thư viện ở test `m3_unverified_staging...`; chạy riêng và lượt toàn bộ tiếp theo đạt. Không sửa logic chuyển kho ngoài thay đổi tên namespace đồng bộ cần thiết.

## iCloud thật trên một Mac

- Gate A: native folder picker; NSFileCoordinator đọc/ghi; bookmark mở lại trong tiến trình khác; macOS xác nhận upload; thư mục QA được dọn. Ký ad-hoc, không CloudKit/paid entitlement.
- Harness `src-tauri/examples/verify_icloud.rs` gọi lớp production, tạo thư viện và kho QA mới, nhập Skill thật, đồng bộ, mở lại bookmark, đối chiếu UUID/hash, kiểm tra hệ điều hành upload, ngắt kết nối giữ thư viện và dọn đúng kho QA.
- Không mở hoặc nâng cấp thư viện thật của người dùng trong QA.

## Giới hạn đã chốt

Chưa có Mac thứ hai nên **chưa kiểm chứng truyền và áp dụng trên hai Mac vật lý**. Mô phỏng dùng thư mục bản sao độc lập, không coi thư mục dùng chung hoặc kết quả unit test là bằng chứng hai Mac thật. Xác nhận upload của macOS không phải xác nhận mọi thiết bị đã áp dụng.

DMG Universal ký ad-hoc, chưa notarize. Không bật billing hoặc mua gói iCloud; dung lượng dùng chung tùy tài khoản Apple. Các mốc bàn giao DMG, checksum và đóng project Google được ghi trong biên bản bàn giao cục bộ kèm installer.
