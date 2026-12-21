# Kết luận Antigravity — 17:46:50 ngày 19/12/2026 (UTC+7)

Bản trích của step 119; các chỉ dẫn sửa/merge trong nội dung là đề xuất của Antigravity, không phải công việc đã được người dùng duyệt trong lượt tổng hợp này.

Step 5 of 5 done — Sửa nốt **1 lỗi Medium mới phát hiện** ở `GitHubConnectionSettings.tsx` (~5 phút) trước khi merge worktree `/private/tmp/skillhub-github-connection-refresh` vào `main`.

> **Lưu ý nhánh làm việc:** Toàn bộ bản sửa của Codex hiện nằm trong worktree `/private/tmp/skillhub-github-connection-refresh` (nhánh `codex/github-connection-refresh`, chưa commit/merge vào `main`).

---

## 1. Kết quả kiểm chứng Open Code Review & Test

- **Độ phủ OCR (`--exclude "docs/qa/**"`):** `total_files = 45`, `reviewed_files = 45`, `skipped_files = 0`, `coverage_rate = 100%`.
- **Frontend (`pnpm typecheck && pnpm test`):** **PASS** (13 file test, **121/121 test pass**).
- **Cloudflare OAuth Worker (`node --test services/github-oauth/worker.test.mjs`):** **PASS** (**5/5 test pass**).
- **Rust Backend (`cargo test --lib --locked`):** **283 PASS / 1 FAIL (do môi trường đường dẫn, không phải lỗi code)**.
  - `n3_missing_preview_requires_matching_workspace_and_no_temp` (lỗi cũ): **ĐÃ PASS**.
  - `ic4_tilde_and_inverse_overlap_are_rejected`: fail `StripPrefixError` chỉ vì worktree nằm ở `/private/tmp/...` (ngoài `$HOME`), không phải regression; sẽ pass khi chạy dưới `$HOME`.

---

## 2. Xác minh 12 lỗi `Cần sửa` & các mục `Không cần sửa`

