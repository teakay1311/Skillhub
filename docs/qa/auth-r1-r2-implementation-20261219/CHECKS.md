# Chạy lại kiểm chứng R1/R2

Source: `/private/tmp/skillhub-github-connection-refresh`.

Từ thư mục source:

```sh
npm test
npm run build
git --no-pager diff --check
```

Từ `src-tauri`:

```sh
SKILLHUB_AUTH_FOLLOWUP_EVIDENCE=/private/tmp/skillhub-auth-r1-r2-implementation-20261219 cargo test --locked --lib github_auth -- --nocapture
cargo test --locked --lib github_runtime -- --nocapture
cargo check --locked --all-targets
```

Native TCP cần được môi trường sandbox cho phép. Các test auth tự tách child process với credential giả; không đặt SKILLHUB_AUTH_QA_CHILD cho một lần chạy ứng dụng thật. Không cần đăng nhập, mở/khóa Keychain hoặc cấp đường dẫn dữ liệu thật.

Hai lệnh tạo log đỏ trước sửa là `npm test -- tests/github-followup.test.tsx -t 'R2 readback reconciles'` và `cargo test --locked --lib followup_review_probe -- --nocapture`, sau khi đưa probe vào source nhưng trước patch sản phẩm. Không chạy chúng trên bản mới rồi kỳ vọng đỏ.

Không cần lặp full backend/100 MiB/maintenance hoặc smoke UI để xác nhận các thay đổi này, trừ khi có chỉnh sửa/failure mới chứng minh cần mở rộng kiểm tra. Giữ output lỗi cũ để truy xuất; dùng các log `*-verified.log`, `frontend-all.log` và summary cho kết quả cuối.
