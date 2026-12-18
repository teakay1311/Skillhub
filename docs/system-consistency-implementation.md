# Triển khai sửa tính nhất quán hệ thống

Nhánh `codex/system-consistency`, dựa trên `3af38ab` (v0.1.4). Thay đổi đang ở worktree, chưa commit/merge/push hoặc phát hành DMG.

## Phạm vi đã hoàn thành

1. **Reader và độ trễ:** `app_read_state` chạy trong worker giữ dataset guard/generation riêng, dùng kết nối SQLite chỉ đọc và một WAL snapshot. Có đọc theo section, gộp yêu cầu readback để full snapshot không bị request catalog làm mất dữ liệu Library, và chặn phản hồi cũ. Summary bỏ Markdown/file list của scan/catalog; nội dung chi tiết được nạp khi mở hoặc trước tải. Tìm toàn văn catalog ở backend. Binding filesystem được kiểm tra một lần mỗi projection; memo chỉ tái sử dụng kiểm chứng cấu trúc nội dung, không tái sử dụng quyền filesystem. Library và kết quả scan dựng theo từng nhóm hàng, giữ chọn trên toàn bộ kết quả lọc.
2. **Agent:** tách ứng dụng/CLI đã phát hiện, root đọc được và khả năng cài đặt. Thư mục tùy chỉnh vẫn quét/cài được khi chưa tìm thấy app. Inventory đọc bundle metadata ở `/Applications`, `~/Applications`, chỉ probe CLI đã biết; ứng dụng chưa biết là ứng viên để cấu hình. Mapping app–Agent lưu theo UUID, không phụ thuộc tên hiển thị và không đồng bộ đường dẫn ứng dụng lên cloud. Hermes có adapter categorized; chỉ bổ sung các direct-parent root hợp lệ, không theo symlink thư mục hay đi xuống dưới một package. Cache 60 giây; quét thủ công bỏ cache. Watcher giữ root cha, tránh đăng ký trùng các root con.
3. **Nguồn liên kết:** preview chỉ rõ một đích vật lý, từng entry/Agent và hash cũ/mới. `source_entry_id` ổn định từ root identity/entry; `plan_id` ràng buộc workspace, generation, root, inode/readlink, hash, owner, revision và consumers. Nhập vào Library trước, giữ UUID/nhóm/tên khi nội dung khớp. Cập nhật đích qua backup + stage + atomic swap hiện có, kiểm tra revision trong transaction, di chuyển physical key/policy/registry/observations/cache cùng nhau. Nội dung scan cũ bị chặn đến lần xác minh lại. Quyền ghi mặc định của nguồn liên kết/hệ thống vẫn được bảo vệ; thao tác mới chỉ cấp ngoại lệ cho đúng operation đã xác nhận. Nguồn nhạy cảm/không hợp lệ vẫn bị chặn.
4. **Gỡ alias và phục hồi:** chỉ rename rồi `remove_file` đúng symlink đã chọn; không xóa đích thật. Chặn nếu Agent khác mất đường dẫn duy nhất, báo đúng khi Agent được chọn còn route khác. Journal `unlink_alias_v1` ràng buộc workspace và inode/readlink; chạy lại chỉ phục hồi/cleanup đúng entry, giữ trường hợp thay đổi ngoài dự kiến ở `needs_review`. Chặn chuyển/khôi phục kho khi journal alias chưa giải quyết.
5. **Marketplace:** giữ bốn nguồn mặc định; cờ `live_index_complete` tách khỏi snapshot. Cùng commit vẫn lập lại cây nếu snapshot chưa có live coverage. Mọi candidate `SKILL.md` được phân loại hợp lệ/review/blocked, không bỏ chỉ vì không đủ điều kiện phân phối trong snapshot. Không sửa snapshot, notices hay giấy phép. Khám phá repository công khai không đăng nhập: 10 repo/trang, xác minh tối đa 3 repo/lượt, 60 giây/lượt, tiếp tục từ tiến độ đã lưu; không tự thêm nguồn/cài Skill. Dùng cùng phép tính trạng thái backend và commit cố định. Response HTTP và body có giới hạn/retry; tối đa 4 HTTP, 2 API, nền 2 HTTP/1 API và 2 repo index. Hai Markdown được tải song song. Cache phiên chia tối đa 32 MiB, query tối đa 20 trang/15 phút, Markdown/cây pin commit 24 giờ; cây truncated có tiến độ subtree. Có deadline cooldown dùng chung và timer thử lại khi đến hạn, không gửi HTTP sớm.

