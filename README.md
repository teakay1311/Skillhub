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

1. Mở [Releases](https://github.com/teakay1311/Skillhub/releases/latest), tải `Skillhub_0.1.0_universal.dmg`.
2. Mở DMG, kéo **Skill Manager** vào **Applications**.
3. Mở ứng dụng từ Applications. Yêu cầu **macOS 11 trở lên**.

Bản phát hành được ký ad-hoc và chưa được Apple notarize. Nếu macOS chặn mở, vào **Cài đặt hệ thống → Quyền riêng tư & Bảo mật → Vẫn mở** sau khi đã thử mở ứng dụng. Xem [hướng dẫn của Apple](https://support.apple.com/102445). Không cần tắt Gatekeeper.

Có thể đối chiếu tệp tải về với `SHA256SUMS` trong cùng Release bằng lệnh:

```sh
shasum -a 256 Skillhub_0.1.0_universal.dmg
```

## Tính năng

- **Thư viện Skill:** tìm kiếm, phân nhóm, chỉnh sửa `SKILL.md` và quản lý thùng rác.
- **AI Agent:** quản lý đường dẫn Global/Project, quét Skill có sẵn, cài/gỡ và tiếp quản các vị trí phù hợp.
- **Marketplace:** duyệt danh mục và nhập Skill từ GitHub.
- **Dữ liệu:** nhập/xuất ZIP, sao lưu và khôi phục thư viện.
- **An toàn khi thao tác:** xem trước thay đổi, kiểm tra nội dung nhạy cảm và bảo vệ vị trí chỉ đọc.

Mã nguồn v0.1.1 có cấu hình đăng nhập Google cho bản phân phối chính thức. **DMG v0.1.0 trên GitHub Releases chưa có cấu hình này**. Khi dùng bản v0.1.1 được đóng gói chính thức, người dùng không phải nhập Client ID hoặc thiết lập biến môi trường. Các chức năng quản lý Skill cục bộ dùng được độc lập. Xem [cấu hình OAuth](docs/google-oauth.md) và [chính sách quyền riêng tư](https://skillhub-desktop-1311.web.app/privacy.html).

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

Để build bản phân phối chính thức có đầy đủ Google OAuth Desktop, dùng JSON Desktop client của project Skillhub đã tải từ Google Console:

```sh
python3 scripts/build-macos-release.py /duong/dan/client.json
```

Script kiểm tra đúng Client ID/project và truyền cấu hình bằng môi trường tiến trình build. Giữ JSON ngoài kho mã nguồn; không commit file này hoặc token người dùng. Client secret của Desktop client được đóng gói trong binary để Google chấp nhận token exchange/refresh; nó không phải cơ chế giữ bí mật trên thiết bị người dùng. Các bản fork cần dùng cấu hình OAuth riêng. Xem [chi tiết cấu hình](docs/google-oauth.md).

Kiểm tra mã nguồn:

```sh
pnpm test
pnpm typecheck
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
```

## Giấy phép

Mã nguồn được phát hành theo [Apache License 2.0](LICENSE). Giữ nguyên các thông báo bản quyền và giấy phép đi kèm khi phân phối lại.
