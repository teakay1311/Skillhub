# Native QA — quan sát thực tế bằng CUA

App: `Skillhub Audit QA`; identifier `com.skillhub.system-consistency.qa`.
DB: `/private/tmp/Skillhub-QA-system-antigravity-20261218/library/skill_manager.db`.
Watcher tắt; tất cả global Agent root của DB QA trỏ vào thư mục QA. Không dùng iCloud thật.

1. Cài đặt hiển thị đúng thư mục QA và checkbox Theo dõi thư mục = 0.
2. Chưa kết nối → Cài đặt → Bản sao xung đột → Quay lại: quay về Cài đặt; không mở cloudData.
3. Kết nối → Escape: đóng hộp thoại và quay về trang Cài đặt.
4. Marketplace có danh mục sẵn (643 mục trong snapshot QA), vẫn duyệt được khi đang kiểm tra GitHub.
5. Nhập URL `https://github.com/skillhub-antigravity-qa-missing/skillhub-qa-404` → Xem trước: backend trả thông báo không tìm thấy repository; text field vẫn chứa nguyên URL.
6. Escape đóng modal URL; Cmd+Q đóng app QA. CUA xác nhận `App quit` sau lệnh thoát chủ động.

Trích AX sau lỗi URL:
```
text field URL repository hoặc thư mục Skill,
Value: https://github.com/skillhub-antigravity-qa-missing/skillhub-qa-404
text Không tìm thấy repository hoặc thư mục Skill trên GitHub (chỉ hỗ trợ repository công khai).
button Hủy
button Xem trước
```

Đây là kiểm chứng UI trong một phiên native ngắn. Race callback chậm, symlink, migration, sync hai replica và lỗi SQL được kiểm chứng bằng test cô lập. Không coi thao tác Escape đơn giản trên native là bằng chứng riêng cho race picker; race đó có regression AppProvider với promise chậm.
