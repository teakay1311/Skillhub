# Hai lỗi R1 — triển khai và bằng chứng nghiệm thu

**Đã sửa hai finding R1-RESCAN và R1-HISTORY trong phạm vi kế hoạch đã duyệt.** Hai assertion review đỏ đã chuyển xanh; các ca dữ liệu cũ, shared, history và evidence mâu thuẫn đạt. Lượt cuối: 263 test Rust + 5 repair + 92 frontend; native all-targets check đạt. Hai fixture reader release đều đạt ngưỡng 250 ms/3 MiB.

Kế hoạch: [Khép hai lỗi R1 về rescan và nguồn lịch sử](https://chatgpt.com/space/page_1f2d5e2112f081919487e263af19c211); nội dung duyệt được giữ tại [approved-plan.md](approved-plan.md). Đây là vòng sửa hai finding mới nhất, không gộp lại các lỗi cũ đã đóng. Worktree `codex/antigravity-v015-fixes`, HEAD nền `61c02e19978f0e09244c796394d17ee968a0682a`; chưa commit/merge/push/build DMG/release.

## 1. Hai lỗi và kết quả sau sửa

| Finding | Trước sửa đã tái hiện | Sau sửa | Bằng chứng |
|---|---|---|---|
| R1-RESCAN — Medium | Hermes personal và declared plugin source dùng chung target: pending=[1,1] sau hai scan thành công; personal-only=[0,0] | Shared pending=[0,0]; partial Hermes-only vẫn không tạo pending giả dù location_type=personal và target protected; đảo input/binding không đổi kết quả | red.log; first-green.log; focused-phase-reuse.log; Rust tests r1_final_shared* |
| R1-HISTORY — Low | History classifier personal nhưng projection protected khi đổi Global root Hermes | Projection unmanaged đúng history đã chứng minh; tracked=false, writable=false, không khôi phục nội dung khi không còn nguồn đọc hợp lệ | red.log; first-green.log; r1-final-history-counts.json và test r1_final_removed_hermes* |

Root cause RESCAN: location type được giữ theo nguồn gặp trước ở một physical target, không phải cờ namespace riêng từng binding. `changed_permission_roots` nay nhóm binding theo candidate/physical key và dùng context đầy đủ để giải thích nhãn protected. Vẫn giữ mismatch read_only theo RootIdentity; chỉ xét nhãn protected cũ không được nguồn bảo vệ hợp lệ giải thích, không so đối xứng nhãn personal với aggregate protected. Không clear pending hàng loạt hoặc đổi cơ chế finish_scan/watchers.

Root cause HISTORY: projection chỉ có roots hiện hành nên bỏ proof category lịch sử. Nay dựng snapshot chỉ đọc một lần từ registry view, policy và ContextIndex.with_history. Snapshot giữ cả marker malformed/future/unresolved và nguồn protected cạnh tranh; không chỉ lấy flattened bindings. Grant/base ownership vẫn độc lập với namespace; preview/apply giữ guard và xác nhận hiện có.

## 2. File thực sự điều chỉnh

| File | Thay đổi đúng phạm vi |
|---|---|
| src-tauri/src/services/scanner.rs | Sửa mismatch theo context; projection dùng namespace và protection snapshot cho tracked/untracked |
| src-tauri/src/services/source_registry.rs | Snapshot ProjectionContext nội bộ; tái dùng registry view và cùng helper bảo vệ entry cho projection/mutation; giữ marker chưa xác minh |
| src-tauri/src/services/source_policy.rs | Cấp cùng policy evidence cho snapshot; batch query policy; giữ nguyên decoder/validation/fallback; counter/timing QA chỉ cfg(test) |
| src-tauri/src/services/antigravity_regressions.rs | Hai probe gốc và đối chứng, partial/order, persisted pending, 12 chế độ evidence, retired protection, history counters và benchmark nhỏ |

Không sửa scan_cache/commands/startup semantics, agents, linked_sources, installer, frontend/DTO, schema, dependencies hoặc R2. Các caller/guard đó được kiểm bằng hồi quy. Snapshot phục vụ một pha đọc, không giữ kết quả quyền xuyên xác nhận người dùng và không thêm cache production dài hạn.

## 3. Pending persist, evidence và dữ liệu liên kết

Fixture pending có F là pending giả, R là pending thật và watcher độc lập; các ký hiệu chỉ có trong QA, không thêm trường metadata:

| Pha | Pending | Watcher/needs_rescan |
|---|---|---|
| Persist → reopen → startup → reader | {F,R} | Giữ cảnh báo; startup atomic/idempotent; reader zero writes |
| Scan nguồn khác hoặc hủy scan F | {F,R} | Không xóa warning khác |
| Partial scan đúng F thành công | {R} | Watcher giữ nguyên |
| Partial scan đúng R thành công | Rỗng | Watcher và needs_rescan vẫn 1 |
| Full scan có epoch invalidation mới phát sinh giữa chừng | Rỗng | Giữ watcher/needs_rescan 1 |
| Full scan tiếp theo hợp lệ, checkpoint khớp | Rỗng | Watcher được dọn theo cơ chế cũ; needs_rescan=0 |

[r1-final-persisted-pending.json](snapshots/r1-final-persisted-pending.json) lưu snapshot từng pha. DB reopen tự seed lại Agent mặc định; fixture được cô lập lại ba Agent QA trước khi tiếp tục. Lỗi fixture ban đầu được giữ trong focused.log, không sửa điều kiện full-scan production để vượt test.

Ma trận evidence có 12 chế độ: valid, registry missing/malformed/future/unresolved/read-only, policy read-only/future/empty, thiếu capability, inode thay, protected context hiện hành. Valid, registry missing có fallback đủ chứng cứ và policy empty nhưng registry còn proof hợp lệ vẫn personal; các ca bảo vệ/chưa xác minh còn lại bị chặn. Mọi reader giữ nguyên cả 6 mảng snapshot SQL, không bật writable hoặc trả lại nội dung ngoài root hiện hành.

Test retired evidence tạo cache/registry/policy protected cũ, sau đó successful scan đúng root thay evidence thành personal; đổi Global root và đọc lại không đưa cache protected cũ trở vào. Ownership cuối unmanaged, không tự tạo grant. Nguồn bảo vệ khác chưa được chứng minh loại bỏ vẫn giữ tác dụng.

Đã đối chiếu **45 JSON snapshot**: 15 mới cho vòng R1 và 30 regression cũ được chạy lại trên source cuối. Bao gồm 8 biến thể legacy/fault có/không cache × startup/policy/registry/SQL muộn; rollback giữ 6 mảng SQL và source bytes/inode. Rescan lặp giữ 4 mảng quan hệ và permission metadata sau khi loại scan bookkeeping candidate_id/last_outcome_run_uuid/last_scan_at. Observations tăng theo scan là có chủ đích, không phải nhân đôi Skill/consumer.

Snapshot giữ các liên kết Skill UUID/group/hash/revision/state, FTS, physical identity/owner/ownership/presence, Agent consumer scope/Project, policy/grant/registry và pending. Các fixture có thao tác rescan được phép đổi đúng evidence/quyền/pending; ca reader và transaction lỗi có đối chiếu riêng zero writes/rollback. Integrity_check và foreign_key_check đều đạt trong các test tương ứng.

## 4. Hiệu năng: có log thất bại, thay đổi thực tế và đo lại

| Gate/phiên đo | Kết quả |
|---|---|
| Baseline review trước vòng này | Reader lớn p95 232.323542 ms, 1,823,890 bytes |
| Snapshot ban đầu | Reader lớn 259.656416 ms: không đạt; readers-final.log giữ nguyên |
| Sau batch policy + resolve entry một lần | Reader lớn 251.72425 ms: không đạt; readers-optimized.log giữ nguyên |
| Sau tái dùng entry đã kiểm trong cùng snapshot | Reader lớn **248.555375 ms**, **1,823,890 bytes**: đạt |
| History thật 12 Skill/2 category/8 completed scans | **11.969791 ms**, **26,105 bytes**: đạt |

Hai fixture cuối chạy nối tiếp trong một lượt release, một warm-up + năm mẫu mỗi fixture, không có test/build nặng chạy đồng thời. Không sửa ngưỡng 250 ms/3 MiB, bớt fixture hoặc lặp khi chưa thay đổi liên quan. Xem [readers-phase-reuse.log](readers-phase-reuse.log).

Phần phát sinh được giảm bằng đọc policy theo lô thay vì query từng target, tái dùng decoder/validation cũ, resolve entry qua cùng helper và tái dùng kết quả entry đã khớp RootIdentity/physical key/target/type trong chính snapshot. Không bỏ protection checks hoặc lưu cache qua pha apply. Thời gian snapshot trên fixture lớn giảm từ khoảng 20 ms xuống khoảng 13–15 ms theo timing cfg(test).

Counter history: fast path calls=1, missing=0, walks=0, rows=0; sau đổi root: mỗi projection calls=1, missing=2, walks=1, rows=1 (trong giới hạn 8). Hai category dùng token namespace protected để chắc chắn đi fallback: web/.claude/plugins và data/.codex/extensions. Counter được phân vùng theo đường dẫn DB, tự dọn, không serialize suite hoặc chạy trong production.

Reader lớn vẫn cao hơn baseline khoảng 16,23 ms và chỉ còn khoảng 1,44 ms dưới trần. Đây là giới hạn thực tế cần ghi nhận; không gọi thay đổi này là tăng tốc toàn ứng dụng hoặc bảo đảm thời gian trên mọi máy. Hai fixture khác kích thước không được so với nhau để kết luận nhanh hơn.

## 5. Kết quả kiểm chứng cuối và giới hạn

| Kiểm tra | Kết quả | Log |
|---|---|---|
| Rust all-targets mặc định song song | **263 lib pass, 0 fail; 5 repair pass**; binary/examples khác 0 fail | rust-accepted.log |
| Native all-targets | Đạt | cargo-check-accepted.log |
| Frontend hiện có | **92/92**, gồm parity 175 scenarios | frontend-final.log |
| Hai reader release | **2 pass**, ngưỡng cũ giữ nguyên | readers-phase-reuse.log |
| Snapshot độc lập | **45/45** đạt invariant | snapshot-verification.json; verify-snapshots.py |
| Phạm vi | 564 file baseline; đúng 4 file source/test đổi, 560 file còn nguyên; 0 mất; QA cũ nguyên hash; main sạch | scope.json; baseline-manifest.json; source-manifest.json |

Rust suite có 4 ignored: benchmark M1, live GitHub và hai reader release; hai reader đã chạy riêng. Một test ZIP 100 MiB ngoài phạm vi được filtered theo kế hoạch. TS/config không đổi nên không lặp frontend production build hoặc build installer; frontend suite vẫn chạy một lượt để giữ state bridge/scope/parity.

Một lượt repair QA đầu trả “Library busy” (rust-final.log). Không sửa mã repair/lock hoặc ép serialize: chạy riêng mặc định song song đạt 5/5 (repair-recheck.log), các lượt cuối all-targets cũng đạt 5/5. Chưa quy kết nguyên nhân lock từ kết quả đó; log lỗi được giữ. Các log compile/intermediate/fault và empty-policy-check cũng giữ nguyên; ca policy rỗng đã giúp tránh chặn quá tay khi thêm marker unknown.

Không mở ứng dụng native, không smoke UI, không live GitHub/iCloud, không mở Library hoặc sửa Agent thật. Service/DB/filesystem QA và test frontend không chứng nhận upload iCloud hoặc event native end-to-end. Không phát hiện hồi quy thêm trong bộ kiểm chứng đã chạy, không khẳng định toàn bộ ứng dụng không thể còn lỗi.

## 6. Review và rollback

[implementation.diff](implementation.diff) là delta riêng so với baseline dirty đã khóa, không phải toàn bộ diff với HEAD. Mỗi thay đổi liên quan trực tiếp hai lỗi R1 hoặc bằng chứng/gate của chúng. Khi cần rollback phải kiểm source hiện tại rồi áp đúng delta này; không reset/checkout toàn file về HEAD và không rollback dữ liệu thật để khớp code cũ.

Giữ nguyên toàn bộ QA cũ theo thời điểm. Các manifest cho phép đối chiếu từng file, SHA256SUMS bảo vệ artifact của vòng này. Chưa thực hiện commit/merge/push hoặc phát hành; nhánh worktree sẵn để review tiếp.
