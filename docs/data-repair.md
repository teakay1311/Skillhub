# Kiểm kê và phục hồi dữ liệu cục bộ

Công cụ kỹ thuật: `src-tauri/examples/repair_local_data.rs`. Không có command IPC hoặc màn hình mới. Không tự chạy khi mở ứng dụng, không truy cập mạng/Keychain và không tìm kho người dùng theo đường dẫn mặc định.

## 1. Kiểm kê trước

Lấy đúng đường dẫn kho đang sử dụng từ Cài đặt, sau đó đóng Skill Hub. Công cụ giữ khóa độc quyền trên thư mục kho và `staging`; nếu ứng dụng còn mở thì dừng. Không tạo lock file mới.

Chạy từ thư mục dự án, thay các đường dẫn ví dụ bằng đường dẫn cụ thể. Thư mục nhận JSON phải tồn tại và nằm ngoài kho:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --example repair_local_data --locked -- audit --root /absolute/library --out /absolute/evidence/audit.json
```

`audit` và `plan` mở SQLite trực tiếp bằng `SQLITE_OPEN_READ_ONLY` trong read transaction; không gọi `Database::open`, không chạy recovery, GC, seed hoặc sửa database. SQLite có thể quản lý sidecar WAL/SHM theo cơ chế khóa của nó; công cụ không dùng `immutable=1` để bỏ qua WAL. JSON không chứa nội dung Skill, FTS, token hoặc credential; file artifact được tạo mới với mode `0600`.

Báo cáo tách `changes` (đề xuất có thể kiểm chứng) và `review` (thiếu bằng chứng hoặc cần lựa chọn cụ thể). Không coi có tên hậu tố “bản nháp” là bằng chứng để tự đổi tên. Với gói active thiếu/hỏng/nhạy cảm, không tự xây lại FTS từ metadata chưa xác minh: phải đối chiếu CAS theo hash trước.

## 2. Chuẩn bị manifest

```sh
cargo run --manifest-path src-tauri/Cargo.toml --example repair_local_data --locked -- plan --root /absolute/library --out /absolute/evidence/plan.json
```

Nếu cần sửa một tên đã có, chỉ rõ UUID và tên mới đã duyệt. Tên phải trim, NFC và dài 1–256 ký tự:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --example repair_local_data --locked -- plan --root /absolute/library --out /absolute/evidence/plan-with-name.json --name 'SKILL_UUID=Tên đã duyệt (bản nháp)'
```

Manifest ghi workspace, định danh thư mục, fingerprint toàn bộ schema/dữ liệu logic và giá trị tên trước/sau. Fingerprint chỉ lưu hash; không xuất nội dung nhạy cảm. Không chỉnh JSON để thêm SQL hoặc tùy tiện thay danh sách sửa: `apply` dựng lại kế hoạch từ dữ liệu hiện hành và yêu cầu kết quả khớp chính xác.

Các thay đổi hỗ trợ:

| Loại | Điều kiện |
|---|---|
| Đổi tên | Có UUID/tên mới cụ thể trong `approved_names`; không suy đoán dựa vào hậu tố. |
| Sửa FTS | Đối chiếu Skill active và package CAS đã xác minh; bỏ dòng chỉ mục của UUID không active. Không sửa package gốc. |
| Dọn orphan | Unmanaged/protected, không consumer/observation; giữ lại nếu còn journal chưa kết thúc hoặc `needs_review`. Không xóa file Agent. |
| Vô hiệu cache | Cache không đủ cấu trúc/bằng chứng phiên bản 2; không sửa snapshot thành bằng chứng hợp lệ giả. |

Nếu Skill trong Thùng rác từng bị thay nội dung, cần backup đáng tin cậy xác định được UUID/hash ban đầu. Công cụ chỉ cảnh báo khi có dấu vết kiểm chứng được; **không thể chứng minh hoặc khôi phục mọi hư hại lịch sử từ database hiện tại**. Không tự phục hồi package hay hồi sinh UUID.

## 3. Áp dụng lên bản sao trước

