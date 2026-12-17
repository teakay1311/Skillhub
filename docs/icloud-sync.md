# Đồng bộ qua thư mục iCloud Drive

Skillhub v0.1.3 dùng thư mục iCloud của chính bạn. Không dùng CloudKit, máy chủ riêng hoặc tài khoản trong ứng dụng.

## Thiết lập trên Mac đầu tiên

1. Bật iCloud Drive trong Cài đặt hệ thống và đăng nhập Apple Account của bạn.
2. Trong Skillhub, chọn **Kết nối → Tạo kho đồng bộ mới**, chọn thư mục cha trong iCloud Drive. Ứng dụng tạo thư mục `Skillhub-<UUID>` riêng, không dùng toàn bộ iCloud Drive làm kho.
3. Xác nhận **Bắt đầu đồng bộ** để lưu thư viện hiện tại. Giữ thư mục tải về trên máy nếu Finder có lựa chọn **Keep Downloaded**.

## Mac tiếp theo, cùng Apple Account

1. Chờ thư mục kho tải đủ trong Finder; mở Skillhub và chọn **Kết nối kho hiện có**.
2. Chọn đúng thư mục `Skillhub-<UUID>`, không tạo kho mới.
3. Chọn **Hợp nhất** để giữ dữ liệu hai bên, hoặc **Tải từ kho, thay thế thư viện trên máy**. Trước khi thay thế, Skillhub tạo một ZIP toàn thư viện bằng chức năng sao lưu hiện có. Không chọn ZIP vài Skill để thay thế toàn thư viện.

Skill từ máy khác được đưa vào thư viện, **không tự cài vào Agent**. Xem trước hồ sơ thiết bị và ánh xạ Project/Agent trên Mac mới trước khi khôi phục cài đặt. Đường dẫn Agent và SQLite luôn ở từng máy.

## Trạng thái và phục hồi

- **Đã ghi phiên bản cục bộ**: phiên bản đã vào thư mục trên Mac; chưa khẳng định iCloud đã tải lên.
- **Đang chờ iCloud**: tệp thiếu/chưa tải xong hoặc hệ điều hành chưa xác nhận tải lên. Dữ liệu cục bộ được giữ; thử lại khi mạng và dung lượng sẵn sàng.
- **macOS xác nhận tải lên**: hệ điều hành báo các tệp hiện có đã upload. Đây không phải xác nhận Mac khác đã nhận và áp dụng.
- Tạm dừng/ngắt kết nối không xóa thư viện hoặc thư mục iCloud. Chọn lại thư mục khi quyền hoặc bookmark đã cũ.
- Khi kho được đặt lại, máy cũ tạm dừng và yêu cầu xác nhận cách đồng bộ; không tự công bố lại dữ liệu cũ.

Không chỉnh sửa `store.json`, `resets` và `epochs` bằng tay. Không đặt kho đồng bộ bên trong thư viện, Project hoặc thư mục Skill của Agent. Không dùng cùng thư mục kho cho các tài khoản iCloud khác nhau.

## Dữ liệu cũ và giới hạn

SQLite v1 được nâng lên v2 sau khi đã có bản phục hồi **toàn thư mục** `Skillhub-pre-icloud-<UUID>` cạnh thư viện. UUID Skill/nhóm, package hash, bản nháp, cài đặt và quan hệ dữ liệu được giữ. Metadata đồng bộ của phiên bản cũ được lưu trong bản phục hồi; không thực thi lại nhật ký của nhà cung cấp cũ. ZIP sao lưu giữ định dạng v1.

Nếu cần quay lại bản cũ: đóng mọi phiên Skillhub, giữ riêng thư viện v2, dùng toàn bộ thư mục phục hồi v1. Không mở bản cũ trực tiếp trên thư viện v2. Không xóa bản phục hồi trước khi đã đối chiếu dữ liệu.

Ứng dụng không mua hoặc tự nâng cấp iCloud+. Apple cung cấp [5 GB iCloud miễn phí dùng chung](https://support.apple.com/en-la/108922); khi hết dung lượng, cần dọn dữ liệu của bạn hoặc tạm dừng đồng bộ. Xem [trạng thái tệp trong Finder](https://support.apple.com/en-gb/guide/mac-help/mchlc994344b/mac). Không có bảo đảm dung lượng iCloud miễn phí còn đủ cho mọi thư viện.

Kiểm chứng gồm một Mac iCloud thật và hai thiết bị mô phỏng bằng thư viện/thư mục độc lập. Chưa kiểm chứng truyền dữ liệu giữa hai Mac vật lý.
