<p align="center"><img src="https://raw.githubusercontent.com/teakay1311/Skillhub/v0.1.0/docs/images/app-icon.png" width="96" alt="Icon Skillhub" /></p>

# Skillhub v0.1.0

**Skill Manager** giúp quản lý thư viện Skill cho AI Agent trên macOS. Bản cài **Universal** dùng cho cả Mac Intel và Apple Silicon, yêu cầu macOS 11 trở lên.

## Cài đặt

1. Tải **Skillhub_0.1.0_universal.dmg** ở phần Assets bên dưới.
2. Mở DMG, kéo **Skill Manager** vào **Applications**.
3. Mở ứng dụng từ Applications.

Bản này ký ad-hoc, chưa được Apple notarize. Nếu macOS chặn mở, sau khi đã thử mở ứng dụng, vào **Cài đặt hệ thống → Quyền riêng tư & Bảo mật → Vẫn mở**. Xem [hướng dẫn Apple](https://support.apple.com/102445).

Tệp **SHA256SUMS** giúp kiểm tra tính toàn vẹn bản tải về.

## Tính năng

- Quản lý, tìm kiếm, phân nhóm và chỉnh sửa Skill.
- Quét Skill, quản lý Agent và cài/gỡ các vị trí Global/Project.
- Duyệt Marketplace, nhập/xuất ZIP, sao lưu và khôi phục thư viện.
- Xem trước thao tác, kiểm tra nội dung nhạy cảm và giữ an toàn cho vị trí chỉ đọc.

DMG này chưa kèm cấu hình Google OAuth; đồng bộ Drive cần cấu hình riêng khi build từ mã nguồn. Các chức năng cục bộ hoạt động độc lập.

## Giao diện

Ảnh ứng dụng thật với dữ liệu mẫu QA.

![Thư viện Skill](https://raw.githubusercontent.com/teakay1311/Skillhub/v0.1.0/docs/images/library.png)

![AI Agent và kết quả quét](https://raw.githubusercontent.com/teakay1311/Skillhub/v0.1.0/docs/images/agents.png)

Mã nguồn phát hành theo **Apache 2.0**. Xem [README](https://github.com/teakay1311/Skillhub#readme) để biết thêm cách dùng và chạy từ nguồn.
