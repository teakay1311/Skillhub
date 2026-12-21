# Báo cáo Antigravity mới nhất — bản trích để đối chiếu

Nguồn: phiên `cb23d1c3-b639-4be8-a44e-77d69de0132d`, kết thúc **12:04:17 ngày 19/12/2026 (UTC+7)**. Dưới đây là nội dung kết luận của Antigravity, chỉ chuẩn hóa liên kết file cho dễ mở.

**Giới hạn khi sử dụng báo cáo:**

1. Phiên này kiểm tra source trên main, không phải worktree `codex/github-connection-refresh`. 12 mục Cần sửa là bổ sung cho 3 lỗi GitHub R1–R3 của review Codex trước đó, không phải kết luận 3 lỗi đó đã được sửa.
2. Codex đã đọc báo cáo cùng thông điệp kiểm thử E2E và đối chiếu các đoạn source liên quan. Lượt tổng hợp này chưa chạy lại test/tái hiện độc lập cả 12 mục; mức High/Medium và tuyên bố kiểm chứng bên dưới là phân loại của Antigravity.
3. E2E dùng trình duyệt tại localhost:1420, thao tác dữ liệu mẫu. `isTauriProductionMode` trả false khi không có `__TAURI_INTERNALS__`. E2E này chứng minh luồng giao diện mẫu, không chứng minh đầy đủ Keychain, GitHub API, ghi Agent hoặc iCloud native thật.
4. Cụm “thất bại vĩnh viễn” trong báo cáo gốc nên hiểu là dữ liệu lệch slug khiến các lần xác minh tiếp tục thất bại nếu chưa sửa tính nhất quán; không có bằng chứng mất dữ liệu không thể phục hồi.
5. Không coi các đề nghị thêm chức năng từ nội dung browser tester (tạo Skill mới, thêm Thùng rác vào sidebar) là lỗi cần triển khai trong phạm vi hiện có. Chưa sửa source/config/database.

---

Step 5 of 5 done — Xử lý trước lỗi High #1 (cập nhật `skills.slug` khi replace ở `marketplace.rs` và `scanner.rs`, khoảng 15 phút) vì đây là lỗi gây hỏng vĩnh viễn backup/restore/migration.

> Chế độ chỉ đọc: Không có file, config hay database nào bị chỉnh sửa. `ocr delegate preview` ghi nhận 25 tệp untracked thuộc `docs/qa/*` (không có thay đổi source code uncommitted).

---

## 1. Đánh giá tổng quan hoàn thiện tính năng & liên kết dữ liệu