Lấy commit dùng media type SHA gọn thay vì tải cả diff JSON; đã kiểm chứng phản hồi 40 byte và đối chiếu [tài liệu GitHub](https://docs.github.com/en/rest/commits/commits). Không thêm OAuth, token, provider hay tính năng ngoài phạm vi này.

## Bằng chứng kiểm chứng

Kết quả có cấu trúc: [verification/system-consistency-20261217.json](verification/system-consistency-20261217.json). Log đầy đủ tại `/private/tmp/skillhub-system-consistency-20261217`.

| Luồng | Bằng chứng | Kết quả |
|---|---|---|
| Frontend, state bridge, parity, discovery, quyền quét/cài | `frontend-final-verified.log`, `typecheck-final-verified.log`, `build-final-verified.log` | 61 test, typecheck, production build đạt |
| Rust và phần liên quan | `rust-final-journal.log` | 195 library test + 5 tool test đạt; benchmark/network ignored được chạy riêng |
| Gói 100 MiB / folder sync | `rust-full.log` | Test gói tối đa đã qua ở lượt đầy đủ đầu; không lặp test nặng không đổi |
| Reader 429 Skill / 448 đích / 2.109 binding | `reader-release-acceptance.log` | Summary 1.823.735 byte; 5 lượt ấm p95 207,3 ms, đạt ngưỡng 250 ms / 3 MiB |
| Native macOS, dữ liệu QA riêng | `native-verification.json` | Cold từ Rust `run()` 3.521 ms; input p95 69 ms/17 mẫu; navigation tối đa 47 ms/2 mẫu |
| Save Library → update một đích → unlink một alias | `native-before.json`, `native-verification.json` | Backup khớp nội dung cũ; alias 317→316, bốn Agent khác vẫn 448; đích, alias khác và bản sao độc lập còn nguyên; hai journal completed |
| Toàn vẹn liên kết dữ liệu | Các fixture source/update/recovery + native SQLite | `integrity_check=ok`, 0 vi phạm FK |
| Snapshot thiếu nhưng cùng SHA | `system_consistency_all_candidates_replace_filtered_snapshot_at_same_commit` | 131→566 mục, tải đúng 435 mục thiếu; không tạo Library skill hay cài Agent |
| GitHub thật, không đăng nhập | `live-discovery-final.log`, `live-summary.json` | Anthropic live 20 mục; khám phá 28 Skill ở hai commit, gồm repo ngoài bốn nguồn; hết budget thì paused, không báo complete |
| HTTP/API/body/cooldown | Các test `github_runtime`, fixture catalog, `tree-resume-verified.log` | Giới hạn đồng thời, metadata cap, retry body bị ngắt, resume subtree sau 503 không tải lại root đã xác minh, source revision và cache race đạt |

Có thể chạy lại các kiểm chứng có mục tiêu:

```sh
pnpm test
pnpm typecheck
pnpm build
cargo test --all-targets --locked --offline --manifest-path src-tauri/Cargo.toml -- --test-threads=1 --skip ic5_maximum_raw_package_roundtrips_with_zip_overhead
cargo test --release --lib --locked --offline --manifest-path src-tauri/Cargo.toml warm_reader_429_skills_448_targets_2109_bindings -- --ignored --nocapture --test-threads=1
```

`examples/verify_system_consistency.rs` chỉ chấp nhận thư mục QA riêng để tạo fixture hoặc kiểm tra online. App QA dùng bundle ID riêng và bắt buộc có `SKILL_MANAGER_DATA_DIR` trỏ đúng thư mục QA canonical; thiếu biến môi trường sẽ dừng trước khi mở DB. Đo UI chỉ bật trong build có `VITE_SKILLHUB_QA=1`, không có overlay trong build thông thường.

## Giới hạn và sự cố QA đã xử lý

- Chưa chứng nhận được **cả bốn nguồn thật hoàn tất trong một lượt**: `live-full-catalog.log` ghi HTTP 429 từ `raw.githubusercontent.com` ở nguồn OpenAI. Cache/cooldown được giữ; cờ complete của nguồn chưa hoàn tất vẫn false. Không lách quota, không tự thêm đăng nhập. Kiểm thử local đã xác nhận đầy đủ trường hợp 131→566 và live request đã xác nhận nguồn/khám phá thật.
- Đây là một phiên native có mục tiêu trên macOS; số đo input có 17 mẫu, navigation chỉ 2 mẫu, cold 1 mẫu. Không suy rộng thành benchmark mọi máy hay thời gian OS launch; transport được kiểm tra lại bằng probe backend thật sau khi native phát hiện lỗi body retry.
- Khi kết thúc phiên native, công cụ UI tự khởi động lại app QA sau `Cmd+Q` và làm mất launch environment. App đã mở thư viện mặc định và thêm hai metadata khởi tạo. Tiến trình được dừng; đã sao lưu, hoàn tác đúng hàng Hermes mới và marker `system_consistency_v1`. Đối chiếu baseline trước triển khai xác nhận Agent, số Skill theo trạng thái, physical theo role/presence, scan runs, logs, repo config/count/commit và metadata catalog khớp. Còn 29 Skill / 4 Agent, integrity/FK đạt. Chi tiết riêng tại `qa-relaunch-compensation.json`, `actual-library-baseline-verification.json`; bản sao DB chỉ lưu cục bộ, quyền 0600, không đưa vào repository. Chốt QA và regression mới ngăn fallback này tái diễn.

## Cổng bàn giao và rollback

- `main` vẫn sạch ở `3af38ab`; chưa commit, merge, push, đổi phiên bản, xóa installer hoặc phát hành release.
- Schema DB/backup hiện có được giữ; thay đổi metadata được version hóa trong `app_meta`, không tự cấp quyền từ việc quét hay di trú. Quyền nguồn liên kết và đường dẫn ứng dụng là dữ liệu cục bộ.
- Không chạy binary cũ hoặc phục hồi riêng DB khi còn journal `unlink_alias_v1` pending/needs_review. Giữ nguyên staged entry và backup để xử lý recovery của cả filesystem lẫn DB; không xóa tệp không xác minh được để che lỗi.
