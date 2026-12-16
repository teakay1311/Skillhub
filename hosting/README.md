# Trang công khai Skillhub

Trang giới thiệu và chính sách quyền riêng tư phục vụ ứng dụng macOS. Đây không phải bản web của ứng dụng. Nội dung tĩnh, không dùng JavaScript, SDK Firebase, Analytics, biểu mẫu, cơ sở dữ liệu hoặc Cloud Functions.

- Project và site: `skillhub-desktop-1311`.
- Trang chủ: https://skillhub-desktop-1311.web.app/
- Quyền riêng tư: https://skillhub-desktop-1311.web.app/privacy.html
- Nội dung chính sách được duy trì trong `public/privacy.html`.
- Chỉ `hosting/public` được tải lên. DMG vẫn được phân phối qua GitHub Releases.

## Chi phí

Project dùng Firebase Spark, không liên kết tài khoản billing. Cloud Billing API xác nhận `billingEnabled=false`, `billingAccountName=""` sau khi bật Firebase. Không nâng lên Blaze hoặc liên kết billing.

Theo [tài liệu Firebase Hosting](https://firebase.google.com/docs/hosting/usage-quotas-pricing), Spark có 10 GB lưu trữ và 10 GB truyền tải mỗi tháng. Hết hạn mức sẽ chặn triển khai hoặc tạm dừng website, không tự tính phí vượt hạn mức. Việc nâng gói hoặc liên kết billing sau này sẽ thay đổi điều kiện này.

## Triển khai

```sh
firebase deploy --only hosting --project skillhub-desktop-1311 --config firebase.json
```

Chạy lệnh từ thư mục gốc dự án. Cấu hình khóa đúng site; không có deploy hook, rewrite tới backend hoặc cấu hình cho project khác.

## Google Auth Platform

Website đã được công bố không đồng nghĩa OAuth đã được Google xác minh. Sau khi chủ dự án lưu cấu hình ngày 16/12/2026, đã đọc lại Console xác nhận **In production / External** và đủ 4 quyền không nhạy cảm. Verification Center xác nhận các quyền này không cần xác minh quyền nhạy cảm/hạn chế. Ảnh **View issues** của chủ dự án xác nhận website trang chủ **is not registered to you**. Cần xác minh quyền sở hữu URL trong Search Console; Google yêu cầu chờ 24 giờ sau khi xác minh trước khi gửi lại Branding. Công cụ giao diện hiện có đọc được Console nhưng không cung cấp thao tác nhấn/lưu cho các trường web này. Chưa ghi nhận Google duyệt xác minh thương hiệu.

Giá trị để nhập ở Branding:

| Trường | Giá trị |
| --- | --- |
| App name | `Skillhub` |
| User support email / Developer contact | `teakay1311@gmail.com` |
| Application home page | `https://skillhub-desktop-1311.web.app/` |
| Application privacy policy | `https://skillhub-desktop-1311.web.app/privacy.html` |
| Authorized domain | `skillhub-desktop-1311.web.app` |

Giữ Desktop OAuth Client ID hiện có. Chỉ khai báo quyền `openid`, `email`, `profile`, `https://www.googleapis.com/auth/drive.appdata`. Sau khi lưu Branding, ở Audience chọn **Publish app**, xác nhận và đọc lại trạng thái **In production**. Không tự ghi nhận thành công trước bước đọc lại.

Google quyết định điều kiện xác minh thương hiệu và quyền sở hữu tên miền; địa chỉ miễn phí không bảo đảm được duyệt xác minh. Nếu Google yêu cầu xác minh URL-prefix, dùng Google Search Console với đúng URL HTTPS gốc của site và tài khoản chủ project; giữ tệp/tag xác minh trên site sau khi xác minh. Nếu Google từ chối tên miền hosting chung hoặc yêu cầu xác minh DNS, ghi nhận giới hạn đó và không tự mua tên miền hay nâng gói. Không thêm Analytics chỉ để xác minh.

Nguồn: [Audience và Production](https://support.google.com/cloud/answer/15549945?hl=en), [xác minh thương hiệu](https://developers.google.com/identity/protocols/oauth2/production-readiness/brand-verification), [Search Console](https://support.google.com/webmasters/answer/9008080?hl=en).
