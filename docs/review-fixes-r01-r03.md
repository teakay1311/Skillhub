# Sửa R-01–R-03 — 17/12/2026

Đã triển khai ba lỗi của đợt review tiếp theo, giữ nguyên các thay đổi sẵn có. Chỉ chạy dữ liệu QA; chưa sửa kho thật, đóng gói hoặc phát hành.

## 1. Thay đổi và liên kết dữ liệu

| Mục | Điều chỉnh | Hành vi đã kiểm chứng |
|---|---|---|
| R-01 | Tách quyền gốc và nguồn bảo vệ trong `installation_policy_v1:<physical_key>`; đối soát root hoàn tất; dùng preflight chung cho tiếp quản/cập nhật/gỡ. | Full → partial giữ bảo vệ; khi alias được gỡ thật, khôi phục quyền có bằng chứng. |
| R-02 | Kiểm tra quyền hiệu lực OS bằng descriptor thư mục, `openat`/`O_NOFOLLOW` và định danh, dùng chung cho scan/cache v1/v2. | Owner/ACL/traverse bị từ chối thì không trả Markdown, mô tả, file list hoặc hash. |
| R-03 | Không fallback qua run bị vô hiệu; lưu `scan_rescan_requirements_v1` và kết quả theo Agent/root/scope/Project/path. | B quét mới vẫn nhập được khi A còn lỗi; quét hẹp không xóa yêu cầu của A. |

Không thêm IPC, DTO công khai, dependency hoặc schema migration. Metadata mới chỉ lưu cục bộ, không đưa quyền/đường dẫn máy hiện tại vào backup Thư viện hoặc cloud. Capability frontend vẫn là `scan_cache_requires_rescan`.

Những phần điều chỉnh cùng:

- Cài/tiếp quản/cập nhật ghi quyền cùng transaction. Migration inode chuyển policy cùng bản cài và consumer; lỗi ghi policy hoàn tác swap và DB.
- Xóa/đổi cấu hình Agent, gỡ root giữ ngữ cảnh nguồn. Agent chỉ có alias được bỏ cấu hình; symlink trên đĩa vẫn giữ và bảo vệ đích.
- Dọn orphan/bảo trì không bỏ quyền gốc hoặc nguồn bảo vệ còn sống. Rollback khôi phục cả metadata và kiểm tra fingerprint.
- Metadata hỏng chỉ chặn mục liên quan. Không đoán quyền đã mất từ owner/hash. Nguồn v1 thiếu entry được xác minh bằng ngữ cảnh root, không tạo policy mới hỏng.
- Watcher có cờ riêng, quét hẹp không xóa nhầm cảnh báo. Cảnh báo chung không chặn nguồn mới hợp lệ; màn hình so sánh cũng chặn nội dung bị thu hồi quyền đọc.

## 2. Bằng chứng theo lỗi

Ba test chính đều tái hiện lỗi trước sửa: [red-tests.log](qa/review-fixes-r01-r03/red-tests.log). Kết quả cuối trên source đã sửa: [rust-all.log](qa/review-fixes-r01-r03/rust-all.log).

| Nhóm | Ca kiểm chứng |
|---|---|
| Bảo vệ/quyền | Full → partial → gỡ; update bị chặn trước backup; gỡ alias thật; xóa Agent alias; migration inode giữ owner/consumer/quyền. |
| Legacy/độc lập | Không đoán quyền từ owner; thiếu bindings/v1 vẫn quét lại được; policy A hỏng chỉ chặn A, B vẫn gỡ được. |
| Quyền đọc | Mode `0044`, mất traverse, ACL macOS `everyone deny read`, thay `SKILL.md` bằng symlink; đối chiếu OS open với API cache. |
| Cache | Không fallback; lỗi/hủy không xác nhận root; A lỗi/B nhập được; root rỗng vẫn cần xác minh; scan mới không bị invalidation lịch sử chặn lại. |
| Transaction | Lỗi ghi policy khi swap hoàn tác đĩa/DB; bảo trì apply/rollback khớp fingerprint, giữ công việc mới. |