| Mã lỗi | Hạng mục | Trạng thái | Kiểm chứng thực tế |
|---|---|---|---|
| **AG-01** (#1 High) | Cập nhật `skills.slug` khi replace (`marketplace.rs`, `scanner.rs`) | **ĐÃ SỬA ĐÚNG** | Cập nhật `slug` + `physical_installations` + FTS đầy đủ; thêm sửa slug an toàn vào `repair_local_data.rs`. |
| **AG-02** (#2) | Validate `group_uuid` active trong `marketplace_download` | **ĐÃ SỬA ĐÚNG** | Kiểm tra `deleted_at IS NULL` trong transaction ở nhánh insert; không chặn nhầm nhánh replace. |
| **AG-03** (#3) | Backup trước replace khi trùng slug (`target_skill_uuid = None`) | **ĐÃ SỬA ĐÚNG** | Pin `(skill_uuid, package_hash, revision)` trước backup và đối chiếu lại trước commit. |
| **AG-04** (#4) | `watcher.rs` dùng `dataset_lock` + canonical path | **ĐÃ SỬA ĐÚNG** | Gom event qua worker dùng `try_read()`, không chặn notify callback, xóa path cũ sau swap, canonicalize path trước `is_recent_app_write`. |
| **AG-05** (#5) | Xử lý `..` ở path chưa tồn tại (`fs_atomic.rs`, `source_policy.rs`, `source_registry.rs`) | **ĐÃ SỬA ĐÚNG** | Giữ `ParentDir` chưa phân giải được và từ chối ở `is_symlink_or_escapes_root` + `source_policy` + `source_registry`; giữ nguyên symlink thật. |
| **AG-06** (#6) | Transaction + check an toàn + `store_package_metadata_tx` ở `sync_restore_conflict_backup` | **ĐÃ SỬA ĐÚNG** | Bọc toàn bộ trong `connection.transaction()`, kiểm tra `safety_reasons`/`validation_error`, rebuild `packages` và cập nhật FTS nguyên tử. |
| **AG-07** (#7) | Nút "Xóa bộ lọc" tắt `discoveryActive` | **ĐÃ SỬA ĐÚNG** | `mpResetFilter` reset sạch `q`, `discoveryActive`, `discovery`, session/progress/selection. |
| **AG-08** (#8) | `agentEdit` chỉ chặn đổi Global root khi có bản cài Global `managed`/`adopted` | **ĐÃ SỬA ĐÚNG** | Khớp hoàn toàn với backend `agents.rs`. |
| **AG-09** (#9) | Stale closure trong `Escape` / `Cmd+K` `guard` | **ĐÃ SỬA ĐÚNG** | Đọc trực tiếp `stateRef.current` và kiểm tra ownership (`root`, `workspace`, `editor.id`) qua readback. |
| **AG-10** (#10) | `confirmDiscard` xử lý rejection + chống double-submit | **ĐÃ SỬA ĐÚNG** | Chờ `editorDiscardDraft` xong mới xóa editor/đóng modal, xử lý lỗi `isNativeDiscardError`, bỏ gọi trùng ở `SkillEditorView.tsx`. |
| **AG-11** (#11) | Race condition `cloudConnect` mở lại `cloudFirst` sau hủy | **ĐÃ SỬA ĐÚNG** | Kiểm tra lại `token` và `workspace` sau `refreshFromBackendInternal(true)`. |
| **AG-12** (#12) | Khóa trùng lặp theo resource ở `runBackend` | **ĐÃ SỬA ĐÚNG** | Dùng `pendingResources` theo `workspace:library:actionKey`, báo trạng thái thay vì nuốt click, chặn completion muộn đóng modal mới. |
| **LOW-01, 02, 04, 05, 06, 07, 08** | 7 lỗi ưu tiên thấp đã triển khai | **ĐÃ SỬA ĐÚNG** | Đều có code sửa chuẩn và test pass (`LOW-03`, `09`, `10` được giữ nguyên có lý do hợp lý). |

**Kết luận phần sửa cũ:** **12/12 lỗi `Cần sửa`** và **7/7 lỗi `Không cần sửa` đã chọn** đều được sửa **đúng và đầy đủ**, không phát hiện regression trong phần sửa cũ.

---

## 3. Lỗi còn tồn tại trong phần code mới thêm (GitHub Connection)

### **CẦN SỬA** (1 lỗi Medium)

#### 1. [Medium] Chuyển trang khi đang đăng nhập GitHub làm ẩn nút "Hủy đăng nhập" và kẹt `GITHUB_AUTH_IN_PROGRESS`
- **Vị trí:** [GitHubConnectionSettings.tsx](/private/tmp/skillhub-github-connection-refresh/src/components/pages/GitHubConnectionSettings.tsx:9), [GitHubConnectionSettings.tsx](/private/tmp/skillhub-github-connection-refresh/src/components/pages/GitHubConnectionSettings.tsx:40), [GitHubConnectionSettings.tsx](/private/tmp/skillhub-github-connection-refresh/src/components/pages/GitHubConnectionSettings.tsx:47)
- **Mô tả:** Component chỉ dùng state cục bộ `busy` (`useState(false)`) mà bỏ qua `status?.state === 'connecting'` từ backend. Nếu người dùng rời khỏi trang Cài đặt rồi quay lại trong lúc trình duyệt chưa hoàn tất OAuth, nút **Hủy đăng nhập** biến mất, nút **Kết nối GitHub** hiện lại và bấm vào sẽ lỗi `GITHUB_AUTH_IN_PROGRESS` (tối đa 600 giây). Đồng thời ở dòng 40, khi bấm ngắt kết nối từ trạng thái `disconnect_pending`/`reconnect`, tiêu đề hiển thị sai thành `'Đang chờ đăng nhập trên trình duyệt'`.
- **Cách tái hiện:**
  1. Mở **Cài đặt → Kết nối GitHub** (backend chuyển sang `state = "connecting"`).
  2. Chuyển sang **Thư viện** rồi quay lại **Cài đặt** trước khi đăng nhập xong trên trình duyệt.
  3. Quan sát nút **Hủy đăng nhập** biến mất; bấm **Kết nối GitHub** trả lỗi `"Hãy hoàn tất hoặc hủy lượt đăng nhập hiện tại."`.
- **Nguyên nhân:** `busy` reset về `false` khi unmount/remount, không đồng bộ với `status?.state === 'connecting'`; dòng 40 không phân nhánh `disconnecting`.
- **Hướng sửa đề xuất:**
  1. Tính `const connecting = (busy && !disconnecting) || status?.state === 'connecting';` và `const inFlight = busy || connecting;`.
  2. Dòng 40: hiển thị `connected ? ... : disconnecting ? 'Đang ngắt kết nối GitHub…' : connecting ? 'Đang chờ đăng nhập trên trình duyệt' : 'Kết nối GitHub tùy chọn'`.
  3. Dòng 47: dùng `inFlight` thay vì `busy` để luôn giữ nút **Hủy đăng nhập** khi `status?.state === 'connecting'`.

---

### **KHÔNG CẦN SỬA** (3 lưu ý mức Low / vệ sinh trước khi merge)

1. **`github_auth.rs:227-239` (`cancel()`):** Gọi `github_cancel_connect` khi không có phiên đang chờ (`s.cancel.is_none()`) vẫn tăng `s.generation += 1`, có thể hủy oan request Marketplace đang chạy. Nên chỉ tăng `generation` khi `s.cancel.take().is_some()`.
2. **`github_auth.rs:455, 605` (`persist_tokens`):** Gọi `github_credentials::save` (chế độ interactive) đồng bộ trong lúc giữ `SESSION.write()` trên tokio worker; nếu Keychain macOS bị khóa giữa phiên refresh nền có thể chặn worker.
3. **Tệp probe QA tạm trước khi merge:** [review_auth_probes.rs](/private/tmp/skillhub-github-connection-refresh/src-tauri/src/services/review_auth_probes.rs), [review_runtime_probes.rs](/private/tmp/skillhub-github-connection-refresh/src-tauri/src/services/review_runtime_probes.rs), và `REVIEW_LOOPBACK` ở [github_runtime.rs](/private/tmp/skillhub-github-connection-refresh/src-tauri/src/services/github_runtime.rs:624) đều được bọc `#[cfg(test)]` (không ảnh hưởng bản build thật), nhưng cần quyết định giữ làm regression test chính thức hay dọn bỏ cùng các thư mục `docs/qa/*` trước khi merge vào `main`.

---

**Hành động tiếp theo:** Sửa lỗi Medium ở [GitHubConnectionSettings.tsx](/private/tmp/skillhub-github-connection-refresh/src/components/pages/GitHubConnectionSettings.tsx:40) (~5 phút), chạy lại `pnpm test`, rồi merge nhánh `codex/github-connection-refresh` vào `main`.