<p align="center">
  <img src="docs/images/app-icon.png" width="96" height="96" alt="Biểu tượng Skillhub" />
</p>

<h1 align="center">Skillhub</h1>
<p align="center">Quản lý thư viện Skill cho các AI Agent trên macOS.</p>

<p align="center">
  <a href="https://github.com/teakay1311/Skillhub/releases/latest">Tải bản cài đặt</a> ·
  <a href="LICENSE">Apache 2.0</a>
</p>

Ứng dụng hiển thị tên **Skill Manager**. Bản DMG Universal hỗ trợ cả Mac Intel và Apple Silicon.

## Cài đặt

1. Mở [Releases](https://github.com/teakay1311/Skillhub/releases/latest), tải `Skillhub_0.1.7_universal.dmg`.
2. Mở DMG, kéo **Skill Manager** vào **Applications**.
3. Mở ứng dụng từ Applications. Yêu cầu **macOS 11 trở lên**.

Bản phát hành được ký ad-hoc và chưa được Apple notarize. Nếu macOS chặn mở, vào **Cài đặt hệ thống → Quyền riêng tư & Bảo mật → Vẫn mở** sau khi đã thử mở ứng dụng. Xem [hướng dẫn của Apple](https://support.apple.com/102445). Không cần tắt Gatekeeper.

Có thể đối chiếu tệp tải về với `SHA256SUMS` trong cùng Release bằng lệnh:

```sh
shasum -a 256 Skillhub_0.1.7_universal.dmg
```

## Tính năng

- **Thư viện Skill:** tìm kiếm, phân nhóm, chỉnh sửa `SKILL.md` và quản lý thùng rác.
- **AI Agent:** quản lý đường dẫn Global/Project, quét Skill có sẵn, cài/gỡ và tiếp quản các vị trí phù hợp.
- **Marketplace:** duyệt danh mục, khám phá repository và nhập Skill từ GitHub; hỗ trợ kết nối GitHub tùy chọn để dùng hạn mức của tài khoản.
- **Dữ liệu:** nhập/xuất ZIP, sao lưu và khôi phục thư viện.
- **An toàn khi thao tác:** xem trước thay đổi, kiểm tra nội dung nhạy cảm và bảo vệ vị trí chỉ đọc.

**v0.1.3 đồng bộ qua thư mục iCloud Drive**, không cần máy chủ riêng hoặc tài khoản ứng dụng. Mỗi Mac giữ SQLite và thư viện làm việc riêng; chỉ gói Skill và phiên bản đồng bộ nằm trong thư mục iCloud. Xem [hướng dẫn iCloud](docs/icloud-sync.md) và [chính sách quyền riêng tư](docs/privacy.md).

Bản mới nhất giữ danh mục từ bốn nguồn GitHub và bổ sung khám phá repository công khai không cần đăng nhập, quản lý nguồn Skill liên kết có xác nhận và phát hiện ứng dụng Agent bằng metadata. Dữ liệu danh sách được nạp nhẹ hơn; các luồng Thư viện, iCloud và cài đặt hiện có được giữ. Xem [ghi chú phát hành](docs/releases-v0.1.7.md).

## Giao diện

Ảnh chụp từ ứng dụng thật với dữ liệu mẫu trong thư viện QA riêng.

### Thư viện

![Thư viện Skill](docs/images/library.png)

### AI Agent và kết quả quét

![AI Agent và kết quả quét Skill](docs/images/agents.png)

## Chạy từ mã nguồn

Cần Node.js, pnpm, Rust và Xcode Command Line Tools trên macOS.

```sh
git clone https://github.com/teakay1311/Skillhub.git
cd Skillhub
pnpm install --frozen-lockfile
pnpm tauri dev
```

Build DMG Universal:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
APPLE_SIGNING_IDENTITY=- pnpm tauri build --target universal-apple-darwin --bundles dmg -- --locked
```

Build bằng script có sẵn, không cần JSON hoặc khóa dịch vụ:

```sh
python3 scripts/build-macos-release.py
```

Kiểm tra mã nguồn:

```sh
pnpm test
pnpm typecheck
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
```

## Giấy phép

Mã nguồn được phát hành theo [Apache License 2.0](LICENSE). Giữ nguyên các thông báo bản quyền và giấy phép đi kèm khi phân phối lại.