Hai kịch bản component UI kiểm tra preview/so sánh bị chặn và cảnh báo rescan không vô hiệu thao tác trên nguồn mới: [frontend.log](qa/review-fixes-r01-r03/frontend.log).

Kiểm chứng CLI/service thật trên kho QA riêng:

1. Mode `0044`: OS từ chối, API trả body/file list/mô tả rỗng, hash null: [effective-read-proof.json](qa/review-fixes-r01-r03/effective-read-proof.json).
2. CLI `plan` → `apply` vô hiệu cache hỏng: [repair-plan.json](qa/review-fixes-r01-r03/repair-plan.json), [qa-apply.log](qa/review-fixes-r01-r03/qa-apply.log).
3. Quét/tiếp quản B khi A còn pending: [adopt-b-result.json](qa/review-fixes-r01-r03/adopt-b-result.json), [linked-data-proof.json](qa/review-fixes-r01-r03/linked-data-proof.json). B có một Skill, consumer đúng owner; A không tự nhập. `integrity_check=ok`, `foreign_key_check=[]`.
4. Sau công việc mới, CLI rollback từ chối; B còn nguyên: [qa-stale-rollback.log](qa/review-fixes-r01-r03/qa-stale-rollback.log). Rollback thành công, gồm policy orphan, được kiểm tra trong suite công cụ bảo trì.

## 3. Kiểm tra cuối

| Lệnh | Kết quả |
|---|---|
| `cargo test --manifest-path src-tauri/Cargo.toml --all-targets --locked --offline` | 121 library tests đạt; 1 benchmark `bench_m1` ignore từ trước; 4 tests bảo trì đạt. |
| `pnpm test` | 43/43 đạt, gồm parity 175 scenario hiện có. |
| `pnpm typecheck` | Đạt. |
| `pnpm build` | Đạt. |
| `git diff --check` | Đạt. |

Log: [thư mục bằng chứng](qa/review-fixes-r01-r03). Vòng tổng đầu phát hiện hồi quy xóa Agent legacy; đã sửa và chạy lại. Bảng ghi kết quả cuối.

Suite hiện có tiếp tục kiểm tra nhập/replace, sensitive blocking, trash/purge/FTS, draft/tên dài, Global/Project, cài–cập nhật–gỡ, backup/restore/chuyển kho và cloud với mock. Không suy từ mock rằng dịch vụ thật đã được kiểm chứng.

## 4. Giới hạn UI

Đã build và chạy debug với `SKILL_MANAGER_DATA_DIR` trỏ kho QA, watcher tắt và root Agent nằm trong QA. CUA trả `Invalid app` cho tên tiến trình và đường dẫn executable, nên không thao tác được hai luồng native. Component và backend được báo riêng: **chưa xác nhận native E2E hoặc bản đóng gói**. Đã dừng tiến trình debug và Vite do lượt này tạo.

Không mở kho thật, sửa dữ liệu thật, đăng nhập cloud, tạo DMG hoặc phát hành. Không smoke test toàn ứng dụng.

## 5. Bàn giao/hoàn tác

[source-integrity.json](qa/review-fixes-r01-r03/source-integrity.json) so với snapshot đầu lượt, phân biệt thay đổi mới và thay đổi sẵn có; xác nhận `firepit-log.txt` không đổi. [runtime-sources.json](qa/review-fixes-r01-r03/runtime-sources.json) ghi hash source runtime dùng cho probe cuối.

Hoàn tác code chỉ bằng diff của lượt này, không reset toàn working tree. Giữ DB/metadata/CAS cùng snapshot nhất quán; không suy rằng phiên bản còn lỗi đã an toàn với đích dùng symlink. Công cụ bảo trì vẫn đòi plan mới khớp root/workspace/fingerprint; không tự chạy trên kho thật.
