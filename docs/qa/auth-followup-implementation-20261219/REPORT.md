# Triển khai sửa GitHub Connection sau kiểm tra Antigravity

**Đã triển khai phạm vi NEW-01, NOTE-01, NOTE-02 tối thiểu, NOTE-03 và TEST-01 theo kế hoạch được duyệt.** Kiểm thử ở các tầng dưới đây đạt; giới hạn SESSION chờ Keychain được giữ và ghi đúng là giới hạn đã chấp nhận.

## Nguồn và ranh giới

- Code tại `/private/tmp/skillhub-github-connection-refresh`, nhánh `codex/github-connection-refresh`; HEAD nền `18e2f1e69872782c64e7d5273247141184971b03`. Chưa commit/merge/build DMG/push/release hoặc thay ứng dụng đang cài.
- Phê duyệt: “Duyệt phương án tối thiểu và triển khai kế hoạch”, gồm giới hạn Keychain. Kế hoạch [Ổn định kết nối GitHub và kiểm thử Skill Hub](https://chatgpt.com/space/page_f03924d66f348191a9ee821f5865e1d5); bản nội dung đã được đọc ở lượt lập kế hoạch nằm trong `approved-plan.md`.
- Kết nối Pages ở lượt triển khai trả `page_read_forbidden` khi đọc Page/bình luận. Không thể đối chiếu các chỉnh sửa hoặc bình luận mới trên Page và chưa cập nhật trạng thái Page. Triển khai dựa bản đã duyệt trong hội thoại; không tạo Page thay thế hoặc thay đổi quyền chia sẻ.
- Snapshot trước sửa có 350 file, lưu manifest/tar/hash. Vòng này thay đúng 11 file gồm source và regression; không xóa file. Các sửa OAuth/R1/R2 trước đó và các file ngoài phạm vi được giữ theo manifest. Xem `baseline.json`, `change-scope.json`, `source-integrity.json` và `implementation.patch`.

## Hành vi sau sửa

| Mục | Đã làm | Bằng chứng |
|---|---|---|
| NEW-01 | AppContext là owner status GitHub theo thiết bị. UI giữ Hủy qua remount, phân biệt nhãn connect/disconnect/cancel. Status read coalesce, loại response bị event vượt qua, không áp payload cùng generation trực tiếp. Bootstrap dùng canonical auth trước khi bridge tính derived state. | `src/state/AppContext.tsx:428`, `GitHubConnectionSettings.tsx`; `frontend-verified.log` |
| Cancel đi kèm | UI await/catch/readback; không khẳng định đã hủy khi IPC lỗi. Sau ack Hủy vẫn chờ invocation login cũ kết thúc trước khi cho login mới. Cancel lỗi giữ intent cũ để thử hủy lại. | GH-03/GH-06 trong `tests/github-followup.test.tsx`; `cancel-finalization-before.log` → `cancel-finalization-after.log`, sau đó suite cuối |
| NOTE-01 | Native cancel rỗng là no-op giữ generation/status/lease. Cancel thật take đúng một operation, notify và publish sau khi thả SESSION lock. Disconnect/401 fencing được giữ. | `github_auth.rs:227`; `cancel-before.log` → `cancel-after.log`, `backend-final.log` |
| NOTE-02 | Save nhận policy interactive; login chủ động true, refresh nền false. Critical section lưu/preference/install chạy trên blocking worker. Rotation và login sở hữu lifetime/serializer cho tới khi commit/cleanup kết thúc. Generation login được ghim trước khi task được lập lịch để logout đến sau vẫn fence. | `github_credentials.rs:58`, `github_auth.rs:410,495`; `backend-final.log`, `AUTH_QA`, `KC_QA` |
| TEST-01 | Fixture dùng QA parent dưới Home do runner cấp, canonicalize/validate trước tạo dữ liệu; không đổi HOME/cwd. TempDir tự dọn. Base sai bị từ chối bằng thông báo setup rõ. | `fix_regressions.rs:271`; `fixture-before.log`, `fixture-after-native-permissions.log`, `fixture-invalid-base.log`, `qa-boundary-proof.json` |
| NOTE-03 | Giữ regression rotation/401/queued logout, sửa comment disposable thành mô tả regression; adapter/fake-store hooks vẫn cfg(test). Không xóa docs/probe/backup. | Non-test library build + symbol inspection trong `qa-boundary-proof.json` |

Native publish connecting dùng callback/event sẵn có; cancel/terminal đi về cùng coordinator. Status-only update không tự xóa discovery hoặc gọi lại catalog. Auth generation/identity đổi thật mới invalidation theo cơ chế hiện có; catalog vẫn giữ workspace fence riêng.

## Kiểm chứng kết quả

| Kiểm tra | Kết quả cuối | Log |
|---|---|---|
| Frontend, gồm editor/discard R1, bridge, Marketplace race/cache, parity và auth | **137/137**, 14 file; trong đó 16 case follow-up | `frontend-verified.log` |
| Backend ở source cuối | **287 pass, 0 fail, 4 ignored, 1 filtered** | `backend-final.log` |
| Lượt backend đầy đủ trước đó | **287 pass, 0 fail, 4 ignored, 0 filtered**, 194,12 giây; bao gồm case 100 MiB | `backend-all.log` |
| Auth focused sau ghim intent trước task | **8/8**, gồm logout trước khi login task bắt đầu | `auth-final.log` |
| Maintenance R2, apply/rollback | **8/8** | `maintenance.log` |
| OAuth Worker | **5/5** | `worker.log` |
| TypeScript + Vite build | Đạt | `build-verified.log` |
| Rust all-targets check | Đạt | `cargo-check-complete.log` |
| Non-test Rust library build | Đạt; `nm -g` không thấy review_probes/REVIEW_LOOPBACK/QA hooks | `non-test-library-build.log`, `qa-boundary-proof.json` |

Source cuối thêm guard pin generation trước owned login task và assertions dữ liệu/callback. Đã chạy lại backend source cuối; chỉ bỏ case `ic5_maximum_raw_package_roundtrips_with_zip_overhead` không đổi, vì case này đã đạt ở lượt đầy đủ. Không cộng hai lượt để thổi số test và không coi filtered là vừa chạy lại.

Bốn ignored có sẵn là: `bench_m1`, historical reader 12 skills/2 categories/8 scans, warm reader 429 skills/448 targets/2109 bindings, và live anonymous GitHub catalog contract. Không chạy benchmark hoặc live network probe ngoài kế hoạch.

## Bằng chứng trước/sau và các lỗi trong quá trình kiểm tra

- `frontend-before.log`: lỗi mất nút Hủy đã tái hiện trên source trước sửa.
- `cancel-before.log`: cancel rỗng tăng generation 1→2 và làm stale lease, sau sửa test đạt.
- `fixture-before.log`: ic4 panic StripPrefixError ngoài Home, sau sửa assertions tilde/inverse-overlap đạt.
- Lượt fixture đầu sau sửa gặp ICLOUD_WAITING do sandbox không cho NSFileCoordinator ghi. Chạy lại với native filesystem permission, vẫn trong TempDir QA đã duyệt, đạt; không đổi iCloud/Agent thật hoặc nới assertion.
- Lượt frontend rộng đầu có hai mock AppContext cũ thiếu fields mới; đã cập nhật fixture đúng interface, giữ nguyên assertion kiểm tính năng. Harness rerender ban đầu đọc qua spy useApp cũ; đã sửa harness đọc Provider context thực. DTO mock ban đầu thiếu trường bắt buộc; bổ sung đúng contract rồi build đạt. Các log lỗi được giữ để phân biệt lỗi harness với lỗi ứng dụng.
- Khi tự rà soát, bổ sung regression cancel ack trước khi native finalization kết thúc. Test đỏ trước patch, xanh sau khi giữ intent tới terminal; không thêm API/cancel protocol mới.

## Dữ liệu liên kết và giới hạn kiểm chứng

`data-before-after.json` do auth lifecycle QA xuất ra: một Skill active revision 4 với CAS package thật trong sandbox, cùng snapshot rows của skills/packages/groups/agents/physical_installations/agent_consumers/sync_stores/skills_fts giữ nguyên từ trước rotation đến sau restore/failure/logout/cancel. Bytes SKILL.md không đổi; integrity_check=ok, foreign keys=0. Backup ZIP, DTO và preference/quota files được kiểm không chứa token giả của test.

Không có bản cài Agent thật trong fixture; không suy ra đã thử file/permission/consumer của Agent thật. Không thao tác Library, tài khoản GitHub, Keychain hoặc kho iCloud thật. Các test auth dùng child process với fake credential store và HTTP loopback; Foundation NSFileCoordinator chỉ chạy trên fixture thư mục cục bộ.

Frontend follow-up dùng controlled React SSR/effect/ref lifecycle harness, action/handler thực và deferred IPC. Có kiểm tra remount/provider lifetime/event ordering và markup controls; đây không phải mounted DOM hay phím/click native end-to-end. **Smoke UI native: 0 lượt**, đúng kế hoạch. Native timeout 600 giây không được chờ hết; UI nhận trạng thái terminal được kiểm bằng IPC mô phỏng, callback/parser native và regression auth hiện có.

**NOTE-02 được nghiệm thu là mitigation có giới hạn đã duyệt:** policy và scheduling/data safety đạt ở fake-store/helper; KC-05 xác nhận status/disconnect phải chờ SESSION trong lúc fake save bị giữ bằng latch. Tác vụ Tokio độc lập vẫn tiến triển; sau thả latch, mọi task được join và logout không bị undo. Không tuyên bố status/cancel luôn phản hồi tức thì khi Keychain OS chậm; không đo lag toàn ứng dụng hoặc cố khóa Keychain người dùng.

## Bàn giao

Ma trận GH-01..08, KC-01..05, QA-01..02, REG-01 trong `acceptance-matrix.json` liên kết từng yêu cầu với log và tầng kiểm chứng. Không còn check bắt buộc bị chặn trong phạm vi tối thiểu đã duyệt; giới hạn SESSION được ghi riêng, không gắn FIXED toàn phần.

`CHECKS.md` ghi lệnh focused/full với cùng SKILLHUB_QA_HOME_BASE. Source/binary/database snapshot lớn và raw nm output giữ trong `/private/tmp/skillhub-auth-followup-implementation-20261219`; artifact nhỏ được sao chép vào `docs/qa/auth-followup-implementation-20261219/` ở main checkout, có SHA256SUMS. Chưa chạy open-code-review độc lập sau triển khai; vòng này gồm tự đọc lại diff/caller và các kiểm chứng nêu trên.
