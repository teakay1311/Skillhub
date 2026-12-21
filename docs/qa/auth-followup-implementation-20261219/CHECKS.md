# Chạy lại kiểm tra đúng phạm vi

Nguồn triển khai: `/private/tmp/skillhub-github-connection-refresh`.

Frontend (từ thư mục nguồn):

```sh
npm test
npm run build
node --test services/github-oauth/worker.test.mjs
```

Backend (từ `src-tauri`), runner phải cấp QA base dưới Home. Đây chỉ là parent cho TempDir tên ngẫu nhiên, không phải Library/Agent/iCloud thật:

```sh
SKILLHUB_QA_HOME_BASE='/Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/target' cargo test --lib --locked
SKILLHUB_QA_HOME_BASE='/Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/target' cargo test --locked ic4_tilde_and_inverse_overlap_are_rejected -- --nocapture
cargo test --locked --example repair_local_data -- --test-threads=1
cargo check --locked --all-targets
cargo build --locked --lib
```

Không cần chạy cả focused ic4 lẫn full backend nếu không có vấn đề cần log riêng. Các test auth tự tách child process với credential giả; HTTP loopback và native NSFileCoordinator cần được sandbox cho phép. Không đổi HOME, không khóa Keychain người dùng và không đăng nhập tài khoản thật.

Lượt regression backend cuối dùng `-- --skip ic5_maximum_raw_package_roundtrips_with_zip_overhead` vì case 100 MiB không đổi đã đạt trong lượt đầy đủ trước đó. Cả hai log được giữ, không coi case đã skip là vừa chạy lại.

`fixture-invalid-base.log` là phép thử âm có chủ đích: QA base ngoài Home phải bị từ chối với exit 101. Các log `*-before.log`, `frontend-all.log`, `frontend-lifecycle.log` và `build-final.log` giữ lỗi trước sửa/lỗi harness để đối chiếu; kết quả bàn giao phải đọc các log cuối trong REPORT.md.