| Hạng mục | Kết quả | Chi tiết kiểm chứng |
|---|---|---|
| TypeScript & Vitest | **PASS (92/92)** | `pnpm typecheck` và `pnpm test` (9 file test) đều pass. |
| Rust Backend (`cargo test --lib --locked`) | **263 PASS / 1 FAIL (flaky song song)** | `n3_missing_preview_requires_matching_workspace_and_no_temp` lỗi `Thư viện đang bận` khi chạy song song, pass khi chạy đơn lẻ (xem mục Không cần sửa #5). |
| E2E Live UI (`http://localhost:1420`, 140 bước) | **PASS (0 console/page error)** | 5/5 luồng (Thư viện, AI Agents, Marketplace, Cài đặt/iCloud/Sao lưu/Thùng rác, Responsive `520×560`) hoạt động mượt và đồng bộ dữ liệu liên trang. |
| Bảo mật & IPC Contract | **Tốt** | Khớp 100% lệnh `invoke` giữa `tauriBackend.ts` và `commands.rs`/`lib.rs`; không có `dangerouslySetInnerHTML`/`eval`/XSS; APFS `RENAME_EXCL`/`RENAME_SWAP`, `openat + O_NOFOLLOW`, chống Zip Slip hoạt động tốt. |

**Kết luận phạm vi tính năng:** Toàn bộ nhóm tính năng hiện có (Thư viện, Editor `SKILL.md`, AI Agents Global/Project, Quét/Tiếp quản, Marketplace + GitHub Discovery + Linked Sources, Nhập/Xuất ZIP, Sao lưu/Khôi phục, Đồng bộ thư mục iCloud Drive, Thùng rác) đã phát triển hoàn chỉnh và liên kết hệ thống chặt chẽ, nhưng còn **12 lỗi đã kiểm chứng cần sửa** (1 High, 11 Medium).

---

## 2. Danh sách lỗi — **CẦN SỬA** (12 lỗi đã kiểm chứng)

### [High — Data Integrity]

#### 1. Không cập nhật `skills.slug` khi thay thế gói trong `marketplace::download_checked` và `scanner::scan_adopt`
- **Vị trí:** [marketplace.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/marketplace.rs:1229>), [scanner.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/scanner.rs:1579>) (gây lỗi tại [transfer.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/transfer.rs:2035>))
- **Mô tả:** Khi cập nhật/thay thế một Skill có sẵn bằng gói mới có `name:` (slug) khác trong `SKILL.md`, cột `skills.slug` không được cập nhật theo `package_hash` mới. Mọi thao tác xác minh bản sao lưu (`settings_restore_backup`, `import_commit` chế độ replace, `sync_first_setup`, `settings_migrate_storage`) sau đó sẽ thất bại vĩnh viễn với lỗi `"Tên gói không khớp bản sao."`.
- **Cách tái hiện:**
  1. Có Skill active `S` với `slug = "old-slug"`.
  2. Cập nhật từ Marketplace (`marketplace_update_skill`) khi repo đổi `name: new-slug`, hoặc sửa `SKILL.md` trên đĩa thành `name: new-slug` rồi `scan_start` → `scan_adopt` (`action: "replace"`).
  3. Tạo sao lưu cục bộ rồi chạy `settings_restore_backup` hoặc `settings_migrate_storage`.
- **Nguyên nhân:** Câu `UPDATE skills` ở `marketplace.rs:1231` và `scanner.rs:1582` chỉ cập nhật `package_hash`, bỏ sót `slug` (trong khi `library.rs:1073` và `transfer.rs:827` đều cập nhật `slug = ?1, package_hash = ?2`).
- **Hướng sửa đề xuất:** Bổ sung `slug = ?1` vào cả hai câu `UPDATE skills` với giá trị `parsed.name` / `parsed_name`.

---

### [Medium — Backend: Data Integrity, Concurrency, Security]

#### 2. `marketplace_download` không kiểm tra `group_uuid` còn hoạt động (chưa bị xóa mềm)
- **Vị trí:** [marketplace.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/marketplace.rs:1196>), [marketplace.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/marketplace.rs:1257>)
- **Mô tả:** Có thể chèn Skill mới tải từ Marketplace vào một nhóm đã bị xóa mềm (`deleted_at IS NOT NULL`), khiến Skill biến mất khỏi danh sách theo nhóm; hoặc trả lỗi SQLite FK thô nếu `group_uuid` không tồn tại.
- **Cách tái hiện:** Gọi `marketplace_download` với `group_uuid` trỏ tới nhóm vừa bị xóa (hoặc bị sync xóa mềm trước khi tải xong).
- **Nguyên nhân:** Bảng `groups` dùng xóa mềm nên ràng buộc FK SQLite vẫn cho phép `INSERT`. Khác với `library.rs:709-718` và `scanner.rs:1567`, `download_checked` không kiểm tra `EXISTS(SELECT 1 FROM groups WHERE group_uuid = ?1 AND deleted_at IS NULL)`.
- **Hướng sửa đề xuất:** Kiểm tra `deleted_at IS NULL` trong transaction trước khi `INSERT INTO skills` và trả `AppError::validation(...)` hoặc fallback về `UNGROUPED_UUID`.

#### 3. `marketplace_download` với `conflict_action = "replace"` (khi `target_skill_uuid = None`) ghi đè Skill mà không tạo bản sao lưu trước
- **Vị trí:** [marketplace.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/marketplace.rs:1164>), [marketplace.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/marketplace.rs:1228>)
- **Mô tả:** Khi người dùng tải mới từ Marketplace, gặp xung đột tên (`DOWNLOAD_SLUG_CONFLICT`) và chọn **Thay thế**, Skill cũ trong thư viện bị ghi đè mà không có bản sao lưu `pre_upstream_update`.
- **Cách tái hiện:** Tải một Skill từ Marketplace trùng `slug` với Skill có sẵn → chọn **Thay thế** → kiểm tra `local_backups` không có bản sao lưu mới nào được tạo.
- **Nguyên nhân:** `create_local_backup` ở dòng 1164 chỉ chạy khi `req.target_skill_uuid.is_some()` (chỉ có khi gọi từ `marketplace_update_skill`), bỏ sót nhánh `req.conflict_action == Some("replace")` khi `target_skill_uuid` là `None`.
- **Hướng sửa đề xuất:** Mở rộng điều kiện tạo backup khi `(req.target_skill_uuid.is_some() || req.conflict_action.as_deref() == Some("replace"))` và có Skill trùng đích đang active.

#### 4. `FileWatcherManager` ghi SQLite không qua `ops.dataset_lock`, tranh chấp với di chuyển thư mục lưu trữ & khôi phục sao lưu
- **Vị trí:** [watcher.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/watcher.rs:81>)
- **Mô tả:** Thread nền của `notify_debouncer_mini` khóa trực tiếp `db_clone.conn` để ghi cờ `needs_rescan` mà không kiểm tra `ops_clone.dataset_lock`, có thể ghi xen vào DB đang bị khóa độc quyền bởi `settings_migrate_storage` (`VACUUM INTO`/`switch_storage`) hoặc `settings_restore_backup`.
- **Cách tái hiện:** Tạo thay đổi tệp trong thư mục Agent được theo dõi đúng lúc đang chạy `settings_migrate_storage` hoặc `settings_restore_backup`.
- **Nguyên nhân:** Callback của debouncer không gọi `ops_clone.dataset_lock.try_read()` trước khi ghi vào `db_clone.conn`. Ngoài ra dòng 88 truyền `ev.path` chưa chuẩn hóa vào `is_recent_app_write` (dễ lệch `/var` vs `/private/var` trên macOS).
- **Hướng sửa đề xuất:** Giữ `let Ok(_guard) = ops_clone.dataset_lock.try_read() else { return; };` trước khi ghi SQLite và chuẩn hóa `canonicalize_best_effort(&ev.path)` trước `is_recent_app_write`.

#### 5. `canonicalize_best_effort` không thu gọn `..` ở các đoạn đường dẫn chưa tồn tại
- **Vị trí:** [fs_atomic.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/core/fs_atomic.rs:80>), [fs_atomic.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/core/fs_atomic.rs:120>) (được gọi tại [source_policy.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/source_policy.rs:557>), [source_registry.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/source_registry.rs:271>))
- **Mô tả:** Khi một symlink bị gãy (dangling) chứa `..` (ví dụ `missing/../my-skill`), `canonicalize_best_effort` dừng vòng lặp sớm vì `Path::file_name()` trả `None` cho `..`, làm sai lệch so khớp bảo vệ alias ở `source_policy.rs`/`source_registry.rs` và khiến `is_symlink_or_escapes_root` trả `false` với đường dẫn kiểu `/authorized/nonexistent/../../etc/passwd`.
- **Cách tái hiện:** Truyền đường dẫn chưa tồn tại chứa `..` vào `canonicalize_best_effort` hoặc `is_symlink_or_escapes_root`.
- **Nguyên nhân:** Vòng lặp chỉ dựa vào `cur.file_name()` và nối chuỗi thô mà không xử lý `Component::ParentDir` / `Component::CurDir`.
- **Hướng sửa đề xuất:** Chuẩn hóa từ vựng (lexical normalization) cho `CurDir`/`ParentDir` khi ghép phần `tail` vào `base`, đồng thời từ chối `Component::ParentDir` trong `is_symlink_or_escapes_root`.

#### 6. `sync_restore_conflict_backup` chạy không có transaction, bỏ qua kiểm tra an toàn gói và `store_package_metadata_tx`
- **Vị trí:** [cloud_sync.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/cloud_sync.rs:2538>)
- **Mô tả:** Thực thi 3 lệnh SQL riêng lẻ (`INSERT`, `UPDATE`, `upsert_skill_fts`) không nằm trong transaction (có thể để lại dữ liệu nửa vời nếu lỗi giữa chừng), không kiểm tra `safety_reasons`/`validation_error` của gói CAS, và không đảm bảo bản ghi bảng `packages` tồn tại trước khi `INSERT INTO skills`.
- **Cách tái hiện:** Khôi phục bản sao xung đột khi bảng `packages` bị thiếu metadata (dù thư mục CAS trên đĩa vẫn còn) hoặc khi gói có cảnh báo an toàn → lỗi FK thô hoặc khôi phục gói không hợp lệ.
- **Nguyên nhân:** Thiếu `conn.transaction()`, thiếu check `inspected.safety_reasons.is_empty() && inspected.validation_error.is_none()`, và thiếu `store_package_metadata_tx(&tx, &inspected)?`.
- **Hướng sửa đề xuất:** Bọc trong `conn.transaction()?`, kiểm tra an toàn gói, gọi `store_package_metadata_tx`, gộp `INSERT`+`UPDATE` thành một câu `INSERT`, sau đó cập nhật FTS và `tx.commit()?`.

---

### [Medium — Frontend: UI, State, Race Conditions, Validation]

#### 7. Nút "Xóa bộ lọc" ở trạng thái rỗng của Marketplace Discovery không tắt `discoveryActive`
- **Vị trí:** [MarketplacePage.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/pages/MarketplacePage.tsx:286>), [AppContext.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/state/AppContext.tsx:1184>)
- **Mô tả:** Khi tìm kiếm trên GitHub (`Tìm trên GitHub`) trả về 0 kết quả, bấm nút **"Xóa bộ lọc"** ở màn hình rỗng không quay lại danh mục mặc định mà vẫn kẹt ở màn hình trống.
- **Cách tái hiện:** Mở Marketplace (có sẵn catalog) → nhập từ khóa không tồn tại → bấm **Tìm trên GitHub** → bấm **Xóa bộ lọc**.
- **Nguyên nhân:** Handler chỉ xóa `st.mp.q = ''` và gọi `mpResetFilter()`, không đặt `st.mp.discoveryActive = false`. Trong khi đó `mpVisible` luôn đọc `m.discovery` (`[]`) khi `discoveryActive === true`.
- **Hướng sửa đề xuất:** Đặt `st.mp.discoveryActive = false` trong handler nút "Xóa bộ lọc" (và/hoặc trong `mpResetFilter`).

#### 8. Modal `agentEdit` chặn đổi đường dẫn Global sai điều kiện khi Agent chỉ có bản cài Project/unmanaged
- **Vị trí:** [CoreModals.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/modals/CoreModals.tsx:1605>) (lệch với [agents.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/agents.rs:376>))
- **Mô tả:** Không thể đổi thư mục Skill (Global) của một Agent nếu Agent đó có bản cài phạm vi `Project` hoặc bản cài `unmanaged`, dù không có bản cài `Global` nào do app quản lý.
- **Cách tái hiện:** Có Agent với 0 bản cài Global và ≥1 bản cài Project (hoặc unmanaged) → mở **AI Agents → Cấu hình** → sửa đường dẫn Global → bấm **Lưu**.
- **Nguyên nhân:** Frontend kiểm tra `s.inst.some((r) => r.agent === d.old)` trên mọi `scope` và `ownership`, trong khi backend (`agents.rs:376`) chỉ chặn khi có bản cài `Global` được quản lý (`managed`/`adopted`).
- **Hướng sửa đề xuất:** Lọc đúng `r.agent === d.old && r.scope === 'Global' && (r.ownership === 'managed' || r.ownership === 'adopted')` ở frontend (hoặc để backend kiểm tra).

#### 9. Stale closure `AppState` trong callback `guard` của phím tắt `Escape` và `Cmd/Ctrl+K`
- **Vị trí:** [AppContext.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/state/AppContext.tsx:1552>), [AppContext.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/state/AppContext.tsx:1576>), [AppContext.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/state/AppContext.tsx:1607>)
- **Mô tả:** Nếu có sự kiện nền làm mới state (`library-changed`, `sync-status-changed`) trong lúc modal xác nhận "Bỏ thay đổi?" đang mở từ `Escape` hoặc `Cmd/Ctrl+K`, bấm **Bỏ thay đổi** sẽ sửa object state cũ thay vì `stateRef.current`, làm mất tác dụng điều hướng/đóng editor.
- **Cách tái hiện:** Sửa `SKILL.md` chưa lưu → nhấn `Cmd+K` hoặc `Escape` → có sự kiện backend refresh state → bấm **Bỏ thay đổi**.
- **Nguyên nhân:** Biến `const s = stateRef.current` bị capture trước khi mở modal, nhưng `refreshFromBackendInternal` thay thế `stateRef.current` bằng object mới.
- **Hướng sửa đề xuất:** Đọc trực tiếp `stateRef.current` bên trong cả hai callback của `guard(...)`.

#### 10. Unhandled promise rejection trong `confirmDiscard`
- **Vị trí:** [AppContext.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/state/AppContext.tsx:885>)
- **Mô tả:** Khi hủy bản nháp editor mà backend đang bận hoặc trả lỗi, `tauriBackend.editorDiscardDraft(editor.skillUuid)` không có `.catch()`, gây unhandled promise rejection.
- **Cách tái hiện:** Mở editor sửa `SKILL.md` → kích hoạt modal `discard` → bấm **Bỏ thay đổi** trong lúc backend lock đang bận.
- **Nguyên nhân:** Dòng 889 gọi `void tauriBackend.editorDiscardDraft(...)` không gắn `.catch(...)` (khác với `SkillEditorView.tsx:106`).
- **Hướng sửa đề xuất:** Gắn `.catch(() => {})` hoặc hiển thị thông báo lỗi qua `notifyInternal`.

#### 11. Race condition ở `cloudConnect` mở modal `cloudFirst` sau khi người dùng đã hủy
- **Vị trí:** [AppContext.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/state/AppContext.tsx:1196>), [CloudModals.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/modals/CloudModals.tsx:86>)
- **Mô tả:** Người dùng nhấn `Escape` hoặc nút `X` đóng modal `cloudConnect` trong lúc `refreshFromBackendInternal(true)` đang chạy, nhưng sau khi refresh xong, modal `cloudFirst` vẫn tự bật đè lên giao diện.
- **Cách tái hiện:** Mở `cloudConnect` → chọn thư mục → khi bước kết nối xong và đang chạy `refreshFromBackendInternal(true)`, nhấn `Escape` hoặc nút đóng `X`.
- **Nguyên nhân:** Dòng 1211 kiểm tra `if (token !== loginToken.current) return;` **trước** `await refreshFromBackendInternal(true)` nhưng không kiểm tra lại **sau** khi `await` hoàn tất (dòng 1213).
- **Hướng sửa đề xuất:** Thêm `if (token !== loginToken.current) return;` ngay sau `await refreshFromBackendInternal(true);` và cân nhắc `canClose={!s.draft.connecting}` trong `ModalHost.tsx`.

#### 12. `pendingActions` khóa theo object `s.draft` dùng chung, âm thầm nuốt thao tác song song trên `SettingsPage` và các modal nhiều dòng
- **Vị trí:** [AppContext.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/state/AppContext.tsx:408>); gọi tại [SettingsPage.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/pages/SettingsPage.tsx:115>), [CoreModals.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/modals/CoreModals.tsx:1992>), [MarketplaceModals.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/modals/MarketplaceModals.tsx:183>), [CloudModals.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/modals/CloudModals.tsx:1122>)
- **Mô tả:** Khi không mở modal (`SettingsPage`) hoặc trong các modal danh sách (`trash`, `mpRepos`, `cloudBackups`), bấm nhanh 2 nút/toggle liên tiếp sẽ khiến thao tác thứ 2 bị bỏ qua hoàn toàn mà nút không hề bị disable hay hiện trạng thái đang xử lý.
- **Cách tái hiện:** Trên `SettingsPage`, bật/tắt 2 công tắc liên tiếp nhanh (hoặc bấm xóa/khôi phục 2 dòng liên tiếp trong `Thùng rác`).
- **Nguyên nhân:** `pendingActions` dùng `stateRef.current.draft` (một object `{}` dùng chung) làm khóa chống trùng lặp và trả về `null` im lặng.
- **Hướng sửa đề xuất:** Khóa theo từng action/dòng (thay vì 1 `s.draft` chung) và/hoặc truyền trạng thái busy để disable nút đang xử lý.

---

## 3. Danh sách vấn đề — **KHÔNG CẦN SỬA** (Ưu tiên thấp / không chặn luồng chính)

1. **Performance O(N×M) khi inspect import ZIP lớn** — [transfer.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/transfer.rs:453>): gọi `fetch_skills_by_state` lặp lại cho từng skill trong ZIP; nên đọc 1 lần ngoài vòng lặp nếu tối ưu hiệu năng.
2. **Đọc toàn bộ `.md` trước khi kiểm tra giới hạn 1 MiB** — [transfer.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/transfer.rs:125>): nên kiểm tra `fs::metadata(&path)?.len() > MAX_SKILL_MD_BYTES` trước `read_to_string`.
3. **Giữ `dataset_read()` xuyên suốt HTTP tải GitHub** — [commands.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/commands.rs:987>): tạm chặn migration/restore trong thời gian tải (đã có HTTP timeout giới hạn).
4. **So khớp thư mục iCloud phân biệt hoa/thường trên APFS** — [folder_store.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/folder_store.rs:771>): dùng `Path::starts_with` thô thay vì chuẩn hóa theo volume; chỉ ảnh hưởng đường dẫn Agent chưa tồn tại khác hoa/thường.
5. **Test Rust flaky khi chạy song song** — [services/mod.rs](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src-tauri/src/services/mod.rs:1202>): `n3_missing_preview_requires_matching_workspace_and_no_temp` gọi `migrate_storage_root` không bọc `retry_storage_busy` như các test khác (`db.rs:324`), dễ dính flock inheritance của macOS khi `cargo test` chạy song song.
6. **Nuốt lỗi nút "Phát hiện ứng dụng"** — [AgentsPage.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/pages/AgentsPage.tsx:88>): dùng `.catch(() => {})` thay vì gọi `notify(...)`.
7. **Preview tệp trong `SkillDetailPane` thiếu kiểm tra stale** — [SkillDetailPane.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/pages/SkillDetailPane.tsx:140>): chuyển skill nhanh khi IPC chưa trả về có thể mở modal tệp của skill cũ.
8. **`mpUpdate` thiếu `'NOASSERTION'` khi check license trên UI** — [MarketplaceModals.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/modals/MarketplaceModals.tsx:572>): không gây lỗi thật vì backend vẫn bắt buộc `REVIEW_REQUIRED`.
9. **Banner lỗi validation không tự xóa khi gõ lại** — [CoreModals.tsx](</Users/teakay/Downloads/ỨNG DỤNG + EXTENSIONS/Skill Hub/src/components/modals/CoreModals.tsx:164>) (và các modal `metadata`, `export`, `install`, `agentEdit`, `storage`, `backup`, `cloudRename`).
10. **Sidebar mở rộng dạng overlay đè cột trái danh sách ở màn hình rộng (`1200×800`)** — hành vi thiết kế chấp nhận được ở `520×560`, chỉ gây che nhẹ ở desktop rộng khi mở sidebar.

---

## 4. Tổng hợp thứ tự ưu tiên xử lý

1. **Ưu tiên 1 (Làm ngay — ~15 phút):** Lỗi **#1** (`marketplace.rs`, `scanner.rs`) — cập nhật `skills.slug` khi replace để tránh hỏng backup/restore/migration.
2. **Ưu tiên 2 (An toàn dữ liệu & đồng thời — ~45 phút):** Lỗi **#2** (validate `group_uuid` active), **#3** (tạo backup trước khi replace Marketplace), **#4** (`watcher.rs` dùng `dataset_lock.try_read()`), **#6** (transaction & kiểm tra an toàn ở `sync_restore_conflict_backup`).
3. **Ưu tiên 3 (Chuẩn hóa đường dẫn bảo mật — ~20 phút):** Lỗi **#5** (chuẩn hóa `..` trong `canonicalize_best_effort` và `is_symlink_or_escapes_root`).
4. **Ưu tiên 4 (Trải nghiệm & ổn định state Frontend — ~35 phút):** Lỗi **#7** (`discoveryActive = false`), **#8** (`agentEdit` chỉ chặn Global managed), **#9** (dùng `stateRef.current` trong `guard`), **#10** (`.catch` cho `editorDiscardDraft`), **#11** (check `loginToken` sau refresh), **#12** (tránh khóa chung `s.draft` ở `pendingActions`).

**Hành động tiếp theo:** Xác nhận bạn muốn bắt đầu sửa từ **Ưu tiên 1 (Lỗi #1)** hay sửa toàn bộ 12 lỗi mục **Cần sửa** cùng bộ regression test tương ứng.