Tạo bản sao nhất quán khi kho đã đóng, giữ cả CAS và các tài nguyên cần thiết. Chạy lại `plan` trên bản sao vì root identity/workspace/fingerprint được gắn với kho cụ thể. Chỉ dùng chế độ ghi sau khi đã xem đủ `changes` và `review`:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --example repair_local_data --locked -- apply --root /absolute/qa-library --plan /absolute/evidence/qa-plan.json --out /absolute/evidence/qa-receipt.json
```

Trước khi ghi, công cụ chụp SQLite nhất quán bằng `VACUUM INTO`, kiểm tra integrity/khóa ngoại và fingerprint snapshot. Snapshot cùng thư mục receipt có hậu tố `.before.sqlite`. File có checksum, không ghi đè artifact đã tồn tại.

Các sửa đổi nằm trong `BEGIN IMMEDIATE`; plan cũ hoặc dữ liệu thay đổi sẽ bị từ chối. Nếu thay tên thư viện, sync được pause và đánh dấu dirty; không upload hoặc tự bật lại sync. Ghi lại `needs_rescan` để quét lại sau bảo trì. Các mục `review` không được tự sửa ngầm.

Receipt được fsync **trước commit**, mang trạng thái `prepared` và chứa fingerprint trước/sau. Đây là thiết kế phục hồi khi tiến trình bị ngắt: trạng thái database thực tế được xác định bằng fingerprint, không suy ra chỉ từ chữ `prepared`.

Nếu lỗi trước commit, transaction rollback. Snapshot chẩn đoán có thể được giữ lại dù thao tác thất bại; không tự xóa bằng chứng.

## 4. Hoàn tác có điều kiện

```sh
cargo run --manifest-path src-tauri/Cargo.toml --example repair_local_data --locked -- rollback --root /absolute/qa-library --receipt /absolute/evidence/qa-receipt.json
```

Kiểm tra root identity, checksum backup và fingerprint sau sửa. Chỉ phục hồi đúng các dòng mà manifest đã thay đổi cùng trạng thái sync/meta liên quan, rồi xác minh fingerprint bằng trạng thái trước sửa.

- Nếu đã ở trạng thái trước sửa: không thay đổi thêm.
- Nếu có dữ liệu mới hoặc receipt/snapshot không khớp: từ chối, không ghi đè kho bằng backup cũ.
- Sau apply, chạy `audit` lại phải hết các thay đổi đã xử lý. Dùng lại plan cũ bị từ chối; không áp dụng lặp gây thay đổi mới.

Đợt sửa code này chỉ áp dụng lên QA. Không có thay đổi bảo trì nào được áp dụng lên kho thật.

## 5. Bổ sung R-01–R-03

Vô hiệu cache lưu cả yêu cầu quét lại theo root trong `scan_rescan_requirements_v1`. Ứng dụng không fallback về run cũ; root nào quét lại thành công thì dùng được kết quả mới của root đó. Lỗi/hủy không xóa yêu cầu còn lại; watcher là cảnh báo riêng.

Dọn orphan kiểm tra `installation_policy_v1:<physical_key>` và nguồn bảo vệ. Apply/rollback xử lý metadata cùng record; fingerprint không khớp thì từ chối. Công cụ không tự tái cấp quyền lịch sử đã mất. Bằng chứng tại [review-fixes-r01-r03.md](review-fixes-r01-r03.md).

## 6. Bổ sung F-01–F-03

Nguồn được giữ riêng theo root/entry trong `source_entries_v1:<RootIdentity>`; dọn policy hoặc đổi physical key không được làm mất tham chiếu alias. Bản cài cũ được khởi tạo metadata này từ bằng chứng cục bộ trong cùng transaction, không đọc nội dung ngoài root được cấp quyền. Nếu apply dọn orphan khởi tạo registry, rollback phục hồi cả registry về đúng fingerprint trước sửa.

`scan_rescan_requirements_v1` phân biệt `pending` (chặn dùng cache chưa hợp lệ) với `dirty_roots` (cảnh báo lỗi đọc/hủy theo root, không chặn nhập từ root độc lập đã xác minh). Lịch sử kết quả quét được dùng để khôi phục cảnh báo từng bị mất. Bằng chứng kiểm tra tại [followup-f01-f03.md](followup-f01-f03.md).

## 7. Bổ sung sau review R1–R2

Tham chiếu root đã gỡ vẫn được giữ để bảo vệ đích, nhưng không duy trì consumer đang cài. Quét lại đúng phạm vi sẽ đối soát consumer; nguồn trực tiếp hoặc lịch sử không rõ được giữ ý định phục hồi ở trạng thái unknown khi không còn quyền theo dõi.

Bảo trì cần xác minh toàn cục ghi nguyên tử `watcher_rescan_pending=1`, `needs_rescan=1` và UUID mới trong `scan_rescan_epoch_v1`. Pending/dirty theo root vẫn độc lập. Snapshot của mỗi run mới ghi tập root và epoch trước khi đọc nội dung; chỉ một run hoàn tất đủ phạm vi, cấu hình không đổi và không có epoch mới được xóa cảnh báo sticky. Dữ liệu cũ thiếu epoch vẫn được đọc; không suy đoán phục hồi nguyên nhân đã mất hết dấu vết.

Rollback phục hồi chính xác cả cờ sticky và epoch theo snapshot, kể cả khóa từng không tồn tại; có dữ liệu mới vẫn bị từ chối bằng fingerprint. Chỉ vô hiệu cache tiếp tục dùng pending theo root. Bằng chứng và giới hạn kiểm chứng tại [post-review-r1-r2.md](post-review-r1-r2.md).
