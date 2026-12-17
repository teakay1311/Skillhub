# Kiểm chứng phát hành v0.1.3 — 17/12/2026

## Phạm vi

Gộp `fix/google-oauth` tại `a74a25b` và `codex/icloud-folder-sync` tại `a8494bd`, bao gồm toàn bộ 15 file sửa/test chưa commit của nhánh iCloud. Không thêm tính năng ngoài hai nhóm thay đổi đã được chấp thuận.

Các conflict được đối chiếu theo hợp đồng nguồn quét đã review: giữ source registry/cache/policy và cờ `allow_sensitive=true` bị từ chối theo từng item; đồng thời giữ kiểm tra overlap và storage schema mới của folder sync. Công cụ bảo trì được cập nhật sang schema 2 và bảng sync_stores. Hai bộ regression đều được giữ.

## Bằng chứng

Log thực thi của lần phát hành được lưu ở `/private/tmp/skillhub-release-v0.1.3-20261217`. Kết quả kiểm tra cuối và gói Universal sẽ được ghi nhận trước phát hành.

Không sửa thư viện thật. Bộ test dùng thư mục tạm/replica cô lập. Kiểm tra packaged app sẽ dùng `SKILL_MANAGER_DATA_DIR` riêng; không kết nối kho iCloud người dùng. Chưa có phép thử đồng bộ hai Mac vật lý trong đợt phát hành này.
