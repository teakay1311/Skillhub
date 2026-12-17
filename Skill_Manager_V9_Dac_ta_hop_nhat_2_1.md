# Skill Manager V9 — Đặc tả hợp nhất chính thức 2.1

**Tài liệu hợp nhất duy nhất** | Chuẩn UI: V9 | Không thay đổi UI hoặc triển khai backend.

Bản 2.1 thay thế bản hợp nhất 2.0 và toàn bộ đặc tả cũ. Giữ nguyên UI Kit V9, toàn bộ 175 ID màn và 195 mã hành vi; sửa trực tiếp các quy tắc mâu thuẫn, làm rõ các điều kiện tương tác, bổ sung 20 tiêu chí nghiệm thu AC101–AC120. Đây là một tài liệu duy nhất; không cần ghép phụ lục từ file khác. Không phát triển backend.

## Mục lục tổng quát

- [Phần I — Đặc tả chức năng và logic](#phan-i): mục 0–22, gồm kiến trúc, dữ liệu, nghiệp vụ, giới hạn và 120 tiêu chí nghiệm thu.
- [Phần II — Ma trận UI và nút](#phan-ii): Phụ lục A, 175 trạng thái giao diện.
- [Phần III — Hợp đồng từng nút và điều khiển](#phan-iii): Phụ lục B, 195 hợp đồng hành vi và 1.385 lượt điều khiển.
- [Phần IV — Báo cáo hoàn thiện và kiểm tra](#phan-iv): quyết định thiết kế, đối chiếu và giới hạn.

Các tham chiếu số mục (ví dụ §7.2, 16.4) thuộc Phần I; các tham chiếu A/B thuộc Phần II/III. Thứ tự áp dụng: nguyên tắc bất biến §1.3 và quy tắc an toàn §22 → bảng quyết định chi tiết §16–20 → đặc tả từng module §4–13 → hợp đồng B1/B2. Phụ lục A là kiểm kê UI V9 gốc; không dùng nhãn mẫu để ghi đè quy tắc chuẩn. Các hợp đồng tái sử dụng popup phải áp dụng đúng ngữ cảnh caller (§22).

---

<a id="phan-i"></a>

## Phần I — SKILL MANAGER — ĐẶC TẢ CHỨC NĂNG VÀ LOGIC UI V9

**Bản đặc tả:** 2.1 (thay thế toàn bộ 2.0 và các bản cũ) | **Chuẩn giao diện:** UI Kit V9 (175 SVG tĩnh + 1 SVG tương tác) | **Ngày đối chiếu:** 14/12/2026

### 0. Cách sử dụng tài liệu

Tài liệu này là đặc tả yêu cầu để phát triển Skill Manager, không phải báo cáo rằng backend đã được triển khai. Nguồn đối chiếu là `Skill_Manager_UI_Kit_v9.zip`: `app.js`, `scan.js`, `cloud.js`, `data.js`, `style.css`, `Skill_Manager_Prototype.html`, `Gallery.html`, thư mục `svg/`, README và báo cáo kiểm thử. Đã mở 175 trạng thái bằng Chromium và đối chiếu tên trạng thái với 175 SVG tĩnh; không phát hiện thiếu ID trạng thái trong phép đối chiếu. Phụ lục A kiểm kê từng màn và điều khiển hiển thị trong trạng thái mẫu; Phụ lục B ánh xạ từng lượt điều khiển sang hợp đồng hành vi. Mục 1–15 mô tả chức năng và chênh lệch prototype; mục 16–22 chốt các bảng quyết định, giới hạn, nguồn kỹ thuật và tiêu chí nghiệm thu chi tiết. Kết quả Chromium là kiểm kê từ các lần trước; bản 2.1 kiểm tra lại dữ liệu ZIP, ID, rule và tham chiếu tài liệu, không chạy lại toàn bộ tương tác native. Mục 22 quy định các trường hợp biên và luồng tái sử dụng popup mới được làm rõ trong tài liệu.

**Quy ước:**
- **V9:** UI hiện có và hành vi mẫu đọc được từ prototype.
- **Yêu cầu:** hành vi chuẩn khi lập trình ứng dụng thật, bao gồm những quy tắc chưa được thực thi trong prototype. Khi hai hành vi khác nhau, yêu cầu an toàn ở tài liệu này được ưu tiên; không coi fixture là thuật toán production.
- **Chốt đề xuất:** quyết định chi tiết để lấp khoảng trống mà người dùng chưa quy định riêng; áp dụng các ngưỡng và bảng quyết định mục 16–21. Các ngưỡng là mục tiêu đề xuất cần xác nhận qua kiểm thử, không phải số đo thực tế. Không tạo UI mới. Không tự ý thêm tab hoặc mở rộng phạm vi sản phẩm.
- Tên file không đuôi `.svg` trong tài liệu là mã màn hình thực tế. Ví dụ `install-review` tương ứng `svg/install-review.svg`. Cùng một màn/popup có thể được tái sử dụng ở nhiều trạng thái; 175 không phải 175 trang khác nhau.
- Tên hiển thị, đường dẫn, tác giả, số lượng, phiên bản và tài khoản trong V9 chỉ là dữ liệu mẫu. Không dùng chúng làm dữ liệu mặc định thật ngoài những cấu hình đã xác minh.

### 1. Mục tiêu, phạm vi và nguyên tắc bất biến

#### 1.1 Sản phẩm

Ứng dụng desktop quản lý **Agent Skills dạng thư mục có SKILL.md và tài nguyên đi kèm**, phục vụ Claude Code, Codex, OpenCode, Gemini CLI và các Agent tùy chỉnh được cấu hình. Người dùng có thể quản lý các Skill đã tồn tại trước khi cài ứng dụng, nhập từ máy, khám phá GitHub, cài vào nhiều Agent/Project, chỉnh sửa, xuất, sao lưu và tùy chọn đồng bộ dữ liệu cá nhân qua Google Drive. Không phải trình chạy Agent, kho MCP hay trình quản lý plugin tổng quát.

#### 1.2 Kiến trúc và giới hạn đã chốt

| Thành phần | Quyết định |
|---|---|
| Desktop | macOS ưu tiên Apple Silicon (máy M1 RAM 16 GB); Tauri 2, Rust, React/TypeScript, UI nhẹ |
| Local | SQLite quản lý metadata/chỉ mục; file system giữ gói Skill thật; chỉ mục tìm kiếm cục bộ, FTS5 là phương án triển khai |
| Marketplace | GitHub công khai là nguồn duy nhất; chỉ mục repository tuyển chọn hoặc do người dùng thêm; không đòi đăng nhập GitHub |
| Cloud | Google Drive API, `appDataFolder`, OAuth External Production, quyền `drive.appdata` + OpenID Connect `openid email profile` cho danh tính; lưu trong Drive riêng từng người dùng |
| Tài khoản | Không bắt buộc; không yêu cầu cài Drive Desktop; không có backend tài khoản hoặc máy chủ lưu trữ riêng |
| Cài đặt | Sao chép thư mục/gói Skill; không tạo symlink; nhận diện symlink đã tồn tại nhưng bảo vệ mặc định |
| UI | Tiếng Việt, ChatGPT Light; 4 trang chính, nhóm trên sidebar; tài khoản ở đáy sidebar. English hiện khóa trong V9 |
| Kết nối | Thư viện/quản lý Agent hoạt động local; tải/cập nhật GitHub và đồng bộ Drive cần mạng |
| Chi phí | Mục tiêu miễn phí trong hạn mức công khai và dung lượng tài khoản người dùng; không cam kết quota, chính sách OAuth hay lưu trữ vĩnh viễn. Kiểm tra lại chính sách trước phát hành |
| Phạm vi hiện tại | Chỉ đặc tả/UI; chưa phát triển backend, filesystem, OAuth hoặc API thật |

Không bổ sung dashboard, tag, favorite, collection, tạo Skill bằng AI, tạo Skill từ đầu, clone/duplicate như chức năng riêng, chợ thương mại, đánh giá, bình luận, chạy script, lưu API key của Agent hoặc lịch sử chat. Giữ bản riêng khi xung đột là cơ chế bảo toàn dữ liệu, không phải tính năng clone tự do.

#### 1.3 Mười nguyên tắc không được phá vỡ

1. Thư viện là bản nguồn do người dùng quản lý, bản cài là bản sao tại vị trí Agent; hai lớp không đồng nhất.
2. Quét là quan sát và đối chiếu; không tự ghi đè, di chuyển, gỡ, chạy script hoặc upload Skill mới phát hiện.
3. Một vị trí vật lý chỉ có **một nội dung hiện hành và tối đa một chủ sở hữu Skill library**; nhiều Agent có thể đọc cùng vị trí.
4. Tên hiển thị, slug `name`, nội dung và nguồn là các dữ liệu khác nhau. Không nhận diện hoặc chống trùng chỉ bằng tên.
5. Mọi cài/cập nhật/khôi phục dùng cùng bộ kiểm tra đích; kiểm tra nguồn thực tế lại ngay trước thao tác ghi, không tin cache quét cũ.
6. Tải từ Marketplace chỉ vào thư viện, không tự cài vào Agent. Đồng bộ Drive chỉ đồng bộ thư viện/hồ sơ, không tự cài vào máy mới.
7. Xóa thư viện khác gỡ cài khác xóa dữ liệu Drive; mỗi thao tác phải nêu phạm vi và hậu quả.
8. Không gửi đường dẫn máy, token, khóa API, bí mật, lịch sử Agent hoặc dữ liệu cache lên Drive. Chỉ đồng bộ nội dung đã được người dùng chấp nhận.
9. Lỗi quyền truy cập/mất mạng/phạm vi chưa quét không phải chứng cứ đã xóa. Không xóa hồ sơ dựa trên kết quả không đầy đủ.
10. Không xác nhận thành công trước khi kết quả được kiểm tra; có hủy, lỗi từng mục, sao lưu và khả năng phục hồi.

### 2. Bản đồ UI và quy chuẩn tương tác chung

| Trang chính | Vai trò | Thành phần |
|---|---|---|
| Thư viện | Danh sách Skill, nhóm, thao tác đơn/hàng loạt | Tìm, lọc, Nhập, checkbox, cài, menu, panel chi tiết, editor |
| Marketplace | Khám phá/tải/cập nhật Skill GitHub | Tìm, bộ lọc, làm mới, menu kho, danh sách, panel Tổng quan/SKILL.md/Tệp |
| AI Agents | Phát hiện Agent, quét Skill, cấu hình và quản lý bản cài | Quét, thêm Agent, phạm vi, quản lý Agent, vị trí, gỡ/xử lý |
| Cài đặt | Đồng bộ, phạm vi quét, lưu trữ, ngôn ngữ, sao lưu/khôi phục, thùng rác, nhật ký | Các dòng cài đặt và popup tái sử dụng |

#### 2.1 Điều hướng toàn cục

| Nút/điều khiển | Khi nhấn | Trạng thái/điều kiện |
|---|---|---|
| Thu gọn/mở sidebar | Chuyển sidebar icon ↔ đầy đủ; ở cửa sổ hẹp mở sidebar nổi | Không đổi trang, không xóa dữ liệu |
| Thư viện | Mở Tất cả Skill, đặt lại lựa chọn/phạm vi nhóm và bộ lọc tìm kiếm thư viện | Nếu editor chưa lưu → `discard-edit` trước khi chuyển |
| Marketplace | Mở catalog/cache; giữ tùy chọn Marketplace khi còn trong phiên | Nếu editor chưa lưu → xác nhận; không tự tải Skill |
| AI Agents | Mở danh sách Agent | Chỉ hiển thị Agent được cấu hình/nhận diện; không tự cấp quyền |
| Nhóm Skill [tên] | Lọc thư viện theo đúng ID nhóm | Số lượng là số Skill active trong nhóm, không tính bản cài hay thùng rác |
| + (Thêm nhóm) | `add-group` | Sidebar đầy đủ |
| Quản lý nhóm | `edit-group` | Chỉ nhóm người dùng, không phải Tất cả/Chưa phân nhóm |
| Cài đặt | Mở trang Cài đặt đầy đủ | Không tạo cửa sổ con riêng |
| Đăng nhập / tên và avatar tài khoản | `sync-login` hoặc `sync-account` | Đăng nhập tùy chọn, hiển thị trạng thái đồng bộ nhỏ |

#### 2.2 Quy tắc UI

- Màu trắng #FFFFFF, sidebar #FCFCFC, hover #F7F7F7, chọn #F0F0F0, viền #E8E8E8, chữ chính #212121, chữ phụ #686868, nút chính #171717. Màu cảnh báo chỉ dùng khi có ý nghĩa. Không có footer Offline/Local only thường trực.
- Danh sách compact, tên/mô tả rút gọn; ở cửa sổ hẹp có thể hiển thị tối đa hai dòng. Tooltip/accessible name giữ đầy đủ. Nút ngắn, không đưa tên Skill dài vào nhãn hiển thị; tên đường dẫn/markdown dài được wrap hoặc có vùng cuộn riêng.
- Giữ panel chi tiết trên màn rộng, hiển thị hợp lý khi hẹp; sidebar, danh sách, panel, nội dung popup cuộn độc lập. Header/footer popup giữ nút thao tác trong khung. Không yêu cầu kích thước 360px là kích thước desktop mặc định; đây là kích thước kiểm thử chống tràn.
- Checkbox nhiều lựa chọn, radio chỉ một lựa chọn trong một nhóm; checkbox chọn tất cả có trạng thái một phần. Không dùng màu sắc làm dấu hiệu duy nhất. Disabled phải có nguyên nhân bên cạnh hoặc tooltip.
- Modal: khóa thao tác nền, focus vào điều khiển hợp lệ đầu tiên, Tab/Shift+Tab giữ trong modal, đóng thì trả focus hợp lý. `Hủy`, `X` và Escape khi chưa commit không ghi dữ liệu; đối với tiến trình đang commit không hủy giữa chừng một cách phá dữ liệu. `Xong` đóng màn kết quả, `Để sau` bỏ qua mà không xóa dữ liệu, `Quay lại` giữ draft nếu còn hợp lệ. Nút `Lưu`/`Áp dụng` kiểm tra dữ liệu lại.
- Escape ngoài modal: đóng editor qua xác nhận nếu bẩn → đóng chi tiết → thu sidebar nổi → bỏ chọn tùy ngữ cảnh. Cmd/Ctrl+K focus tìm kiếm trang Marketplace hoặc Thư viện; điều hướng khỏi editor phải bảo vệ bản chưa lưu. Đang có modal thì không đổi trang bằng shortcut.
- Các thao tác nền có tiến trình có thật, không giả phần trăm; khi chưa biết tổng hiển thị dạng indeterminate. Khóa double-click/nút commit của cùng operation. Hủy trước commit; nếu đã hoàn thành một phần, kết quả liệt kê phần thành công, phần hủy và không tự tuyên bố rollback toàn bộ.
- Thông báo thường bằng toast (có nút Đóng và tự ẩn); lỗi nghiêm trọng, xác nhận xóa/ghi đè và xung đột dùng popup hiện có. Không mở popup thành công liên tục cho đồng bộ tự động. Thông báo chỉ nói kết quả đã xác minh.

### 3. Mô hình dữ liệu thống nhất

Đây là mô hình logic, không phải lệnh SQL hoặc code backend. ID bền vững, không dùng tên hiển thị làm khóa ngoại. Phiên bản dữ liệu có schema version, revision và dấu thời gian; mọi thay đổi liên quan nhất quán qua transaction hoặc nhật ký phục hồi.

| Thực thể | Trường cốt lõi | Ý nghĩa và ràng buộc |
|---|---|---|
| Skill | skill_uuid, display_name, description_override nullable, group_uuid, slug, package_hash, source_id nullable, revision, state active/trash, created_at, updated_at | Một mục thư viện; ID không đổi khi đổi tên/nhóm; có thể nhiều mục cùng slug nhưng khác nội dung nếu xác nhận |
| SkillPackage | hash, root/file index, bytes, manifest, validation status | Gói đầy đủ gồm SKILL.md và mọi tài nguyên hợp lệ; hash từ danh sách đường dẫn tương đối + nội dung byte chuẩn hóa cách biểu diễn manifest, không bỏ qua tài nguyên hoặc whitespace của file. Gói bất biến, có thể chia sẻ lưu trữ giữa mục nhưng không gộp danh tính mù quáng |
| Group | group_uuid, name, normalized_name, order, system | Mỗi Skill active thuộc đúng 1 nhóm; Chưa phân nhóm không xóa/đổi tên; Tất cả là bộ lọc ảo, không phải nhóm lưu trữ |
| Source | provider=GitHub, repository_id/canonical owner/repo, skill_dir, ref, commit_sha, package_hash, upstream_base_hash, license, requirements | Định danh nguồn ổn định theo kho và thư mục, commit chỉ phiên bản; nhánh/tag resolve sang commit bất biến trước tải. Link nguồn có thể thiếu cho Skill local |
| Agent | agent_uuid, adapter_key, display_name, local roots, detected/version, ready, capabilities | Định danh nội bộ không phụ thuộc tên; adapter biết quy tắc riêng theo phiên bản; đường dẫn máy local |
| Project | project_uuid, display_name, canonical_path (local only) | Project trùng tên vẫn khác ID; khi restore ánh xạ theo ID nguồn sang project/path máy mới |
| ScanRoot | root_uuid, agent_uuid, scope, project_uuid nullable, canonical_path, enabled, permission | Nguồn quét được cấp phép; Global tùy chỉnh cũng là nguồn riêng; không chỉ thêm vào danh sách mà bỏ qua khi quét |
| Observation | observation_uuid, physical_key, root_uuid, content_hash, candidate_slug, observed_at, scan_run_uuid, presence, safety, ownership | Kết quả đọc của lần quét, có thể cũ; không phải nguồn chân lý cho ghi file |
| PhysicalInstallation | physical_key, canonical target path, volume/file identity khi có, observed_hash, owner_skill_uuid nullable, ownership, verified_at, state | Một vị trí vật lý có đúng một trạng thái nội dung; nhiều consumer. Canonical path cần xử lý case-sensitivity, symlink, alias, Unicode theo filesystem; không suy luận chỉ bằng lowercase |
| AgentConsumer | physical_key, agent_uuid, scope, project_uuid nullable, resolution/availability | Nhiều Agent có thể đọc một bản vật lý. Unique theo physical_key + agent + scope/project, đếm vị trí và Agent khác nhau |
| InstallationHistory / DeviceProfile | device_uuid, skill_uuid/version hash, agent adapter, scope, project key + name, last confirmed, state | Hồ sơ phục hồi. Snapshot cloud chỉ gồm bản cài đang ghi nhận/đã xác minh tại thời điểm đồng bộ; không tự khôi phục tất cả bản từng gỡ. Nếu cần lịch sử từng thao tác lưu nhật ký local, không tự đưa vào bộ restore |
| CatalogRepo / CatalogEntry | repo_id, enabled, entry_id, normalized source, indexed commit, metadata, index status | Cache Marketplace local; chỉ danh sách kho/tùy chọn đồng bộ nếu người dùng đăng nhập, không cache toàn bộ |
| ScanRun | run_uuid, selected_agent_ids, root_ids, include_projects, start/end, result counts, error scopes | Phân biệt snapshot lần quét hiện tại với hồ sơ quan sát lịch sử |
| SyncAccount / SyncState | provider subject (không dùng email làm ID), device_uuid, account partition, enabled/paused, base revision/manifest, dirty queue, pending conflicts | Token ở secure store/Keychain, không đưa vào SQLite export hoặc Drive. Mỗi Google user là namespace riêng |
| ConflictBackup / LocalBackup | backup_id, loại, origin account/epoch nếu có, storage scope local/cloud, package/revision, context, created_at, original owner, restore status | Sao lưu trước thao tác thay thế; conflict backup local bền vững, bản Cloud tùy điều kiện an toàn §17.4; khóa theo account/epoch; gói có manifest/schema/hash, không token |
| EditorDraft | workspace_uuid, skill_uuid, base_hash, base_revision, draft text, dirty, recovery status | Riêng local; pin base package, không thuộc library/sync/backup xuất; giải phóng sau save hoặc discard có xác nhận |
| Operation / Log | operation_uuid, type, status, started/ended, result rows, sanitized error, retry information | UI có thể hiển thị lỗi từng mục; log local, không chứa token/bí mật/ nội dung riêng tư dư thừa |

#### 3.1 Quy tắc định danh và nội dung

- `display_name` chỉnh được, có thể trùng nếu là hai phiên bản người dùng chủ động giữ. Slug đọc từ YAML `name` của gói portable, phục vụ tên thư mục; adapter có thể dùng ID theo path hoặc namespace riêng (16.2). Description mặc định đọc YAML; mô tả chỉnh ở popup metadata là override, không sửa YAML. Nếu xóa override, hiển thị mô tả nguồn. Chỉnh sửa file SKILL.md có thể làm thay đổi slug/description gốc; giữ UUID và override.
- `same package` chỉ khi hash đầy đủ giống và định danh/ngữ cảnh không mâu thuẫn. Tên giống không đủ; hash giống nhưng nguồn/ID khác: có thể tái sử dụng bytes/bản vật lý đã xác minh, không tự nhập nhằng hai mục library hoặc chuyển owner tùy tiện. Cùng nguồn mới commit nhưng nội dung không đổi: cập nhật metadata nguồn, không đánh dấu cần cài lại nếu hash không đổi.
- Chỉ một owner tại physical installation. Khi nhận diện chính xác nội dung trùng với một Skill active, có thể tự ghi nhận liên kết cài mà không sao chép file, không tự cấp quyền mutation; nếu có nhiều ứng viên, giữ owner hợp lệ cũ hoặc áp dụng bảng 16.3. Không chọn ngẫu nhiên khi quét; nếu người dùng chủ động cài một UUID hoặc batch thì áp dụng thứ tự owner tại 16.3. Không tuyên bố cả hai Skill cùng sở hữu một bản.
- Trạng thái cài đặt được tính từ dữ liệu vị trí/consumer, không từ trường số Agent lưu cứng. Agent count là số Agent khác nhau; số vị trí là physical installations khác nhau. Consumer của nhiều Project không nhân bản vật lý. Hiển thị riêng bản cài đang tồn tại nhưng không thể xác minh, đã ngừng theo dõi, bị che bởi quy tắc ưu tiên của Agent. Nếu không xác minh được khả dụng, không tuyên bố Agent đang sử dụng.
- Khi slug thay đổi, bản cài cũ vẫn ở vị trí cũ; cập nhật phải kiểm tra đích mới, đường dẫn cũ và yêu cầu người dùng xác nhận. Không tự rename/gỡ thư mục cũ; cho phép cài slug mới và gỡ cũ riêng qua UI hiện có. Đừng suy luận bản cài chỉ từ slug hiện tại.

#### 3.2 Ma trận trạng thái

| Lớp | Trạng thái | Hiển thị/quyền thao tác |
|---|---|---|
| Thư viện | Active / Trash | Active được tìm, chọn, cài; Trash chỉ khôi phục hoặc xóa hẳn |
| Bản cài | Sẵn sàng / Đã cài đúng nội dung / Cần cập nhật / Xung đột / Chưa xác minh / Ngừng theo dõi / Không còn thấy | Dựa trên nguồn mới nhất đã xác minh; xung đột ưu tiên hơn cập nhật; bản cài tồn tại nhưng không xác minh không được ghi đè |
| Nguồn quét | Chưa quản lý / Đã liên kết / Khác nội dung / Chỉ đọc / Không hợp lệ / Cần xem xét / Không còn thấy / Chưa xác minh | Theo mục 6; không coi trạng thái bảo vệ là Skill lỗi; không có checkbox nhập cho mục không đủ điều kiện |
| Marketplace | Chưa tải / Có trên máy / Đã tải / Có cập nhật / Trong thùng rác / Bị chặn | Dựa trên library/source + nội dung quan sát; risk blocked chặn tải mới/cập nhật, không cản xem nội dung local đã có |
| Sync | Chưa đăng nhập / Chưa đồng bộ / Đang đồng bộ / Có thay đổi / Đã đồng bộ / Xung đột / Tạm dừng / Mất mạng / Cần đăng nhập lại / Lỗi quota/rate | Trạng thái tài khoản là một lớp riêng, không thay đổi trạng thái cài đặt |
| Operation | Draft → Kiểm tra → Chờ xác nhận → Chạy → Commit → Kết quả (thành công / một phần / lỗi / hủy) | Chỉ có trạng thái kết quả cuối khi đã biết dữ liệu được ghi nhận; lỗi preflight không thay đổi dữ liệu |

### 4. Thư viện — chức năng, nút và luồng

#### 4.1 Danh sách, tìm kiếm, lọc, chọn

Mã UI: `library`, `prompt-ai`, `sidebar-collapsed`, `search-results`, `empty-search`, `empty-library`, `multi-select`, `filter`.

| Nút/điều khiển | Logic chuẩn |
|---|---|
| Tìm kiếm Skill | Tìm cục bộ theo tên hiển thị, mô tả và SKILL.md; Unicode NFC, không phân biệt hoa/thường; kết hợp AND với nhóm và bộ lọc. Debounce ngắn; không gọi Internet. Xóa selection khi thay query/phạm vi/tập lọc để tránh thao tác nhầm; sort đơn thuần giữ selection (16.4) |
| Bộ lọc | Mở draft: Tất cả / Đã cài đặt / Chưa cài đặt / Cần cập nhật-xung đột; tên A–Z hoặc Z–A, thứ tự ổn định theo UUID khi bằng nhau |
| Áp dụng (lọc) | Lưu draft vào view state, cập nhật danh sách/số lượng, xóa selection khi tập lọc đổi; nếu chỉ sort thì giữ selection; Hủy giữ bộ lọc cũ |
| Chọn [Skill] | Toggle UUID, không mở panel hay cài |
| Chọn tất cả | Chọn/bỏ chọn tất cả dòng trong tập kết quả hiện tại (kể cả ngoài viewport), không vượt bộ lọc/nhóm; hiển thị partial |
| Dòng tên/mô tả | Mở `detail` cho UUID; không tự chọn checkbox |
| Cài đặt / N Agent trên dòng | Mở cài đơn; nếu có bản cài mở chế độ quản lý cài. N là số Agent khác nhau, không phải số bản sao |
| ... (Thao tác) | Mở `skill-menu` |
| Nhập | `import-source`; mặc định nhóm đang mở hoặc Chưa phân nhóm |
| Cài đặt / Xuất / Khác (toolbar chọn nhiều) | Dùng snapshot UUID đã chọn, vào `install-bulk`, `export-bulk`, `bulk-menu` |
| Bỏ chọn | Xóa selection, giữ dữ liệu và bộ lọc |
| Xóa bộ lọc (empty-search) | Xóa query, đặt trạng thái Tất cả, giữ nhóm hiện tại |
| Nhập Skill (empty-library) | Mở nhập, không tự thêm dữ liệu mẫu vào production |

Tập kết quả hiển thị không phải tập toàn bộ library; count phải đúng điều kiện lọc. Skill trong thùng rác không xuất hiện. Nếu Skill vừa bị xóa/đổi nhóm qua đồng bộ, cập nhật danh sách và đóng chi tiết khi mục không còn active.

#### 4.2 Nhóm

Mã UI: `add-group`, `edit-group`, `delete-group`, `move-group`.

| Điều khiển | Logic |
|---|---|
| Tên nhóm → Lưu | Trim; tên khác rỗng, không trùng sau chuẩn hóa, không dùng tên hệ thống; tạo UUID hoặc đổi tên trên UUID cũ. Không đổi vị trí file |
| Xóa nhóm (trong Quản lý nhóm) | Mở xác nhận. Hủy không thay đổi |
| Xóa nhóm (xác nhận) | Chuyển mọi Skill active/trash của nhóm về Chưa phân nhóm trong một giao dịch, xóa group; chuyển view về Chưa phân nhóm; không xóa Skill hoặc bản cài |
| Nhóm đích → Di chuyển | Chọn group tồn tại, áp dụng vào các UUID đã chọn, không sao chép, không sửa slug/path, xóa selection sau thành công |

#### 4.3 Chi tiết, metadata, Markdown và tài nguyên

Mã UI: `detail`, `metadata`, `markdown`, `editor`, `files`, `discard-edit`, `error-state`, `mp-library-source`.

| Nút | Logic |
|---|---|
| Đóng chi tiết | Đóng panel; không xóa selection hoặc dữ liệu |
| Sửa thông tin / Chỉnh sửa thông tin | Mở popup có Tên hiển thị, Mô tả ngắn, Nhóm. Lưu tên không rỗng và nhóm hợp lệ; ghi override riêng; Hủy bỏ draft. Đổi metadata không tự cài lại |
| Quản lý cài đặt | Mở popup cài ở chế độ manage, có lựa chọn gỡ và danh sách trạng thái theo Agent |
| Xử lý | Mở xung đột/cập nhật theo đúng vị trí, không áp dụng cho tất cả bản cài mặc định |
| SKILL.md | Mở view chỉ đọc với nội dung thực; không chạy chỉ dẫn trong Skill |
| Chỉnh sửa | Bật editor, tạo draft từ revision hiện tại |
| Lưu (editor) | Kiểm tra YAML, slug, description, gói và base hash. Nếu package hiện hành còn đúng base, commit library và đánh dấu bản cài cũ; nếu library package đã đổi hoặc mục không còn active, giữ draft và dùng `import-conflict` theo ngữ cảnh Editor (§22.1), không ghi đè. Thay đổi ở bản cài Agent độc lập không chặn lưu library; chỉ cập nhật trạng thái xung đột vị trí. Không thay file Agent |
| Quay lại chi tiết | Nếu draft bẩn → `discard-edit`; sạch → trở lại panel |
| Tiếp tục chỉnh sửa / Bỏ thay đổi | Giữ draft hoặc bỏ draft và thực hiện điều hướng đang chờ. X/ESC ở popup giữ draft |
| references/, scripts/, tệp | Mở cây tệp thật tương ứng, file text xem chỉ đọc; binary hiển thị thông tin/ mở thư mục khi thích hợp; không chạy script. Không giả tạo folder/tệp không tồn tại như fixture |
| Xem trên Marketplace | Mở đúng nguồn đã lưu trong catalog; nếu nguồn không còn, thông báo nguồn không khả dụng, vẫn giữ Skill local |
| Xuất | Mở export cho UUID hiện tại |
| Thư mục / Mở thư mục | Mở Finder tại thư mục thư viện bằng cơ chế OS; nếu bị mất hoặc mất quyền, báo lỗi. Không mở command shell hoặc chạy file |
| Xóa khỏi thư viện | Xác nhận chuyển vào thùng rác, không gỡ cài |

Validations: sử dụng YAML parser an toàn, không thực thi tag, chặn key trùng/kiểu dữ liệu sai; `name` 1–64 ký tự, chữ thường ASCII, số, gạch ngang giữa các đoạn, không `--`, khớp root gói portable; `description` không rỗng, tối đa 1024 ký tự; validation trường mở rộng theo 16.1; các trường YAML hợp lệ mở rộng phải được bảo toàn. UI V9 chỉ parser một dòng đơn giản, không coi hạn chế đó là yêu cầu từ chối YAML hợp lệ. Kiểm tra tên thư mục ngay khi validate gói, sau chỉnh slug dựng root staging đúng slug trước commit; metadata riêng không làm thay đổi nội dung package.

#### 4.4 Menu đơn và hàng loạt

`skill-menu`: Chi tiết → panel; Chỉnh sửa thông tin → metadata; Xuất Skill → export; Di chuyển nhóm → move; Mở thư mục → Finder; Xóa khỏi thư viện → delete. `bulk-menu`: Di chuyển nhóm, Gỡ cài đặt, Xóa khỏi thư viện dùng toàn bộ selection đã xác nhận. `Xong` đóng; nút không hợp lệ (không có mục, không có vị trí gỡ) không commit.

### 5. Nhập, xuất, sao lưu, thùng rác

#### 5.1 Nhập Skill local hoặc URL

UI: `import-source`, `import-preview`, `import-conflict`, `import-progress`, `import-result`, `invalid-import`, `mp-url`, `mp-url-preview`.

1. Nguồn: File ZIP (multi), SKILL.md (multi), Thư mục (multi theo khả năng OS), kéo thả. `Nhập từ URL GitHub` chuyển luồng Marketplace mục 8. `Dùng dữ liệu mẫu` chỉ dành prototype, không xuất hiện trong production. Picker native hủy thì giữ modal.
2. Tạo danh sách ứng viên trong staging. ZIP: kiểm tra archive, giới hạn kích thước giải nén/số tệp, zip-slip/path traversal, absolute path, symlink/hardlink bất thường, tên tệp trùng theo filesystem, không đọc ngoài gốc, không thực thi. Thư mục: tìm các root SKILL.md hợp lệ trong phạm vi người dùng đã chọn; không quét toàn ổ; tránh coi tài nguyên chứa SKILL.md phụ là Skill độc lập nếu không đúng gói. Chọn riêng SKILL.md: nhập file đơn; nếu cần tài nguyên cùng thư mục, yêu cầu chọn thư mục đầy đủ, không âm thầm lấy toàn thư mục chứa bí mật.
3. Preview: tên gói, Hợp lệ / trùng hoàn toàn / trùng tên hoặc cùng nguồn khác nội dung / không hợp lệ / cần xem xét. `Nhóm Skill` là nhóm đích cho bản mới. `Tiếp tục` chỉ khi có mục xử lý được hoặc cần xử lý xung đột; không áp dụng nếu không có ứng viên hợp lệ. Hủy dọn staging.
4. Trùng chính xác: bỏ qua hoặc liên kết đúng bản đã có; nếu trong Trash, ưu tiên luồng khôi phục (không tự hồi sinh bản đã xóa). Khác nội dung: `Bỏ qua Skill trùng tên` mặc định; `Thay thế bản trong thư viện` sao lưu bản cũ, chỉ thay library; `Giữ riêng dưới tên hiển thị khác` tạo UUID mới, giữ slug/nội dung, tên hiển thị có hậu tố. Lặp popup theo từng xung đột nếu có nhiều gói, không thêm màn mới. Cấm thay một mục chỉ vì trùng display_name nếu chưa xác nhận đúng mục đích.
5. `Nhập` → tiến trình → kiểm tra hash và commit từng gói an toàn; invalid/sensitive không nhập tự động. Cập nhật bản cài là trạng thái chờ, không ghi vào Agent. Kết quả số nhập, bỏ qua trùng, xung đột, lỗi/hủy theo gói; `Xong` về thư viện. V9 có thể về Tất cả sau nhập; giữ quyết định nhóm của mỗi mục mới.

#### 5.2 Xuất

UI: `export-single`, `export-bulk`, `export-progress`, `export-result`.

| Điều khiển | Logic |
|---|---|
| ZIP / Thư mục | Chọn định dạng; ZIP một gói bao nhiều Skill có thư mục riêng, thư mục xuất mỗi Skill trong root riêng; không xuất SQLite, token hay file ngoài gói |
| Vị trí xuất | Chọn/nhập đường dẫn local hợp lệ, kiểm tra quyền ghi/dung lượng; không tự ghi đè tệp cùng tên, đặt tên không xung đột hoặc xác nhận bằng popup hiện có |
| Xuất | Snapshot các package hash tại thời điểm xác nhận, kiểm tra file, xuất đầy đủ tài nguyên, ghi staging rồi hoàn tất; tên thư mục xuất không dùng display_name chưa làm sạch để tạo path |
| Hủy / Xong | Hủy trước commit dọn staging; kết quả báo file/vị trí thật và lỗi từng gói. Xong không thay library hoặc bản cài |

#### 5.3 Thùng rác, xóa và dữ liệu mồ côi

UI: `delete-skill`, `trash`, `empty-trash`, `purge-trash`.

`Xóa` chuyển mục active vào Trash, giữ UUID/package đến khi Xóa hẳn, hoặc lâu hơn nếu còn tham chiếu backup/journal (17.4); loại khỏi view/selection. Bản cài Agent giữ nguyên; AI Agents hiển thị “Không còn trong thư viện”. Quyền quản lý/gỡ dựa vào record vật lý và xác nhận phạm vi (§22.3), không phụ thuộc còn item active. Khi ở Trash, không cập nhật từ library đã xóa; muốn cập nhật phải Khôi phục trước. `Khôi phục` chuyển về active, giữ UUID, nếu nhóm mất chuyển Chưa phân nhóm; nếu xung đột ID/nội dung thì đối chiếu, không ghi đè. `Xóa hẳn` xác nhận lần hai, bỏ dữ liệu library/trash khi không còn tham chiếu backup; hồ sơ vị trí (owner null, giữ định danh vật lý, hash xác minh gần nhất, quyền quản lý và consumers; không giữ khóa ngoại active giả) và nội dung file ở Agent vẫn còn. Nếu đã bật sync, xóa active tạo tombstone/revision, xóa vĩnh viễn không có nghĩa bỏ tombstone quá sớm khiến máy cũ phục hồi ngược. Không tự xóa Cloud của người dùng nếu chưa có thao tác riêng; chỉ đồng bộ sự kiện xóa thư viện thông thường. Quét lại có thể phát hiện bản cài ngoài thư viện nhưng không tự nhập lại mục người dùng đã xóa; yêu cầu chủ động Khôi phục/Thêm.

#### 5.4 Sao lưu local và khôi phục local

UI: `backup`, `backup-progress`, `backup-result`, `restore`, `restore-review`, `restore-progress`, `restore-result`.

- Sao lưu: Thư mục lưu bản sao → kiểm tra ghi → đóng gói manifest có schema version, groups, items/packages, trash, cấu hình Agent/Project, hồ sơ cài đặt, repo preferences; đường dẫn có thể có trong backup local riêng tư, nhưng không token/API key, không tự đồng bộ backup này. Bao đầy đủ tệp cần thiết, checksum, ghi kết quả. Backup không tự sao lưu toàn ổ hoặc dữ liệu Agent.
- Chọn file sao lưu (V9: “Chọn file sao lưu mẫu”) → đọc ZIP thực và validate manifest; gói lỗi/phiên bản không hỗ trợ báo `error-state`, không thay dữ liệu. Xong/Hủy giữ nguyên.
- Gộp dữ liệu, giữ bản hiện có (mặc định): gộp theo UUID/source/hash, không overwrite phiên bản khác; dùng cơ chế giữ bản riêng nếu cần, giữ nhóm hiện tại khi trùng. Thay thế dữ liệu thư viện: xác nhận, tạo backup trước, thay active/trash/groups và cấu hình portable được chọn; không thay các bản cài thực tế trên máy.
- Cấu hình Agent/Project/path trong backup chỉ làm dữ liệu tham chiếu, không kích hoạt đường dẫn từ máy khác; giữ cấu hình hiện tại, đối chiếu thủ công tại AI Agents trước khi dùng. Repo preference có thể phục hồi; không ghi đè dữ liệu Drive ngay. Sau restore, reconcile local installations; nếu người dùng muốn cài lại dùng popup cài đặt chung.
- `Khôi phục` → staging, kiểm tra hash, transaction, rollback khi lỗi, báo số mục và mục bỏ qua. Không có file/snapshot hợp lệ không được hiển thị “khôi phục thành công”. Không tự đồng bộ cho đến khi thư viện đã kiểm chứng ổn định.

### 6. AI Agents và quét Skill có sẵn

#### 6.1 Nhận diện Agent, adapter và phạm vi

UI: `agents`, `agent-detail`, `agent-config`, `agent-custom`, `agent-unavailable`, `scan`, `scan-progress`, `scan-result`, `scan-scope`, `scan-roots`, `scan-add-root`, `scan-root-error`, `scan-remove-root`, `scan-settings`.

Danh sách Agent hiển thị tên, đường dẫn Global chính, trạng thái nhận diện/sẵn sàng, số bản cài. Phân biệt: Agent được phát hiện từ môi trường/cấu hình; có thư mục Skill đọc được; có quyền ghi và khả năng cài. Một Agent có thể được nhận diện nhưng chưa sẵn sàng cài. Không đánh dấu Agent đã cài chỉ vì thư mục tồn tại. Không cần chạy Agent để đọc Skill; nếu adapter phải hỏi phiên bản, dùng lệnh an toàn đã xác định, timeout, không gọi skill/script.

| Agent mặc định trong V9 | Global mẫu | Project mẫu |
|---|---|---|
| Claude Code | `~/.claude/skills/` | `.claude/skills/` |
| Codex | `~/.agents/skills/` | `.agents/skills/` |
| OpenCode | `~/.config/opencode/skills/` | `.opencode/skills/` |
| Gemini CLI | `~/.gemini/skills/` | `.gemini/skills/` |

Bảng trên là write-root chính V9; bảng Agent Registry đầy đủ theo tài liệu ngày đối chiếu ở 16.2. Adapter cần kiểm chứng phiên bản Agent đang cài trước khi đánh dấu khả dụng hoặc cho ghi. Không tự suy ra mọi Agent hỗ trợ cùng tên, cấu trúc thư mục hoặc cách xử lý symlink. Agent tùy chỉnh chỉ cài vào root đã được người dùng xác định; nếu chưa khai báo quy tắc Project, chỉ hỗ trợ Global, không tự đoán đường dẫn Project.

| Điều khiển | Xử lý |
|---|---|
| Quét (toolbar AI Agents) | Nhận diện lại Agent và quét Skill ở root đã cấu hình; mở tiến trình và kết quả quét. V9 gọi trực tiếp scanStart; không yêu cầu popup trùng lặp |
| Quét Skill (vùng tóm tắt) | Lần đầu quét mặc định; trên trang Agent riêng chỉ quét Agent đó và Project đã đăng ký. Sau quét ở trang tổng, nút chuyển thành Xem kết quả |
| Phạm vi quét | Mở danh sách Agent có thể quét, checkbox Project đã đăng ký; mặc định từ ngữ cảnh. Không có Agent hợp lệ → khóa Quét Skill |
| Quản lý thư mục | `scan-roots`: root mặc định và các root do người dùng thêm, hiển thị phạm vi/Agent |
| Thêm thư mục | `scan-add-root`: Đường dẫn, Agent, Global/Project; picker native hoặc nhập tuyệt đối, xác minh khả năng truy cập, canonicalize, không cho bản ghi trùng cùng root+Agent+scope. Global tùy chỉnh cũng phải được đưa vào scan thực. Dùng root đúng vai trò: Project root → adapter tìm thư mục Skill, Global root → thư mục chứa Skill |
| Bỏ thư mục (icon thùng rác) | `scan-remove-root` → Bỏ theo dõi; không xóa file/Project/Skill, giữ hồ sơ đã ghi nhận; nếu còn root khác bao phủ thì vẫn theo dõi |
| Thêm Agent | `agent-custom` có Tên Agent, Thư mục Skill (Global). Lưu tên không trống/trùng, đường dẫn hợp lệ, xác nhận quyền; không tự cấp quyền; không có đường dẫn sẵn sàng thì cấu hình nhưng đánh dấu chưa sẵn sàng |
| Cấu hình (Agent) | `agent-config`. Sửa tên cập nhật display_name trên UUID cũ. Nếu đường dẫn thay đổi và còn bản cài ở root cũ: V9 chặn đổi đến khi gỡ các bản cài; yêu cầu giữ hành vi an toàn, không ép xóa file. Cho phép giữ cấu hình cũ và đăng ký thêm root mới qua Quản lý thư mục khi adapter hỗ trợ; không remap hồ sơ cũ sang path mới |
| Quản lý (Agent) | Trang chi tiết Agent, đường dẫn và danh sách cài, kể cả mục chưa có trong library hoặc đã xóa library; phân biệt phạm vi Project/Global |
| Chi tiết (bản cài) | Mở mục library đúng owner; nếu không có owner, dùng Xem ở phần phát hiện ngoài thư viện |
| Xử lý | Mở popup xung đột cho chính vị trí/phiên bản; mục không ghi được chỉ cho xem lý do |
| Gỡ cài đặt | Mở xác nhận theo vị trí; nếu dùng chung mở `scan-install-shared`, xem mục 7 |
| Quay lại Agents | Về danh sách Agent, giữ thông tin đã ghi nhận |
| Theo dõi thư mục (Cài đặt) | Bật/tắt watcher khi ứng dụng mở; tắt không xóa cache/hồ sơ và vẫn quét thủ công hoặc xác minh đích khi cài |

#### 6.2 Khi nào quét

- Lần mở đầu: quét mặc định các root đã biết và có quyền, hiển thị tiến trình có thể hủy; chỉ mở popup kết quả khi đã có dữ liệu/hoặc người dùng yêu cầu. Người dùng có thể Để sau, thư viện vẫn dùng được. Không yêu cầu đăng nhập.
- Mở tiếp theo: kiểm tra thay đổi của root được theo dõi, invalidation khi cấu hình thay đổi. Quét thủ công có thể yêu cầu đối chiếu đầy đủ phạm vi được chọn. Không quét toàn ổ, không đi ngoài Project đăng ký.
- Trong phiên: watcher debounce/coalesce, giới hạn concurrency; khi overflow event/watch bị lỗi → đánh dấu root cần re-scan, không dựa cache mãi. Dùng mtime/kích thước như gợi ý cache, không thay thế hash khi xác minh nội dung. Các thao tác cài/gỡ của app cập nhật observation sau commit để tránh vòng lặp tự phát hiện.
- Trước mọi thao tác ghi file: bộ xác minh đích độc lập với lịch sử quét, xem mục 7. Không thể tắt quy tắc này bằng toggle watcher.

#### 6.3 Quy trình quét chuẩn

1. Tạo `scan_run_uuid`, chụp snapshot phạm vi Agent/root được chọn và quyền truy cập, lưu Project filter. Các kết quả phải thuộc run này; không trộn observation lịch sử.
2. Resolve root và canonical location; lặp các thư mục candidate trong phạm vi cho phép, phát hiện SKILL.md đúng kiểu file, kiểm tra symlink/cycle/permission và giới hạn tài nguyên. Không follow symlink ra ngoài root được cấp quyền. Plugin/system/org-managed chỉ đọc; không tự nhận quyền sở hữu.
3. Đọc metadata an toàn, tree/hash nếu cần; xác định tên hiển thị, slug, source nếu có bằng chứng, package manifest, trạng thái nhạy cảm. Không đọc hoặc upload bí mật ngoài phạm vi; file bị nghi chứa bí mật báo cần xem xét, không mặc định đồng bộ. Không dùng model AI để quét.
4. Dedup vị trí bằng physical identity/canonical path, liên kết consumer theo adapter và scope; một gói giống nhau ở hai vị trí khác nhau có hai installations nhưng gom một dòng kết quả theo nội dung/định danh đủ tin cậy. Không gom phiên bản khác nội dung chỉ vì tên giống.
5. Đối chiếu active/trash library, nguồn và owner hiện tại. Tự ghi nhận bản trùng chắc chắn (không copy) và refresh trạng thái bản cài đã theo dõi. Khi thay đổi nội dung: giữ library, cập nhật trạng thái xung đột. Nếu chọn thêm bản riêng, chuyển owner đúng nội dung mới, không giữ hai owner.
6. Chỉ đánh dấu missing khi root đã được quét thành công và có chứng cứ đích không còn tồn tại; root lỗi hoặc không nằm trong phạm vi giữ trạng thái unknown/untracked, không gỡ bản cài/hồ sơ. Kết quả hủy/partial chỉ ghi nhận các observation đã xác minh; không xử lý missing dựa trên phần quét chưa hoàn tất.
7. Cập nhật snapshot run, số Skill và số vị trí phân biệt; lỗi theo root; hiển thị kết quả, mặc định chọn ứng viên mới hợp lệ có thể nhập. Không tự nhập/đồng bộ ứng viên mới. Lần quét không thay đổi: toast nhỏ thay vì popup làm gián đoạn khi quét tự động; quét thủ công vẫn cho mở kết quả.

#### 6.4 Phân loại kết quả và nút

UI: `scan-first-launch`, `scan-discovery-progress`, `scan-results`, `scan-search`, `scan-filter-conflict`, `scan-empty`, `scan-partial`, `scan-permission`, `scan-detail`, `scan-readonly`, `scan-system`, `scan-symlink`, `scan-invalid`, `scan-sensitive`, `scan-compare`, `scan-imported`, `scan-external-changes`, `scan-external-missing`, `scan-external-unknown`, `scan-agent`.

| Trạng thái | Điều kiện | Nút và xử lý |
|---|---|---|
| Chưa quản lý | Có gói cá nhân hợp lệ, đọc được, chưa có active owner tương ứng, đủ quyền adopt và an toàn theo 16.3 | Checkbox; Xem mở chi tiết; Thêm vào thư viện copy toàn gói vào library, link các vị trí đã xác minh; không cài lại |
| Đã liên kết | Đích hiện hành đúng owner/hash hoặc đã xác minh trùng chính xác | Không checkbox nhập; Xem → Mở thư viện; không tạo bản mới |
| Khác nội dung | Cùng slug/nguồn hoặc owner nhưng hash khác; chưa đủ căn cứ khẳng định là cùng phiên bản | Xem → popup đối chiếu thư viện/bản máy; Thêm bản riêng tạo UUID mới và link vị trí hiện hành; chuyển owner khỏi bản cũ; Quay lại giữ file |
| Chỉ đọc | Plugin/builtin/system/tổ chức/đích symlink được bảo vệ | Xem metadata, SKILL.md nếu được phép; không nhập, cập nhật, gỡ, chỉnh đích hoặc follow link ngoài root |
| Không hợp lệ | Thiếu SKILL.md, YAML/metadata sai, gói cấu trúc lỗi | Xem lý do; không nhập/cài; người dùng sửa bên ngoài rồi quét lại |
| Cần xem xét | Phát hiện file nhạy cảm, tài nguyên không được phép hoặc nguy cơ | Không tự nhập/đồng bộ; chỉ xem metadata và nội dung đã được lọc an toàn; không tiết lộ bí mật trong preview/log |
| Không còn thấy | Root quét thành công và đích đã mất | Gỡ liên kết cài hiện tại khỏi trạng thái active (giữ lịch sử), giữ library; không tự khôi phục file |
| Chưa xác minh | Lỗi truy cập, root/đích chưa đủ chứng cứ | Giữ trạng thái cũ có đánh dấu; không tự xóa hay ghi đè; Quét lại |

Nếu một nhóm kết quả có nhiều vị trí với trạng thái khác nhau, quyết định quyền nhập/ghi theo từng vị trí. Nút Thêm vào thư viện/Thêm bản riêng nêu rằng người dùng cho phép quản lý các vị trí cá nhân đủ điều kiện đã liệt kê (§22.2); không áp dụng cho vị trí ngoài selection hoặc protected. Chỉ nhập từ vị trí cá nhân hợp lệ đã kiểm tra, không vô tình copy bản protected; chỉ link những vị trí đã xác minh đúng hash. Hiển thị cảnh báo/chi tiết các vị trí còn lại. Nếu Skill tương ứng trong Trash, yêu cầu khôi phục hoặc quyết định chủ động, không tự phục hồi khi quét.

| Nút trên popup | Xử lý |
|---|---|
| Tìm kiếm | Tên Skill hoặc Agent trong kết quả run hiện tại; không quét lại hay đổi dữ liệu |
| Trạng thái | Tất cả hoặc 8 loại trên; giữ lựa chọn đã có nếu mục vẫn đủ điều kiện |
| Chọn Skill mới đang hiển thị | Toggle các ứng viên new hợp lệ trong **kết quả đang lọc**, giữ selection ở mục bị ẩn; footer số tổng đã chọn phải minh bạch |
| Chọn từng Skill | Toggle candidate key, không chọn protected/conflict/unknown/missing |
| Xem dòng | Mở chi tiết; conflict mở compare; Quay lại khôi phục query/filter/selection draft |
| Xem SKILL.md | Mở/ẩn nội dung đã đọc an toàn; không chạy chỉ dẫn |
| Thêm vào thư viện (N) | Revalidate gói/đích, copy snapshot hợp lệ, link vật lý; không upload tự động Skill chưa được chấp nhận; nếu sync đã bật, áp dụng quy tắc lọc bí mật và thông báo dữ liệu sẽ được đồng bộ. Nếu mục thay đổi trong lúc xem, không tự nhập bản mới ngoài quyết định của người dùng |
| Để sau | Đóng popup; lưu observation đã xác minh, không copy gói mới, có thể mở Xem kết quả sau |
| Chi tiết (lỗi quyền) | Hiển thị root/path/lý do; Quay lại giữ kết quả partial |
| Quét lại | Yêu cầu quyền hoặc người dùng sửa cấu hình nếu cần, chạy lại đúng phạm vi đang xử lý; không tự reset bộ lọc sang quét toàn bộ |
| Phạm vi quét (rỗng) | Mở scope để chọn lại; nếu có dữ liệu nhưng lọc rỗng, Xóa bộ lọc thay vì quét lại |
| Xem kết quả (thay đổi ngoài app) | Mở kết quả cập nhật từ run có thay đổi; Để sau giữ thông báo/observation, không tự overwrite |

### 7. Cài đặt, cập nhật và gỡ — cơ chế duy nhất dùng chung

UI: `install-single`, `install-bulk`, `install-project`, `install-review`, `scan-install-review`, `install-destination-conflict`, `install-progress`, `install-result`, `update-conflict`, `uninstall`, `scan-install-shared`, `agent-unavailable`, `error-state`, `scan-cloud-review`, `sync-restore-destination-conflict`.

#### 7.1 Chọn đầu vào và lập kế hoạch

| Điều khiển | Hành vi |
|---|---|
| Checkbox Agent | Chọn nhiều Agent sẵn sàng; Agent chưa nhận diện/không hỗ trợ scope khóa và ghi lý do. Nếu Agent đã cài đúng hash, vẫn cho xem kết quả/đối chiếu, không copy lại |
| Global | Dùng root cài Global hợp lệ của từng adapter; nếu có nhiều root, ưu tiên root cài đã cấu hình, không chọn tùy tiện từ root chỉ đọc |
| Project | Nhập/chọn đường dẫn Project mới, xác thực scope và adapter, canonicalize và kiểm tra quyền. Không sao chép đường dẫn từ máy khác. Nếu Project mới được người dùng chọn cho cài, ghi nhận Project local để theo dõi |
| Tiếp tục | Kiểm tra có ≥1 Agent, scope, path hợp lệ, library UUID active và gói đủ điều kiện; mở review, lập plan cho tổ hợp Skill×Agent đã chọn |
| Quay lại | Trở về bước chọn, giữ lựa chọn/path; tạo lại plan khi đổi đầu vào |
| Gỡ cài đặt (chế độ manage) | Chuyển popup gỡ đúng các UUID, không dùng selection Agent cài để tự gỡ |
| Áp dụng (review) | Có ≥1 mục an toàn để cài mới hoặc liên kết bản đã tồn tại chưa được ghi nhận. Cập nhật file hiện có chỉ qua `update-conflict` và `UPDATE_APPLY` (§7.4), không thực hiện bằng nút Áp dụng của review cài đặt. Nếu tất cả xung đột/không xác minh/đã liên kết và không có hành động, khóa; Quay lại hoặc Xong/Đóng theo popup hiện có |

Đích được resolve theo adapter, scope và slug hợp lệ; không ghép path dựa trên display_name. Nếu nhiều Agent dùng cùng physical path, gom vào một thao tác vật lý. Trước review và ngay trước commit phải lấy **trạng thái nguồn hiện hành**, gồm nội dung, owner, quyền, symlink, policy; cache/ledger chỉ là dữ liệu phụ để xác định lịch sử. Việc kiểm tra lại không phụ thuộc đã quét lần đầu hay chưa.

#### 7.2 Ma trận quyết định preflight

| Điều kiện đích | Kết quả review | Hành động được phép |
|---|---|---|
| Đích chưa tồn tại, root sẵn sàng, package hợp lệ | Sẵn sàng | Copy mới một lần, ghi owner và consumer sau khi xác minh |
| Đích đã tồn tại, đúng package/hash và owner | Đã có bản cài | Bỏ qua copy; cập nhật consumer nếu cần, không đổi owner |
| Đích đúng hash, chưa có owner | Trùng nội dung / cần liên kết | Ghi nhận owner/consumer nếu xác định duy nhất, không copy |
| Đích đúng hash, owner là UUID khác | Trùng nội dung / dùng chung vị trí | Giữ owner đã xác minh; thông báo bản hiện có thuộc Skill nào; không gán hai owner. Nếu không cần liên kết mới thì chỉ bỏ qua |
| Cùng đích và cùng hash trong một batch | Dùng chung | Chọn một owner ổn định theo 16.3 (owner hợp lệ, source xác minh, sau cùng UUID theo thứ tự byte), copy một lần, link consumer tương ứng; không tăng số bản vật lý |
| Cùng đích nhưng khác hash trong một batch | Xung đột vị trí | Chặn cả nhóm, không lấy mục đầu/cuối làm bản thắng tự động; các đích khác vẫn xử lý được |
| Đích có nội dung khác, cùng owner và biết bản cài cũ | Cần cập nhật hoặc Xung đột | Chặn trong plan cài/restore; xử lý riêng bằng `update-conflict` từ Chi tiết/Quản lý cài đặt hoặc AI Agents; chỉ `UPDATE_APPLY` được thay bản cài đã xác nhận |
| Đích có nội dung khác/owner khác/nguồn ngoài | Xung đột | Chặn; cho xem/giữ bản đang cài hoặc nhập bản riêng qua scan compare; không tùy tiện thay Skill khác định danh |
| Đích/root chưa xác minh, mất quyền, thay đổi symlink, protected | Chưa xác minh / Không thể cài | Chặn; sửa cấu hình/quét lại; không lấy cache cũ để cho phép |
| Đầu vào mất hoặc không active, gói không hợp lệ, Project sai | Không thể cài | Chặn mục; không thực thi |

Nếu plan có N dòng Agent nhưng chỉ M physical destinations, kết quả phải phân biệt số vị trí mới, số liên kết và số mục bỏ qua; không đếm M=N mặc định. “Dùng chung” chỉ khi cùng nội dung đã xác minh, không dùng tên/slug đơn thuần. Cùng hash trên các đường dẫn vật lý khác nhau vẫn cần copy riêng nếu người dùng chọn các đích đó.

#### 7.3 Thực thi, thay đổi trong lúc cài, hủy

1. Chụp package hash và revision đầu vào; khóa operation theo physical target. Tạo staging cùng volume, kiểm tra hash nguồn và các tệp. Không chạy script.
2. Kiểm tra lại trực tiếp canonical identity, trạng thái đích, owner và hash **sau staging và ngay trước publish**; so với plan. Nếu khác → đánh dấu “Vị trí đã thay đổi / xung đột”, không ghi; các đích độc lập có thể tiếp tục. Tránh TOCTOU bằng primitive no-replace/atomic publication và điều kiện kiểm tra phù hợp hệ điều hành; khóa nội bộ không đủ bảo vệ tiến trình ngoài app. Khi không đảm bảo an toàn, từ chối thay thế.
3. Cài mới không overwrite; nhánh cập nhật riêng §7.4 có xác nhận và tạo backup bền vững trước. Publish staging, kiểm tra kết quả và journal giao dịch file + database. Một failure không làm hỏng gói/metadata cũ. Nếu app crash giữa file và DB, lần mở sau reconcile journal/đích; không tự coi thao tác thành công.
4. Sau commit, ghi PhysicalInstallation, AgentConsumer, trạng thái source/library, cập nhật cache từ dữ liệu đã xác minh và hồ sơ thiết bị local. Không tạo hai bản ghi owner cùng physical key. Nếu chỉ link bản tồn tại, không thay file/mtime.
5. Hủy trước commit dọn staging; hủy giữa batch dừng trước đích tiếp theo, báo số đã commit; không tuyên bố tất cả bị hủy. Nếu commit đang diễn ra, hoàn thành hoặc rollback an toàn trước khi đóng. Không để nút Hủy làm mất kết quả đã ghi.
6. `install-result`: mỗi dòng Skill/Agent/scope/đích, lý do: cài mới, liên kết, đã có bỏ qua, cần cập nhật (chưa ghi), xung đột, lỗi, hủy; kết quả cập nhật chỉ xuất hiện khi caller là `UPDATE_APPLY`. `Xong` đóng. Trạng thái library lấy từ kết quả đã kiểm tra chứ không tăng count theo click.

#### 7.4 Cập nhật bản cài, xử lý xung đột

- Khi library package hash đổi sau editor/import/Marketplace/sync: chỉ đánh dấu bản cài cũ cần cập nhật nếu đích vẫn là bản cũ đã biết; nếu đích bị chỉnh độc lập thì xung đột. Thay đổi mô tả hiển thị/nhóm không đổi hash package nên không cần cài lại.
- `Xử lý` mở `update-conflict` đúng vị trí vật lý. **Giữ bản đang cài:** giữ file/owner, không sửa library, giữ chỉ báo khác nội dung nếu library vẫn khác; không làm như đã cập nhật. **Thay bằng bản thư viện (sao lưu trước):** chỉ cho khi cùng owner/identity hợp lệ, có quyền, gói mới đã xác minh, thông báo mọi Agent đọc chung vị trí bị ảnh hưởng; sau backup thành công mới thay bản cài; với bản unmanaged xác nhận phạm vi quyền một lần theo §22.2. **Hủy thay đổi/Hủy:** không thay file. Nếu vị trí dùng chung protected/owner khác, không cho thay tự động, dùng scan/đối chiếu.
- Phiên bản cài cũ có thể là bản sao backup; không xây UI lịch sử phiên bản nâng cao. Backup ghi chú context để phục hồi an toàn qua cơ chế restore hiện có. Không tự động cập nhật tất cả máy từ Marketplace hoặc Drive. Backup tự động được quản lý theo 17.4; không có UI lịch sử phiên bản nâng cao.

#### 7.5 Gỡ cài

- Gỡ đơn/hàng loạt mở `uninstall`, chọn từng vị trí Global/Project. `Gỡ bỏ` khóa nếu không có vị trí được chọn. Bản cài có physical path dùng nút “Quản lý vị trí …” mở xác nhận `scan-install-shared`; cần gom đường dẫn trùng để chỉ xóa một lần. Không sử dụng đường dẫn hiện tại của Agent để suy ra lại đích cũ nếu cấu hình đã đổi.
- Trước gỡ, xác minh owner/đích hiện hành, quyền và nội dung. Nếu bị thay thế ngoài app: cảnh báo và không xóa bản khác; với bản mồ côi không owner, chỉ cho gỡ khi identity/hash và quyền vẫn đúng record đã xác minh theo §22.3; người dùng xử lý xung đột. Protected/symlink không tự xóa đích. Nếu đã mất và xác minh được: chỉ dọn liên kết hiện hành, ghi kết quả bỏ qua.
- Gỡ vị trí dùng chung: popup liệt kê mọi Agent/Project bị ảnh hưởng; `Gỡ bản cài mẫu` là nhãn prototype, production thực hiện gỡ sau xác nhận. Một file vật lý xóa/move-to-safe-trash một lần và loại các consumer tương ứng; các vị trí khác cùng Skill vẫn giữ.
- Gỡ cài không xóa library, không xóa các bản trên máy khác, chỉ thay hồ sơ thiết bị hiện tại. Nếu một Agent không muốn dùng Skill nhưng chung thư mục, không thể “gỡ riêng” file cho Agent đó; chỉ dùng cơ chế disable của adapter nếu có hỗ trợ đã xác minh (không thêm tính năng disable riêng trong V9).

### 8. Marketplace GitHub

#### 8.1 Nguồn dữ liệu và lập chỉ mục

Nguồn duy nhất là GitHub, không dùng ClawHub/SkillsMP/Skills.sh. V9 seed 4 repo `anthropics/skills`, `openai/plugins`, `vercel-labs/agent-skills`, `github/awesome-copilot`; nội dung/path trong seed là ví dụ chưa xác minh thực tế. Danh mục thật chỉ chấp nhận các root Agent Skill hợp lệ, không nhập plugin/MCP/config khác. Lập chỉ mục từ repository công khai đã đăng ký, không search code toàn GitHub với giả định không cần xác thực. Nhà phát triển xác minh repo và chính sách GitHub trước phát hành.

- Catalog initial có thể đóng gói snapshot metadata nhẹ; refresh repo theo cache/revision, lấy tree và SKILL.md cần thiết, không tải toàn bộ repo mỗi lần tìm. Chỉ mục tìm kiếm local theo tên, mô tả, nguồn, nội dung SKILL.md đã cache. Không cần AI. Phân loại từ metadata/quy tắc từ khóa, nếu không rõ → Khác; không gắn nhãn Agent tương thích khi chưa xác minh.
- Đọc GitHub theo hạn mức public, conditional requests/cache, xử lý paginated/truncated trees, timeout và cancellation. Không bypass rate limit hoặc yêu cầu token của người dùng. Nếu endpoint yêu cầu xác thực thì báo không hỗ trợ trong kiến trúc hiện tại. Không cam kết quota số cố định; thực hiện retry/cache và Standard Tier theo 17.1, 18.
- Source identity dùng repo identity + skill directory, version dùng commit SHA + package hash; không coi date hoặc GitHub Stars là version/chất lượng. License phải đối chiếu cấp file/thư mục/repo; public không đồng nghĩa được tái sử dụng. Yêu cầu/API/phụ thuộc chỉ hiển thị theo nguồn, không cam kết miễn phí của dịch vụ bên ngoài.

#### 8.2 Trang Marketplace và chi tiết

UI: `marketplace`, `mp-search`, `mp-filter`, `mp-filtered`, `mp-empty-search`, `mp-empty-catalog`, `mp-collapsed`, `mp-detail`, `mp-content`, `mp-files`, `mp-file-preview`, `mp-already-saved`, `mp-library-source`, `mp-cached`.

| Nút/điều khiển | Logic |
|---|---|
| Tìm kiếm Marketplace | Tìm catalog cục bộ theo từ khóa; nếu có query, mặc định ưu tiên khớp tên/độ liên quan. Không gọi GitHub theo từng phím. Reset trang hiển thị về 20 mục, đóng chi tiết không còn phù hợp |
| Bộ lọc Marketplace / Bộ lọc đang dùng | Draft Danh mục, Trạng thái, Sắp xếp. Danh mục: Tất cả/Coding/Nội dung/Prompt AI/Thiết kế/Nghiên cứu/Văn phòng/Khác. Trạng thái: Tất cả/Chưa tải/Đã tải/Có cập nhật/Trong thùng rác/Có trên máy. Sắp xếp: Mặc định/Mới cập nhật/Tên A–Z |
| Đặt lại (popup) | Reset draft, chưa áp dụng; Áp dụng commit filter, Hủy giữ cũ |
| Chip [lọc] × / Xóa lọc | Bỏ một filter hoặc tất cả filter/sort, giữ từ khóa ở toolbar; `Xóa bộ lọc` trong empty-search xóa cả query. Không xóa repo/cache |
| Làm mới danh mục | Chỉ mục các repo enabled, hiển thị progress (`mp-refreshing`), giữ cache cũ nếu lỗi, kết thúc toast (`mp-refreshed`). Không tải/cập nhật Skill library tự động |
| Thao tác Marketplace (...) | `mp-menu`: Nhập từ URL GitHub, Quản lý kho Skill, Kiểm tra cập nhật |
| Hiển thị thêm | Tăng giới hạn mỗi 20 kết quả cục bộ; không thay filter/query; nếu chưa đủ index thì ghi rõ dữ liệu chưa đầy đủ |
| Xem dòng Skill | Mở detail; nếu trùng display name, hiện nguồn để phân biệt |
| Tổng quan | Mô tả, đường dẫn nguồn, commit/version, ngày cập nhật thực, danh mục, license, dependencies, tương thích và bảo mật; chưa biết hiển thị chưa xác minh, không đánh dấu an toàn mặc định |
| SKILL.md | Xem nội dung nguồn ở commit đã chọn, chỉ đọc |
| Tệp | Danh sách tài nguyên; chọn file text mở preview, binary hiển thị thông tin; không chạy script/remote HTML |
| Thông tin nguồn GitHub | Popup nguồn repo/path/commit; cho xem URL, mở ngoài nếu có hành động link hợp lệ, không tự tải |
| Đóng chi tiết Marketplace | Đóng panel; giữ tìm kiếm/lọc |
| Chi tiết (cảnh báo cache) | Mở lỗi mạng/rate và hướng dẫn retry |
| Quản lý kho (empty catalog) | Mở repo list; Làm mới danh mục nếu có repo enabled |

#### 8.3 Trạng thái tải, nguồn và cài đặt

| Trạng thái hiển thị | Nút dòng / panel | Điều kiện và kết quả |
|---|---|---|
| Chưa tải | Tải / Tải vào thư viện | Kiểm tra nguồn/version, license/risk và local dedup; tải gói vào library, không cài |
| Đã tải | Đã tải / Mở thư viện | Mở đúng UUID library; không tải lại |
| Có cập nhật | Cập nhật / Cập nhật Skill | Xác nhận bản nguồn mới, kiểm tra thay đổi local; thay library sau backup và đánh dấu bản cài cần cập nhật |
| Trong thùng rác | Trong thùng rác / Khôi phục Skill | Mở `mp-trash` và yêu cầu Khôi phục, không tạo bản trùng |
| Có trên máy | Có trên máy / Xem Skill trên máy | Mở `scan-marketplace-existing`; cùng nội dung đã xác minh → nhận diện/link và thêm thư viện nếu cần, không download; khác nội dung → đối chiếu, không tự coi đúng phiên bản GitHub |
| Bị chặn | Bị chặn / khóa tải | Mở lý do chặn `mp-blocked` nếu bấm trên dòng; không thêm file. Bản đã tồn tại trong library vẫn xem local được |

Thứ tự xác định và hành động chính tuân theo bảng 16.5, gồm active/upstream update, trash, observation, risk và trạng thái cache. Risk block ngăn tải/cập nhật, không ngăn xem library đã có. Nếu chỉ trùng slug mà chưa xác minh nguồn/hash, hiển thị “Có trên máy” kèm lý do chưa xác minh; không khẳng định đã tải chính nguồn đó. UI dùng popup hiện có để xem khác biệt và chọn lưu riêng hoặc xem bản hiện có.

#### 8.4 Quản lý kho và nhập URL

UI: `mp-menu`, `mp-repos`, `mp-add-repo`, `mp-remove-repo`, `mp-url`, `mp-url-preview`, `mp-url-empty`, `mp-invalid-url`, `mp-source`.

| Nút | Logic |
|---|---|
| Quản lý kho Skill | Danh sách repo, enabled, số Skill đã index, trạng thái; không lộ credential |
| Checkbox repo | Bật/tắt nguồn trong danh mục, refresh khi cần; không xóa Skill đã tải hoặc cài |
| Thêm repository → URL repository → Thêm kho | HTTPS GitHub repo công khai, không credentials/query/hash không cần thiết; chuẩn hóa owner/repo, chống trùng repo identity, resolve repo thật và kiểm tra tồn tại/quyền; invalid/không public hiển thị lỗi trong popup. Thêm xong tạo index hoặc trạng thái chờ index |
| Xóa kho (icon) → Xóa kho (confirm) | Bỏ nguồn khỏi catalog; giữ package local, source provenance, bản cài, không xóa repository GitHub |
| Nhập từ URL GitHub | Dùng cho Marketplace hoặc popup Nhập thư viện. Chấp nhận repo hoặc đường dẫn tree/blob hợp lệ tới Skill; resolve ref/branch có dấu slash và commit thực, tìm root SKILL.md đúng phạm vi; không theo URL arbitrary sang dịch vụ khác |
| Xem trước | Liệt kê Skill tìm thấy (repo/path/tên/trạng thái), cho chọn hành động theo từng mục; nếu không tìm thấy báo rỗng, không tạo Skill giả |
| Tải / Cập nhật / Đã tải tại preview | Cùng dispatcher ở 8.3, không thêm đường xử lý khác |
| Xong/Hủy | Đóng popup, không tự tải hoặc xóa kho khi chưa xác nhận |

#### 8.5 Tải và cập nhật an toàn

UI: `mp-review`, `mp-download`, `mp-validating`, `mp-saved`, `mp-failed`, `mp-blocked`, `mp-duplicate`, `mp-trash`, `mp-updates`, `mp-update`, `mp-update-conflict`, `mp-updated`, `mp-network-error`, `mp-rate-limit`.

- Kiểm tra cập nhật: yêu cầu làm mới dữ liệu nguồn của các Skill library có source đang theo dõi (nếu repo tắt, không tự index/tải; cập nhật khi người dùng bật hoặc truy cập chủ động). Liệt kê số mục có commit/hash mới, từng `Cập nhật`. V9 chỉ kiểm catalog cache; production phải phân biệt “kiểm tra mới” và “kết quả từ cache”, không nói đã kiểm tra online nếu không truy cập.
- Tải: resolve commit bất biến, xác minh manifest và tài nguyên nằm trong root Skill, giới hạn kích thước, file path, kiểm tra license/phụ thuộc/script. Chưa đối chiếu license hoặc có script → `mp-review`, checkbox “Tôi đã xem xét và muốn tiếp tục”; `Xem thông tin nguồn` vào source; `Quay lại` về review, không tự tick. Gói không an toàn/vi phạm policy → block, không cho bypass bằng checkbox.
- `Tải Skill` → staging download → validate → đối chiếu library/Trash và máy mới nhất → lưu package + source vào nhóm Chưa phân nhóm. Cùng source/hash đã tồn tại → mở/khôi phục bản phù hợp; cùng tên nhưng khác nguồn → `mp-duplicate`, `Lưu riêng` với tên phân biệt, không đổi slug để né xung đột cài đặt. `Hủy` không ghi đè.
- Cập nhật: so sánh library hash với upstream_base_hash và hash nguồn mới. Nếu library chưa sửa và nguồn mới hợp lệ, xác nhận Cập nhật. Nếu đã sửa local hoặc source mới có cảnh báo, checkbox “Đồng ý thay thế sau khi sao lưu” / “Tôi đã xem xét nguồn mới”, khóa nút đến khi chấp nhận; backup toàn gói cũ trước khi thay (không chỉ SKILL.md). Nếu nguồn mới cùng hash, chỉ cập nhật metadata. Không tự ghi đè bản cài; đánh dấu theo mục 7.4.
- `mp-saved/mp-updated`: Tiếp tục khám phá đóng popup; Mở thư viện chuyển đúng UUID. `mp-failed`: Thử lại tạo request mới và xác minh lại, giữ library cũ/cache. `mp-blocked`: Xong đóng.
- Mất mạng, lỗi kết nối, rate: cache vẫn xem được; các nút tải/refresh đưa tới popup phù hợp; Thử lại tôn trọng thời gian chờ, không reset trạng thái mạng giả như fixture; Hủy đóng. Không tự chuyển sang dịch vụ khác hoặc yêu cầu API key.

### 9. Tài khoản và đồng bộ Google Drive

#### 9.1 Phạm vi và lưu trữ

UI tích hợp tài khoản ở cuối sidebar, toàn bộ quản lý trong Cài đặt. Không có tab Đồng bộ riêng. Người dùng chỉ cài Skill Manager; OAuth desktop mở trình duyệt hệ thống, dùng project OAuth External Production, scope lưu trữ và nhận diện tối thiểu theo 17.1. Nhà phát triển cấu hình OAuth một lần, người dùng cấp quyền bằng tài khoản riêng; không yêu cầu Drive Desktop hay API key. Việc phát hành rộng rãi cần kiểm tra chính sách OAuth và hạn mức thực tế, không giả định Personal Mode phù hợp nhiều người.

| Đồng bộ vào Drive cá nhân | Chỉ lưu local |
|---|---|
| Library active (metadata, UUID, nhóm, source provenance, package bytes đầy đủ đã chấp nhận), manifest/revision/tombstone cần thiết, repo preferences, ngôn ngữ portable | SQLite đang hoạt động, cache/index, scan observations, log, editor draft, token/keychain, API key, lịch sử Agent, đường dẫn tuyệt đối/volume ID, permission, watcher roots và Project mappings của từng máy |
| Hồ sơ thiết bị: UUID, tên hiển thị, danh sách Skill/bản cài đã xác minh, Agent adapter key, Global/Project, project UUID + tên, package hash nếu cần tái lập đúng bản | Path và trạng thái file thực của thiết bị hiện tại; metadata hệ thống nhạy cảm; các bản cài phát hiện nhưng chưa được quản lý hoặc chưa được chấp nhận đồng bộ |

Drive appDataFolder lưu manifest metadata, immutable packages theo hash, revisions/hồ sơ thiết bị và conflict backup đã được phép đồng bộ theo §17.4; bản sao riêng local, draft, journal, log và secret không upload. Tên file logic không giả định file system thông thường hoặc atomic rename đa file. Package upload một lần theo hash trong từng account, không cross-user dedup. Chỉ tải package khi cần khôi phục; đồng bộ metadata nhẹ nếu hash không đổi. Không sync raw SQLite. Dữ liệu đồng bộ không chứa bí mật nằm trong file Skill: preflight kiểm tra file nhạy cảm/secret, chặn upload gói có nguy cơ, hiển thị cảnh báo hiện có. Không sửa/cắt tài nguyên một cách âm thầm rồi coi hash vẫn giống.

#### 9.2 Đăng nhập và thiết lập lần đầu

UI: `sync-signed-out`, `sync-login`, `sync-authorize`, `sync-auth-error`, `sync-first-new`, `sync-first-existing`, `sync-first-result`, `sync-library`, `sync-account`, `sync-settings`.

| Điều khiển | Logic |
|---|---|
| Đăng nhập (sidebar/Cài đặt) | Mở modal giải thích quyền và tùy chọn dùng không cần tài khoản |
| Tiếp tục với Google | Mở trình duyệt hệ thống OAuth desktop (PKCE/state, callback được bảo vệ); không nhập mật khẩu trong app; token lưu Keychain; hủy/lỗi không thay đổi local |
| Để sau | Đóng, vẫn dùng local |
| Tài khoản mới / Tài khoản đã có bản đồng bộ / Mô phỏng lỗi đăng nhập | Chỉ các nút test trong `sync-authorize`, không xuất hiện production. Sau OAuth thật, ứng dụng tự xác định có manifest hợp lệ hay không, hoặc lỗi, không cho người dùng giả chọn dữ liệu |
| Thử lại (auth error) | Chạy OAuth lại sau lỗi, không dùng token lỗi |
| Tự động đồng bộ (lần đầu) | Tùy chọn chạy khi ứng dụng mở và có thay đổi/mạng; bật không tự upload trước khi xác nhận thiết lập |
| Bắt đầu đồng bộ (tài khoản mới) | Kiểm tra account và manifest; tạo dữ liệu Drive riêng từ library đã chấp nhận, ghi snapshot baseline/hồ sơ hiện tại sau xác minh |
| Khôi phục thư viện (đã có) | Hợp nhất library local và Drive theo quy tắc 9.3; không thay đường dẫn/cài Skill; conflict phải giải quyết trước commit |
| Để sau (thiết lập) | Giữ tài khoản nếu đã đăng nhập, đồng bộ tạm dừng, không upload dữ liệu |
| Về thư viện | Mở library đã xác minh sau sync lần đầu |
| Khôi phục cài đặt | Mở luồng chọn thiết bị ở 10; chỉ sau khi package thư viện đã sẵn sàng |
| Quản lý (Cài đặt) / tài khoản sidebar | `sync-account`: tên, email, trạng thái; các nút đồng bộ, thiết bị, khôi phục, cài đặt, đăng xuất |
| Cài đặt đồng bộ | Điều hướng Cài đặt, không thêm trang |

**Tài khoản khác hoặc workspace đổi nguồn:** sử dụng quy tắc §17.1 và §22.5. Không tự upload hoặc áp dụng dữ liệu Drive trước xác nhận. Nút Bắt đầu đồng bộ/Khôi phục thư viện xác nhận đúng account và snapshot đã trình bày; X/ESC/Để sau giữ nguyên dữ liệu local, tạm dừng. Không dùng token/cache/baseline/queue account cũ. Đây là quy tắc yêu cầu khi phát triển, không phải hành vi đa account đã được kiểm thử trong V9.

#### 9.3 Cơ chế đồng bộ hai chiều (đặc tả, không code)

Dùng ba trạng thái cho cùng UUID: B = bản chung đã đồng bộ thành công, L = bản local hiện tại, R = bản Drive mới nhất. So sánh payload chuẩn hóa và hash toàn gói; trạng thái xóa là tombstone, không suy ra từ request lỗi hoặc manifest biến mất. So sánh cả metadata và payload; các field không thuộc phạm vi sync không tham gia diff. Với gói mới chưa có B, cùng UUID/hash hoặc cùng nguồn/hash có thể liên kết nếu không mâu thuẫn; khác identity thì giữ hai mục, không dựa tên. Không làm mất dữ liệu khi hợp nhất lần đầu.

| So sánh | Kết quả |
|---|---|
| L = R | Giữ một phiên bản, không upload lại bytes |
| L = B, R khác B | Nhận thay đổi R (kể cả xóa đã xác minh); không ghi đè bằng L cũ |
| R = B, L khác B | Đẩy thay đổi L lên Drive; nhận revision mới |
| L và R thay đổi khác nhau ở các Skill khác nhau | Hợp nhất theo từng UUID, giữ cả thay đổi |
| L và R khác B, cùng Skill, package/source khác | Xung đột nội dung; dùng modal compare, không auto last-write-wins. Metadata hợp nhất từng field theo 17.2 |
| Xóa một phía, phía kia chưa sửa | Áp dụng tombstone, đưa library vào Trash local; không gỡ bản cài |
| Xóa một phía, phía kia sửa | Xung đột; mặc định giữ bản còn tồn tại, cho chọn trạng thái xóa rõ ràng |
| Drive không truy cập được / dataset đột ngột biến mất | Lỗi, giữ local và baseline; không coi toàn bộ là xóa |

Metadata nhóm/repos hợp nhất theo ID ổn định, tránh rename biến thành xóa rồi tạo nhóm khác. Nếu xóa nhóm đồng thời với Skill chuyển vào nhóm, chuyển Skill sang Chưa phân nhóm (không mất Skill); nếu cùng nhóm bị đổi tên khác nhau hoặc repo preference mâu thuẫn, chọn quy tắc xác định có thể giải thích/giữ lựa chọn local và thông báo, không làm mất nội dung. Áp dụng bảng hợp nhất từng field tại 17.2: sửa field khác nhau giữ cả hai; sửa cùng field ưu tiên L ở máy thực hiện merge, lưu bản thua trong conflict backup (log chỉ ghi ID); group/repo tombstone xử lý theo quy tắc riêng. Không dùng last-write-wins theo timestamp. Repo cache và path local không sync.

**Trình tự:** kiểm tra account/network/quota → đọc manifest/revision mới nhất → lập plan → download package cần thiết vào staging, kiểm tra hash → xử lý xung đột → chuẩn bị manifest mới và package bất biến → kiểm tra phiên bản/nhánh thay đổi lại trước công bố → commit theo cơ chế nhất quán được xác minh của Drive và local journal → xác minh manifest/gói mới → cập nhật baseline/last sync → toast. Không hứa atomic transaction đa file qua Drive; yêu cầu giao thức immutable multi-head tại 17.2, không dùng file latest ghi đè làm nguồn duy nhất. Không xóa phiên bản/tombstone còn được thiết bị tham chiếu. Nếu không thể chứng minh an toàn, ngừng và báo xung đột/lỗi. Đóng app/mất mạng giữ dirty queue và trạng thái pending; retry có backoff, không retry vô hạn dồn request.

#### 9.4 Popup xung đột và quản lý bản sao

UI: `sync-conflict`, `sync-conflict-compare`, `sync-conflict-delete`, `sync-conflict-multiple`, `sync-conflict-backups`, `sync-data`.

| Nút | Logic |
|---|---|
| Xem đối chiếu / Ẩn đối chiếu | Hiện/ẩn tên/mô tả/nhóm/nguồn, file manifest và SKILL.md hai phía; chỉ đọc; báo tài nguyên thay đổi, không lộ secret; nếu bên xóa hiển thị rõ trạng thái xóa |
| Giữ cả hai bản (mặc định) | Giữ UUID đang làm việc, tạo UUID mới cho bản còn lại với hậu tố phân biệt; không tự gán các bản cài cũ cho bản mới nếu hash không khớp |
| Giữ bản còn tồn tại | Khi xóa/chỉnh sửa đồng thời, giữ nội dung còn tồn tại, sao lưu quyết định |
| Giữ bản trên máy / Giữ bản đã lưu | Chọn L hoặc R có chủ đích; sao lưu bản bị thay, không tự ghi vào Agent |
| Giữ trạng thái xóa trên máy/Drive | Chọn tombstone; backup nội dung còn tồn tại để phục hồi, library vào Trash, giữ bản cài thực |
| Áp dụng | Lưu lựa chọn cho xung đột hiện tại, chuyển mục kế tiếp nếu có; chưa commit cho đến khi tất cả được giải quyết và dữ liệu được kiểm tra lại. Nếu revision thay đổi, yêu cầu xem lại lựa chọn lỗi thời |
| Hủy/X/Escape | Bỏ draft quyết định chưa commit, giữ dữ liệu và trạng thái chờ đồng bộ |
| Bản sao xung đột (N) | Vào danh sách backup thuộc đúng account/epoch đang đăng nhập; dedup local/cloud theo backup ID, hiện nguồn lưu, thời điểm, khả dụng; không trộn account |
| Khôi phục bản sao | Đọc bản local đã xác minh hoặc tải bản Drive thuộc đúng account/epoch; kiểm tra quyền, manifest và hash; tạo UUID mới, không overwrite/cài; lỗi giữ nguyên backup. Sau Cloud reset, bản local cũ chỉ phục hồi bằng picker Khôi phục local §17.4 |
| Quay lại/Xong | Trở về Quản lý dữ liệu hoặc đóng |

#### 9.5 Trạng thái, lỗi, tạm dừng, đăng xuất, xóa Cloud

UI: `sync-pending`, `sync-progress`, `sync-success`, `sync-offline`, `sync-quota`, `sync-expired`, `sync-reauth`, `sync-error`, `sync-rate`, `sync-pause`, `sync-paused`, `sync-resume`, `sync-signout`, `sync-delete`.

| Điều khiển hoặc trạng thái | Hành vi |
|---|---|
| Tự động đồng bộ (Cài đặt) | Debounce sau thay đổi đã commit; chạy khi mở app nếu pending và có mạng. Tắt tự động không xóa dữ liệu, vẫn Đồng bộ ngay. Nếu đang paused, toggle không tự resume |
| Đồng bộ ngay | Nếu chưa login → login; paused → xác nhận Tiếp tục; lỗi → popup tương ứng; sẵn sàng → sync. Chỉ một operation/account/instance tại thời điểm; thao tác lặp gom pending |
| Đang đồng bộ → Hủy | Hủy trước commit hoặc chờ điểm an toàn; giữ dirty queue. Không xóa cloud/local |
| Có thay đổi / Đã đồng bộ | Status ở tài khoản/Cài đặt; Đã đồng bộ chỉ khi baseline khớp dữ liệu đã xác minh; thành công toast nhỏ, không mở modal thường trực |
| Mất mạng | Giữ local, mở thông tin khi người dùng thao tác, Để sau hoặc Thử lại; tự động thử khi có mạng nếu enabled |
| Hết quota | Dừng upload mới, hướng dẫn giải phóng dung lượng Drive hoặc backup local; không tự xóa gói khác; giữ pending và thử lại sau |
| Hết phiên | Đăng nhập lại → `sync-reauth`; xác thực đúng account, không reset library hoặc merge account khác |
| Rate limit / lỗi dịch vụ | Hiển thị lý do, Thử lại sau thời gian chờ; lỗi không xóa dữ liệu, không hiện success giả |
| Quản lý dữ liệu | Hiện số Skill đã lưu, hồ sơ, dung lượng nếu đọc được, backup xung đột; không bịa dung lượng |
| Tạm dừng đồng bộ → Tạm dừng | Dừng sync tương lai, xử lý operation đang chạy tại điểm an toàn; giữ Drive/local và pending |
| Tiếp tục đồng bộ → Tiếp tục | Đối chiếu ba chiều mới, không đẩy local mù; xử lý xung đột |
| Đăng xuất → xác nhận Đăng xuất | Ngắt token local/phiên, dừng sync và watcher mạng, giữ local và Drive, dữ liệu chưa sync vẫn local. Không xóa hồ sơ thiết bị/Drive |
| Xóa dữ liệu đã đồng bộ | `sync-delete` yêu cầu checkbox Tôi hiểu...; khóa nút trước xác nhận. Tạo reset marker kỹ thuật trước, xóa payload thuộc phạm vi dữ liệu app của account hiện tại theo 17.3, không đụng file Drive khác; không xóa local hoặc bản cài. Tạm dừng đồng bộ và ghi nhận epoch/reset để máy khác không tự phục hồi dữ liệu đã xóa; nếu xóa partial/lỗi báo chính xác. Khi resume yêu cầu xác nhận tạo dataset mới hoặc hợp nhất lại; không tự upload lại ngay |

Không có cơ chế đảm bảo lưu trữ vĩnh viễn hoặc đăng nhập không bao giờ hết hạn. Backup local vẫn là phương án phục hồi độc lập.

### 10. Hồ sơ thiết bị và khôi phục cài đặt hàng loạt trên máy mới

UI: `sync-devices`, `sync-rename-device`, `sync-remove-device`, `sync-restore-select`, `sync-restore-agents`, `sync-restore-project`, `sync-restore-multi-project`, `sync-restore-mapping-error`, `sync-restore-review`, `sync-restore-multi-review`, `scan-cloud-review`, `sync-restore-destination-conflict`, `sync-restore-progress`, `sync-restore-result`.

#### 10.1 Quản lý thiết bị

| Nút | Logic |
|---|---|
| Quản lý thiết bị | Hiện từng hồ sơ Drive (device UUID, display name, số Skill riêng, số vị trí/consumer), phân biệt thiết bị hiện tại; không coi profile remote là trạng thái live |
| Đổi tên thiết bị | Chỉ máy hiện tại, tên không rỗng; đổi tên trên device UUID cũ, cập nhật pending sync; không dùng tên làm identity |
| Xóa hồ sơ (máy khác) | Xác nhận chỉ xóa snapshot hồ sơ/đánh dấu tombstone device; không xóa library, không gỡ cài từ xa và không khẳng định thu hồi OAuth thiết bị đó. Nếu máy cũ sync trở lại, nhận biết hồ sơ bị xóa, không tự hồi sinh nếu chưa được chấp nhận |
| Khôi phục (máy khác) | Mở wizard hiện có ở bước chọn Skill, dùng device UUID; nếu hồ sơ không tồn tại, báo và về danh sách |
| Xong | Đóng modal |

Mỗi profile là ảnh chụp các bản cài đã ghi nhận lúc đồng bộ, không phải công cụ remote management. Người dùng muốn cài lại các Skill đã dùng ở máy cũ, nên default chọn Skill **có trong hồ sơ cài đặt cuối cùng**, không tự cài mọi bản từng gỡ. Skill chỉ lưu library nhưng chưa cài vẫn có thể cài từ Thư viện. Nếu cần phục hồi bản đã xóa thư viện, khôi phục Trash/backup trước, không tự tạo bản thiếu package.

#### 10.2 Quy trình ba bước (không thêm màn chính)

**Bước 1 — Chọn hồ sơ và Skill (`sync-restore-select`)**

- Thiết bị nguồn: chỉ hồ sơ máy khác; trùng tên hiển thị thì thêm dấu phân biệt, chọn theo UUID. Đổi thiết bị reset selection và ánh xạ Project của phiên wizard cũ, không reset cấu hình thật.
- Gom records theo Skill UUID; hiển thị tên và Agent đã ghi nhận, mặc định chọn tất cả mục hồ sơ. Checkbox từng Skill, chọn tất cả/partial; đếm số Skill duy nhất, không đếm theo số Agent.
- `Tiếp tục` khóa nếu không chọn Skill. Không tải hay cài ở bước này. `Hủy` đóng, giữ library.

**Bước 2 — Agent và Project (`sync-restore-agents`, `sync-restore-multi-project`)**

- Hiện Agent có trong profile của các Skill đã chọn; map theo adapter key và cấu hình trên máy mới, không dựa tên hoặc path cũ; custom theo 17.5. Mặc định chọn Agent đã nhận diện/sẵn sàng. Agent chưa sẵn sàng khóa và ghi rõ lý do. Có thể thoát về AI Agents để cấu hình rồi mở restore lại.
- Chỉ hiển thị Project cần cho các records/Agent còn được chọn; một trường path riêng cho mỗi project UUID nguồn, tên trùng vẫn có trường riêng và dấu phân biệt. Nhập/chọn thư mục mới bằng picker native. Bỏ trống = chủ động bỏ qua Project đó, không dùng path cũ hoặc cài nhầm vào Global.
- Nếu hai Project nguồn được ánh xạ vào cùng canonical root, V9 chặn và chỉ rõ hai dự án; không tự gộp. Path tương đối, không quyền, root không phù hợp hoặc path traversal → lỗi ngay khi `Xem trước`. Nếu Project root tồn tại hợp lệ nhưng chưa có thư mục Skill con, được tạo thư mục con theo adapter ở bước cài sau khi xác nhận.
- `Quay lại` giữ các lựa chọn hợp lệ; `Xem trước` tạo plan mới. Có thể xem review với toàn bộ mục bỏ qua để biết lý do; nút commit khóa nếu không có hành động an toàn.

**Bước 3 — Xem trước (`sync-restore-review`, `sync-restore-multi-review`, `scan-cloud-review`)**

- Resolve từng record theo profile → Skill UUID/library package → Agent → scope → Project mapping; kiểm tra package sẵn sàng. V9 cài bản library hiện hành; yêu cầu giữ quy tắc đó và ghi rõ nếu version/hash khác ảnh chụp máy cũ. Không ngầm hạ phiên bản. Nếu người dùng cần đúng bản lịch sử, chỉ phục hồi package đã lưu qua backup hiện có, không tải một bản không xác minh từ GitHub.
- Bỏ record lặp và phân nhóm theo physical target. Áp dụng nguyên vẹn ma trận mục 7: sẵn sàng, dùng chung cùng nội dung, đã có cùng nội dung cần liên kết, đã liên kết bỏ qua, cùng đích khác nội dung bị chặn, mất quyền/chưa xác minh, Agent chưa nhận diện, không được chọn, không có package trong library, Project chưa ánh xạ.
- Review gom tên Skill một lần, dưới là từng Agent/Global/Project và trạng thái. Tổng số vị trí vật lý, consumer/link và mục bỏ qua phải phân biệt. Nếu hai mục cùng đích khác nội dung, hiển thị `sync-restore-destination-conflict` và không cài cả hai. Có thể Quay lại chọn một trong hai.
- `Cài đặt hàng loạt`: cho phép nếu có ít nhất một cài mới hoặc liên kết đúng nội dung chưa ghi nhận; V9 hiện chỉ enable khi có Sẵn sàng, cần thống nhất điều kiện với cài đặt thông thường. Đây là điều chỉnh trạng thái nút, không thêm màn. Nếu chỉ có mục đã liên kết, kết quả “đã có” và không cần commit. Không tự cập nhật bản cài khác nội dung.
- Trước ghi, revalidate nguồn thực tế ở mỗi physical target (kể cả vừa scan). Dùng cùng engine cài đặt, không triển khai thuật toán thứ hai cho Cloud. Chỉ ghi mapping mới khi người dùng đã xác nhận và vị trí hợp lệ; mapping path chỉ local.
- Progress/Hủy theo mục 7.3. Kết quả có số vị trí đã cài, link mới, bỏ qua/lỗi/hủy và lý do mỗi mục. `Quản lý Agent` mở AI Agents để xem trạng thái máy này; `Xong` đóng. Lần đồng bộ tiếp theo mới cập nhật profile máy hiện tại. Không sửa profile máy nguồn do quá trình khôi phục.

#### 10.3 Ví dụ đầu cuối

Máy A có Prompt Engineer tại một thư mục chung Codex/OpenCode, một bản riêng Claude Code, và UI Designer trong Project Website. Sau sync: một Skill UUID có các consumer/record phù hợp, kèm project UUID và tên, không có path A. Máy B đăng nhập, hợp nhất library, quét thấy đã có Prompt Engineer đúng hash ở root chung nhưng chưa liên kết; ở bước restore chọn Codex/OpenCode/Claude, map Website sang path B hoặc bỏ trống. Kết quả: link bản chung một lần, thêm consumer cần thiết, cài Claude riêng nếu đích trống; Website chỉ cài nếu path mới hợp lệ. Nếu một Skill khác đã chiếm đích, chặn và giữ nguyên nội dung đó. Không bao giờ cài lại chỉ vì profile A có nhiều record Agent.

### 11. Cài đặt hệ thống và các điều khiển còn lại

| Khu vực UI | Điều khiển | Hành vi |
|---|---|---|
| Tài khoản và đồng bộ | Đăng nhập/Quản lý, Tự động đồng bộ, Đồng bộ ngay, Quản lý thiết bị, Quản lý dữ liệu | Mục 9–10; phần tùy chọn authenticated chỉ hiện khi đã đăng nhập |
| Quét Skill | Theo dõi thư mục, Quản lý (Phạm vi quét) | Mục 6; bật/tắt watcher, thay danh sách root local |
| Lưu trữ (`storage`) | Thư mục thư viện → Thay đổi → nhập đường dẫn → Lưu | Chọn thư mục local hợp lệ, quyền ghi, dung lượng, không trùng/lồng thư mục Agent hoặc cloud sync folder không an toàn; chuẩn bị copy/migration, kiểm tra toàn vẹn và cập nhật đường dẫn sau commit. Không xóa nguồn cũ trước xác minh. Khi lỗi, giữ đường dẫn cũ, báo lỗi; V9 chỉ thay chuỗi mẫu |
| Giao diện (`language`) | Thay đổi → Tiếng Việt / English → Xong | Tiếng Việt active; English disabled và ghi chưa triển khai theo V9. Khi phát triển hỗ trợ tiếng Anh cần bộ chuỗi đầy đủ, không bật nút trước khi hoàn thiện; đây không phải yêu cầu thay UI hiện tại |
| Dữ liệu | Sao lưu, Khôi phục, Mở thùng rác | Mục 5 |
| Hệ thống (`logs`) | Xem nhật ký lỗi → Xong | Hiển thị thời gian, loại thao tác, kết quả và lỗi đã làm sạch; chỉ đọc, không gửi tự động hoặc thêm nút export log ngoài UI V9. Nếu không có, hiển thị trống |

Cài đặt app, metadata, thư mục quét và trạng thái local tồn tại sau khi thoát/mở lại trong bản thật; prototype reset fixture khi refresh không phải yêu cầu production. Không cần background daemon thường trực khi app đóng. Các đường dẫn mẫu của V9 không được cài cứng theo tên máy/người dùng.

### 12. Các luồng liên thông và thứ tự ưu tiên

| Sự kiện | Thư viện | Bản cài/AI Agents | Marketplace | Đồng bộ |
|---|---|---|---|---|
| Nhập ZIP/file/folder hợp lệ | Thêm hoặc xử lý conflict | Không cài tự động | Cập nhật trạng thái nếu xác minh source | Pending nếu sync enabled và gói an toàn |
| Quét thấy bản trùng chính xác | Không tạo UUID mới | Link owner/consumer sau xác minh | Có thể chuyển từ Có trên máy sang Đã tải nếu đã có provenance | Chỉ profile thay đổi, không upload package lại |
| Quét thấy Skill mới | Chưa quản lý đến khi Thêm | Observation; không coi là bản do app sở hữu | Có trên máy nếu match candidate | Không sync ứng viên chưa nhập |
| Thêm Skill đã cài | Copy gói vào library | Link vị trí hiện hành, không cài lại | Source chỉ gắn khi xác minh | Đồng bộ gói được chấp nhận và profile |
| Chỉnh metadata | Đổi tên/mô tả/nhóm | Không đổi package/cần cập nhật chỉ vì metadata | Source không đổi | Sync metadata |
| Lưu SKILL.md / cập nhật nguồn | Package/revision mới | Đánh dấu update hoặc conflict, không overwrite | Theo dõi upstream_base_hash | Sync nội dung mới; máy khác nhận library mới nhưng không tự cài |
| File cài thay đổi bên ngoài | Giữ bản library | Xung đột/đối chiếu, có thể thêm bản riêng | Không tự nhận là phiên bản GitHub mới | Không upload file ngoài app chưa được chấp nhận |
| Gỡ bản cài | Giữ library | Xóa đúng physical location/consumer sau xác minh | Không đổi trạng thái Đã tải | Profile máy hiện tại thay đổi |
| Xóa library | Trash | Giữ file, có thể quản lý ở Agent | Trong thùng rác | Tombstone active, không tự gỡ máy khác |
| Khôi phục Trash | Active UUID cũ | Reconcile liên kết theo hash | Đã tải/Có cập nhật theo nguồn | Revision phục hồi |
| Xóa kho Marketplace | Không đổi Skill đã tải | Không đổi | Bỏ index nguồn | Sync repo preference, không xóa source của Skill đã lưu |
| Đăng xuất/tạm dừng Cloud | Không đổi | Không đổi | Không đổi | Dừng sync, giữ data/pending |
| Xóa dữ liệu Cloud | Không đổi | Không đổi | Không đổi | Reset dataset có xác nhận, tạm dừng và ngăn upload lại vô tình |

**Thứ tự ưu tiên quyết định khi có mâu thuẫn:** an toàn/quyền người dùng → trạng thái nguồn/đích được xác minh mới nhất → quyết định rõ ràng của người dùng trong đúng ngữ cảnh → metadata hồ sơ → cache/heuristic. Không để cache ghi đè dữ liệu nguồn. Không dùng flag UI để chứng minh đã cài file. Không thực hiện hành động phá hủy từ source không xác minh.

#### 12.1 Luồng sử dụng lần đầu

Mở ứng dụng → quét có thể hủy → kết quả → Thêm vào thư viện các Skill hợp lệ đã chọn hoặc Để sau → Thư viện. Nếu có Skill chưa được quản lý, AI Agents vẫn cho xem. Người dùng có thể Nhập/Tải Skill mới, chọn Agent và review cài đặt; preflight luôn chạy. Đăng nhập Google là lựa chọn riêng, không bắt buộc để hoàn tất onboarding.

#### 12.2 Luồng dùng hàng ngày

Thư viện → tìm/lọc/nhóm → xem hoặc chỉnh sửa → cài mới/xử lý bản cũ → kết quả. Quét lại khi có thay đổi; không bật popup không cần thiết. Marketplace chỉ refresh khi người dùng chủ động hoặc cache cần cập nhật theo chính sách đã cấu hình; không auto-install. Cloud nếu bật tự động chỉ đồng bộ dữ liệu đã commit, không tự áp dụng xung đột phá dữ liệu.

#### 12.3 Luồng đổi máy

Cài Skill Manager → có thể quét máy mới ngay → đăng nhập cùng Google account → hợp nhất library từ Drive → chọn profile máy trước → chọn Agent/Project → review chống trùng → cài/link vị trí phù hợp → kết quả → cập nhật profile máy mới. Agent chưa cài hoặc Project chưa ánh xạ vẫn giữ Skill trong library để dùng sau.

### 13. Hợp đồng giữa UI và lớp nghiệp vụ (không triển khai API/backend)

Tách view state và dữ liệu nguồn. UI chỉ gửi command có định danh, scope và version đã chọn; không tự sửa hồ sơ file/Agent chỉ dựa trên click. Lớp nghiệp vụ trả kết quả typed, UI hiển thị bằng các trạng thái đã có.

| Nhóm tác vụ logic | Đầu vào tối thiểu | Kết quả phải trả về UI |
|---|---|---|
| List/search/filter | page/group/filter/query/sort, cursor | rows, total, selection validity, empty reason |
| Save group/metadata | UUID, draft, expected revision | updated record / validation error / conflict |
| Read/edit package | UUID, file relative path, draft, expected hash | safe preview / new hash / validation/conflict |
| Import inspect / commit | sources, target group, per-candidate decision, plan revision | candidates, validation, conflict, per-item import result |
| Export / backup / restore | UUIDs or dataset manifest, target, format, restore mode | progress, artifact path, hash, failures and rollback state |
| Detect Agents / scan | adapter IDs, roots, project flag, run ID | observations, physical/consumer counts, partial errors, scope, changed flags |
| Adopt discovered Skill | candidate/physical ID, expected hash, decision | library UUID, linked positions, skipped/protected reason |
| Plan install / restore | Skill UUID/hash, target Agent/scope/project, profile if relevant | plan ID/revision, physical targets, action/reason per row, safe action count |
| Commit install/update | plan ID + expected revisions, selected confirmations | final revalidation, installed/linked/skipped/error/cancel result, affected Agents |
| Uninstall | physical IDs, expected identity/hash, confirm impact | removed/kept/conflict, affected consumers, library retained |
| Catalog refresh/search | repo IDs/enabled, filters | cached/current state, catalog entries, errors/rate retry |
| Download/update source | source ID/commit, user license/risk acceptance, local expected hash | validation, saved UUID, conflict/blocked, source revision |
| OAuth / account | provider, nonce/state, account subject | authorized/canceled/expired/error, selected account namespace |
| Sync plan/commit | account subject, local revision, base/remote revision, conflict choices | diff/conflicts, pending/committed revision, errors, retry hints |
| Device profile / restore | device UUID, selected Skill keys, target mapping | selected profile, validated plan, restore result |
| Delete Cloud / local trash | exact namespace/UUID, confirmation, expected revision | scope-specific result, tombstone/reset status; never success if partial failure unreported |

#### 13.1 Chuẩn phản hồi lỗi cho UI

| Nhóm lỗi | Màn dùng lại | Hành động |
|---|---|---|
| Trường bắt buộc, path/URL/name không hợp lệ | Inline alert trong popup hiện tại | Sửa rồi thử lại, giữ draft |
| Skill/Agent không tồn tại hoặc không sẵn sàng | `error-state`, `agent-unavailable`, review reason | Đóng, về cấu hình/quét lại |
| Trùng hoặc thay đổi nội dung | `import-conflict`, `scan-compare`, `update-conflict`, `mp-duplicate`, `sync-conflict` theo nguồn | Không overwrite; lựa chọn đúng phạm vi |
| Quyền, protected, symlink | `scan-permission`, `scan-detail`, review reason | Giữ observation/backup, không xóa; không yêu cầu quyền toàn ổ mặc định |
| Gói lỗi/không an toàn/nhạy cảm | `invalid-import`, `scan-invalid`, `scan-sensitive`, `mp-blocked` | Chặn; đọc lý do, sửa nguồn ngoài app |
| Mạng/rate/quota/auth | `mp-network-error`, `mp-rate-limit`, `sync-offline`, `sync-quota`, `sync-expired`, `sync-reauth`, `sync-rate` | Cache/local vẫn hoạt động; retry hợp lệ |
| Lỗi trong operation, disk full, hủy | Progress → Result hoặc `error-state` | Liệt kê phần đã commit, phần giữ nguyên; retry chỉ mục thất bại, không làm trùng |
| Dữ liệu thay đổi sau review | Popup review/conflict/error hiện có | Tính lại plan, xác nhận lại nếu hành động đã thay đổi; không dùng quyết định cũ |

Không thêm trang xử lý lỗi riêng. Nội dung lỗi phải ngắn gọn bằng tiếng Việt: chuyện gì xảy ra, mục nào bị ảnh hưởng, dữ liệu nào được giữ, người dùng có thể làm gì tiếp theo. Không hiện stack trace, secret, access token trong UI thông thường.

### 14. Yêu cầu chất lượng và tiêu chí nghiệm thu

#### 14.1 UI/UX

- 4 trang chính, sidebar và layout V9 giữ nguyên; không thêm banner/footer cố định, không thừa cột thông tin. Giữ ngôn ngữ tiếng Việt nhất quán, thuật ngữ Skill/Agent/Project/Global/Marketplace như V9.
- Kiểm tra mọi trạng thái trong Phụ lục A trên desktop 1440×900, 1280×800, 1100×650, 850×600, 700×550, 480×500, 360×480; đo overflow ngang, biên popup/footer, overlap nút, text clipping, focus và khả năng cuộn. Đây là mục tiêu kiểm thử cần chạy cho bản app, không phải chứng nhận production từ SVG.
- Thử tên tiếng Việt/Anh 200–400 ký tự, chuỗi không khoảng trắng, path dài, nhiều Agent/group/Project/Skill, nội dung Markdown/file lớn, popup lỗi nhiều dòng. Mọi thao tác chính vẫn tiếp cận được; nội dung rút gọn có cách xem đủ. Kiểm tra tab/focus, Enter/Escape, trạng thái disabled, lựa chọn nhiều, ngăn double-submit và popup chưa lưu.
- Không dùng nội dung mô phỏng/test account, đường dẫn cá nhân, phần trăm giả hoặc chữ “mẫu” ở production. Những nhãn test cần thay bằng dữ liệu/nút đúng vai trò nhưng không phải thiết kế thêm màn.

#### 14.2 Ma trận kiểm thử chức năng bắt buộc khi triển khai

Các ca sau là tiêu chí nghiệm thu, **chưa được chạy trên backend thật**. Dùng fixture có thể kiểm tra UI trước, nhưng kết quả thật cần filesystem sandbox, adapter versions, network mock/real test account, concurrency và macOS WebKit.

| ID | Ca kiểm thử | Kết quả mong đợi |
|---|---|---|
| AC01 | Khởi động chưa đăng nhập, hủy quét | Vẫn dùng library, không tạo dữ liệu giả/cài file |
| AC02 | Quét root của 3 Agent dùng chung | Một physical location, nhiều consumer, count đúng |
| AC03 | Chỉ quét Codex, tắt Project | Chỉ kết quả run đó, giữ hồ sơ lịch sử Agent khác |
| AC04 | Thêm root Global tùy chỉnh | Root được quét thực sự; bỏ theo dõi không xóa file |
| AC05 | Tắt watcher rồi cài | Preflight độc lập vẫn hoạt động |
| AC06 | Root mất quyền hoặc scan partial/hủy | Không đánh dấu mất file sai, giữ unknown |
| AC07 | Skill plugin/system/symlink ra ngoài root | Chỉ đọc/chặn, không follow/ghi/xóa |
| AC08 | Skill có file nhạy cảm | Không auto-import/upload, không lộ bí mật preview/log |
| AC09 | Import nhiều ZIP, một gói path traversal | Gói nguy hiểm bị chặn, gói hợp lệ xử lý riêng |
| AC10 | Trùng hash và identity | Không tạo package/library trùng ngoài quyết định rõ ràng |
| AC11 | Cùng tên khác nội dung/nguồn | Popup, giữ riêng/giữ bản cũ; không overwrite |
| AC12 | Đổi tên hiển thị, đổi nhóm | UUID, slug và hash file không đổi, không đánh dấu update |
| AC13 | YAML hợp lệ nhiều dòng/field mở rộng | Đọc/lưu hợp lệ theo chuẩn, không hỏng field |
| AC14 | Sửa SKILL.md rồi Escape/đổi trang | Popup bảo vệ draft, không mất dữ liệu ngoài xác nhận |
| AC15 | Thay slug rồi cài | Đích mới được kiểm tra, path cũ giữ đúng hồ sơ |
| AC16 | Thêm Skill được phát hiện có nhiều vị trí | Copy library một lần, link đúng các vị trí, không reinstall |
| AC17 | Bản cài ngoài app đổi nội dung, chọn Thêm bản riêng | Bản cũ giữ library, physical owner chuyển đúng, không hai owner |
| AC18 | Cài trước lần quét đầu, đích đã có nội dung khác | Chặn và giữ nguyên file |
| AC19 | Cache báo missing, ngoài app vừa tạo đích trước commit | Kiểm tra nguồn mới nhất, chặn overwrite |
| AC20 | Cache báo present, ngoài app vừa thay nội dung hoặc mất quyền | Không tin cache, báo conflict/unknown |
| AC21 | Đích có cùng hash chưa có owner | Tạo liên kết đã xác minh, không copy/không đổi mtime |
| AC22 | Đích đúng hash đã có owner khác UUID | Giữ một owner, không tạo ledger trùng; báo dùng chung/đã có |
| AC23 | Batch hai nội dung khác cùng đích | Chặn cả nhóm, đích độc lập khác vẫn hợp lệ |
| AC24 | Batch cùng hash chung root nhiều Agent | Một copy vật lý, đúng consumer |
| AC25 | Hai thao tác đồng thời đích trống | No-replace/guard; tối đa một thành công; không ghi đè |
| AC26 | Thay đổi đích/symlink giữa staging và commit | Dừng an toàn; không ghi ngoài root |
| AC27 | Update cùng owner nhưng file bị sửa sau review | Hủy quyết định cũ, xác nhận lại, backup trước thay |
| AC28 | Hủy giữa batch, crash giữa file và DB | Kết quả partial/journal recovery, không success giả |
| AC29 | Gỡ shared installation | Hiện đủ Agent bị ảnh hưởng, xóa một vị trí, vị trí khác giữ |
| AC30 | Xóa library đã có bản cài | Trash, bản cài vẫn quản lý; purge không gỡ Agent |
| AC31 | Xuất folder/ZIP, trùng tên đích, disk full | Không overwrite ngoài xác nhận, kết quả trung thực |
| AC32 | Backup/restore gộp và thay thế | Giữ UUID hợp lệ, backup an toàn, không tự thay bản cài |
| AC33 | Đổi thư mục thư viện rồi lỗi copy | Đường dẫn và file cũ nguyên vẹn |
| AC34 | GitHub cache không mạng, tìm kiếm | Tìm local; tải/refresh báo lỗi, không reset cache |
| AC35 | Repo URL sai, private, ref chứa slash, tree truncated | Validate/resolve đúng hoặc báo lỗi, không tạo gói giả |
| AC36 | Tắt/xóa repo đang có Skill local | Library/source provenance/bản cài giữ |
| AC37 | Download gói có script/chưa rõ license | Review trước tải, không thực thi; blocked không bypass |
| AC38 | Marketplace Skill đã có trên máy, nội dung khác | Đối chiếu, không tuyên bố đúng phiên bản GitHub |
| AC39 | Upstream update sau chỉnh local | Xác nhận và backup toàn gói trước thay library, không tự cài |
| AC40 | Đăng nhập account mới/đã có/hủy/expired | Phân nhánh đúng, không mất local, token không vào backup |
| AC41 | Đổi Google account | Không upload data account cũ tự động, namespace riêng |
| AC42 | Chỉnh chỉ local hoặc chỉ remote | Ba chiều giữ thay đổi đúng, không ghi đè bản mới |
| AC43 | Hai máy chỉnh hai Skill khác | Hợp nhất cả hai |
| AC44 | Hai máy chỉnh cùng Skill | Compare, giữ cả hai hoặc bản đã chọn, backup |
| AC45 | Một máy xóa, máy khác chỉnh | Mặc định giữ bản còn tồn tại, có tombstone rõ ràng |
| AC46 | Nhiều conflict, hủy trước commit | Không áp dụng dở dang; lần sau diff lại |
| AC47 | Remote thay đổi giữa review và commit | Phát hiện revision, không commit lựa chọn đã cũ |
| AC48 | Mất mạng/quota/rate/mất manifest | Giữ local/pending, không coi dataset bị xóa |
| AC49 | Tạm dừng/đăng xuất | Không sync, local và remote giữ |
| AC50 | Xóa cloud rồi máy khác sync | Không tự hồi sinh dữ liệu; xác nhận reset mới |
| AC51 | Hai hồ sơ thiết bị cùng tên | Phân biệt UUID, restore đúng máy |
| AC52 | Hai Project trùng tên khác ID | Ánh xạ riêng, đường dẫn nguồn không được upload |
| AC53 | Hai Project cùng canonical path đích | Báo mapping error; không cài |
| AC54 | Project bỏ trống hoặc Agent thiếu | Skip đúng record, không cài Global thay thế |
| AC55 | Restore chỉ có bản cần liên kết | Cho commit link hoặc tự ghi nhận qua xác minh, không cài lại |
| AC56 | Restore cùng đích khác nội dung | Chung preflight, khóa nếu không có mục hợp lệ |
| AC57 | Khôi phục bản sao conflict | UUID mới, không ghi đè library/cài file |
| AC58 | Scan có nhiều trạng thái/selection ẩn theo filter | Số lượng chọn chính xác, không chọn mục protected |
| AC59 | Thư viện lớn, cửa sổ hẹp và text dài | Không tràn/che thao tác, tìm kiếm và cuộn mượt |
| AC60 | Đóng modal, Tab/Escape, nút Hủy, toast | Focus và điều hướng đúng, không commit ngoài ý muốn |

#### 14.3 Hiệu năng, bảo mật, riêng tư

- Local-first: tải UI ngay từ SQLite/cache, quét/hash/disk I/O/network ở tác vụ có thể hủy; không chặn luồng UI. Danh sách lớn dùng pagination/virtualization khi cần, lazy-load nội dung/file preview/editor; cache theo revision, giới hạn số tác vụ đồng thời, không tải hết repo hay tất cả package Cloud lúc mở app. Không có model AI/embedding nền.
- Mục tiêu cần đo trên M1 16 GB: mở app nhanh, tìm/lọc phản hồi mượt, CPU/RAM ổn định khi idle và quét danh mục lớn. Chưa có benchmark native, không đặt điểm 10/10 hoặc con số RAM tuyệt đối thiếu dữ liệu. Đo startup p50/p95, RAM idle/peak, thời gian quét/cache hit, thời gian search, độ trễ UI khi batch trên 100/1.000/10.000 Skill với kích thước gói thực tế; giới hạn tài nguyên theo kết quả.
- Sandbox đường dẫn/permission, giới hạn archive, safe rendering Markdown và file text, không tải remote asset âm thầm, không thực thi code trong SKILL.md/script, chặn đường dẫn thoát root, binary an toàn, không cấp Full Disk Access mặc định. Cảnh báo rủi ro không đồng nghĩa đảm bảo Skill an toàn khi Agent sử dụng sau này.
- Lưu token OAuth an toàn, không secret trong log/backup/sync; phân tách tài khoản; TLS, xác minh hash/revision, tối thiểu quyền Drive. Không tự tải telemetry hoặc log. Cần chính sách quyền riêng tư, kiểm tra OAuth và dịch vụ trước phát hành.

### 15. Đối chiếu V9: khác biệt cần ghi rõ khi phát triển

Các điểm dưới đây là khoảng cách giữa fixture UI và hành vi yêu cầu, **không phải đề nghị phát triển backend ngay**, không phủ nhận UI đã chốt. Không thiết kế lại layout hay tạo phiên bản V10 trong công việc này. Các trạng thái/nút cần hiệu chỉnh về sau dùng chính component V9, chủ yếu thay nhãn mẫu, điều kiện enable hoặc nội dung lỗi.

| ID | Quan sát từ V9 | Quyết định chuẩn trong đặc tả |
|---|---|---|
| GAP-01 | `scanAt` ghép observed trước fixture mới; audit V9 tái hiện đích vừa có file vẫn báo sẵn sàng | Mục 7: nguồn thực mới nhất bắt buộc, check lại trước ghi, no-overwrite/atomic safeguards; cache không được ưu tiên |
| GAP-02 | `scanCommitInstall` chỉ link một số trường hợp khi đã có owner; bản ngoài app cùng hash chưa có owner có thể chỉ báo trùng | Mục 3/7: link vị trí cùng hash đã xác minh, duy nhất owner; không copy |
| GAP-03 | Review Cloud chỉ enable Cài đặt hàng loạt khi có SCAN_READY, dù commit có xử lý SAME/SHARED | Điều kiện chung: có cài mới hoặc liên kết hợp lệ cần thực hiện; count/link rõ; giữ popup review hiện có |
| GAP-04 | Cơ chế scan dùng fixture, root tùy chỉnh lưu trong bộ nhớ; `scanTracked` đặc biệt kiểm Project | Scan thực mọi root đã đăng ký và được chọn, kể cả Global; quy tắc adapter và quyền thật |
| GAP-05 | `scanContent` so Markdown/danh sách tên file và tài nguyên mẫu, `scanPath` chuẩn hóa chuỗi | Hash đầy đủ bytes/tài nguyên, canonical filesystem identity; không coi same filename là same package |
| GAP-06 | `mpStatus` và `scanExternalMP` dựa source mẫu/slug quan sát | Xác minh identity/hash trước kết luận nguồn hoặc trạng thái Đã tải; nếu khác nội dung dùng compare |
| GAP-07 | Import đọc tên file và dựng danh sách mẫu; parser editor chỉ YAML một dòng; files hiển thị references/scripts fixture | Parse package thật và YAML chuẩn an toàn, tree thật; nhãn test bị bỏ khi production, giữ popup hiện có |
| GAP-08 | `mpRefresh`, `mpUpdates`, download chỉ dùng seed; metadata/license/commit là ví dụ | Index, refresh/cache, URL resolution và license thật; không giả dữ liệu nguồn |
| GAP-09 | `cloudAuthorize` có nút chọn tình huống test; auto sync chỉ toggle; backup/sync trong memory | OAuth thật và xác định trạng thái account tự động; đồng bộ bền vững, giữ UI login/first setup/error; không cần backend riêng |
| GAP-10 | Profile cloud mẫu dùng key/Agent theo tên và `current` fixture, chưa có package version đầy đủ | Device UUID, Agent adapter identity, project UUID, package hash; không sync path/token |
| GAP-11 | Đổi tài khoản khác chưa được mô phỏng; đăng xuất giữ local | Tách account namespace, tái sử dụng first setup để xác nhận merge/upload, không chia sẻ dữ liệu account cũ vô tình |
| GAP-12 | Cloud commit mô phỏng đồng bộ ba chiều nhưng không có giao thức nhiều thiết bị thật; group/repo merge theo tên | Revision/tombstone/immutable manifest, detect concurrency, metadata ID ổn định; không cam kết atomic Drive khi chưa xác minh |
| GAP-13 | Sao lưu/khôi phục mẫu chỉ snapshot memory; hồ sơ Agent giữ lại; đổi lưu trữ chỉ đổi path string | Backup ZIP thật có manifest/hash; restore không tự cài, đối chiếu cấu hình/path; migration an toàn |
| GAP-14 | English bị khóa | Phù hợp V9 tiếng Việt; chỉ bật sau khi đầy đủ i18n, không tính là UI đã có bản tiếng Anh |
| GAP-15 | Progress và log mẫu, hủy timer giả; HTML/SVG chưa thử native WebKit | Tiến trình/cancel có thật, journal; kiểm thử Tauri WebKit trước release, không tuyên bố production 10/10 |
| GAP-16 | Gallery xác minh đích/scenario; audit trước chưa kiểm chứng điều hướng file đầu cuối | Phụ lục đối chiếu ID và control DOM; điều hướng Gallery native/file vẫn cần kiểm chứng, không ảnh hưởng đặc tả nghiệp vụ |

#### 15.1 Quyết định chi tiết được bổ sung để tránh xung đột

- Một owner vật lý, consumer tách riêng; giữ đúng version/hash, không chuyển owner tự động chỉ do tên. Bản cài khác Agent cùng root không nhất thiết là bản sao mới.
- Chọn tất cả thư viện áp dụng tập đang lọc; kết quả scan chọn tất cả mục new đang hiển thị và giữ selection ẩn đã chọn. Hiển thị số tổng đã chọn để không bất ngờ.
- Khi xóa thư viện, không tự gỡ Agent; restore từ máy cũ dùng snapshot bản cài cuối cùng, không tự cài mọi Skill từng gỡ. Nếu thiếu package thì bỏ qua và giải thích.
- Restore mặc định dùng phiên bản library hiện tại, không ngầm hạ bản. Giữ bản cũ qua backup có xác minh nếu cần. Mọi thao tác overwrite cần xác nhận đúng owner và vị trí.
- Không đồng bộ đường dẫn/Project mapping, watcher roots hoặc secret; account mới cần xác nhận dữ liệu local. Metadata conflict nhẹ có quy tắc giải quyết ổn định và log, còn conflict nội dung dùng popup.
- Không thêm tính năng quản lý lịch sử nâng cao, team, payment, dashboard, auto-install, symlink tạo mới hoặc backend dịch vụ riêng. Chính sách giữ trash/backup, giới hạn package, lịch retry và benchmark đã được chốt ở 16–19 dưới dạng mặc định thiết kế đề xuất; không coi là số đo production.

#### 15.2 Kết luận sử dụng tài liệu

Đặc tả này là nguồn quy tắc nghiệp vụ chuẩn để lập trình theo UI V9. Phụ lục A (`Phần II — Phụ lục A`) liệt kê 175 ID màn thực tế và các điều khiển được ghi nhận khi mở từng scenario; các bảng mục 2, 4–11 giải thích chức năng và điều kiện của chúng, bao gồm nút động có thể không xuất hiện trong fixture. Mọi khác biệt đã nhận diện trong bản 1.0 được ghi ở GAP-01–16; các chênh lệch hành vi bổ sung được nêu ở 15.3. Phụ lục B (`Phần III — Phụ lục B`) là bảng điều kiện/logic chính xác theo từng nút. Không sửa V9 trong lần phân tích; không tạo hoặc triển khai backend. Độ phủ ID giao diện có thể xác nhận, nhưng không thể bảo đảm tất cả quy tắc native/production hoạt động cho đến khi kiểm thử thực tế.


#### 15.3 Các khác biệt bổ sung đã nhận diện khi đặc tả 2.0

| ID | UI/prototype V9 | Hành vi production cần ánh xạ vào UI hiện có |
|---|---|---|
| GAP-17 | Dòng Marketplace dùng risk blocked ưu tiên nhãn, panel có thể khóa cả Mở thư viện | Mở bản local đã có vẫn được; chỉ chặn tải/cập nhật nguồn bị block. Bảng 16.5 quyết định nhãn và action; cần điều kiện enable/label đúng, không đổi layout |
| GAP-18 | Nút Xong ở thông tin nguồn Marketplace có thể đóng hết popup | Nếu mở từ review, trả về review giữ draft chưa tick; dùng cùng modal, không cần thêm màn |
| GAP-19 | Bản mẫu quét dùng một status chính, không thể hiện mọi tổ hợp ownership/availability | Dùng label/chi tiết và tooltip hiện có, bảng 16.3; không suy diễn count Agent thành active session |
| GAP-20 | V9 có chọn profile máy cũ nhưng chưa có màn map Agent custom độc lập | Không thêm màn; custom thiếu logical identity khóa và hướng cấu hình/cài thủ công, Project map riêng theo UI V9 |
| GAP-21 | Popup xóa Cloud nói xóa dữ liệu đã lưu, chưa nêu marker reset | Nội dung giải thích giữ marker kỹ thuật tối thiểu, không xóa local; điều kiện checkbox và nút giữ nguyên |
| GAP-22 | V9 có dữ liệu mẫu/tên và đường dẫn test, nút English khóa | Không coi test control là chức năng thật; giữ phạm vi tiếng Việt; thay label mẫu khi tích hợp thực tế, không yêu cầu UI mới |

Các GAP là yêu cầu sản phẩm cần nghiệm thu, không phải tuyên bố đã sửa prototype. Việc không thay V9 là quyết định phạm vi người dùng: đặc tả có thể chốt nhãn/enable/inline content khi triển khai sau, nhưng không tự thay đổi file SVG hiện tại.

### 16. Quy tắc quyết định bắt buộc — bản 2.1

Các quy tắc định lượng, thứ tự ưu tiên và hành vi trong mục 16–21 là phần mở rộng chuẩn của các mục 1–15. Khi mô tả tổng quát ở mục trước chưa đủ rõ, áp dụng quy tắc chi tiết ở đây. Mọi số giới hạn dưới đây là **mặc định thiết kế của Skill Manager**, không phải giới hạn bắt buộc của Agent Skills, macOS, GitHub hay Google; cần nghiệm thu trước phát hành. Không thêm tab, nút hoặc tính năng ngoài V9; lỗi/chi tiết bổ sung dùng inline, tooltip, popup và vùng kết quả hiện có. Không thực hiện backend trong lần bàn giao tài liệu này.

#### 16.1 Định danh, validation và giới hạn đầu vào

| Đối tượng | Quy tắc chốt | Khi không hợp lệ |
|---|---|---|
| Slug chuẩn portable | 1–64 ký tự; dùng tập ASCII `a-z`, `0-9`, `-` cho bản portable của app, không gạch đầu/cuối hoặc `--`; phải khớp tên thư mục gói chuẩn. Không ép rename nguồn ngoài app; adapter có thể đọc định dạng mở rộng nhưng không tự chuyển thành chuẩn portable | Scan: Không hợp lệ hoặc Chỉ đọc tùy nguồn; import: báo lý do; editor: giữ draft; không cài |
| SKILL.md | UTF-8 hợp lệ, frontmatter YAML mapping, không thực thi tag tùy chỉnh, không duplicate key; `name` và `description` là string bắt buộc; description 1–1024 ký tự; compatibility nếu có 1–500; license string; metadata mapping string→string; allowed-tools là trường thử nghiệm, không cấp quyền tự động | Chặn nhập/cài bản portable lỗi; giữ file gốc. Bảo toàn field mở rộng và Markdown khi sửa |
| Tên hiển thị | Trim, NFC, 1–256 ký tự Unicode; không NUL/ký tự điều khiển. Không dùng làm tên thư mục; dữ liệu đọc từ bên ngoài dài hơn vẫn hiển thị an toàn, không âm thầm cắt dữ liệu | Inline error ở metadata; tên nhập mới cần sửa |
| Mô tả override | 0–1024 ký tự; bỏ trống = không override, dùng mô tả nguồn; không sửa YAML | Inline error, giữ draft |
| Tên nhóm, Agent, thiết bị | 1–80 ký tự Unicode sau trim; group/Agent không trùng trong namespace sau NFC+casefold, không dùng tên nhóm hệ thống; tên thiết bị được trùng nhưng luôn chọn theo UUID | Inline error; thiết bị trùng hiển thị dấu phân biệt |
| Đường dẫn | Absolute hoặc `~/` được resolve tại máy này; chọn Project root hay Skill root đúng vai trò; không NUL/traversal; không dùng giới hạn ký tự thay kiểm tra OS, volume, quyền | Lỗi inline, không tạo thư mục ngoài phạm vi xác nhận |
| URL GitHub | HTTPS host github.com, owner/repo hợp lệ, tùy chọn tree/blob; không credentials, URL rút gọn hay URL ngoài GitHub; resolve nhánh có dấu `/` bằng dữ liệu repo; commit SHA cố định trước tải | `mp-invalid-url`, không tạo source giả |
| Gói Skill | Tối đa 100 MiB tổng byte giải nén, 5.000 file, 32 tầng từ root gói; SKILL.md ≤ 1 MiB; preview text ≤ 1 MiB, file lớn chỉ thông tin; không thay nội dung để vừa giới hạn | Quá giới hạn: chặn mục, giữ dữ liệu nguồn; cho xem lý do |
| Batch nhập/cài/xuất | Tối đa 500 Skill mỗi operation, tối đa 2.000 đích vật lý một plan; xử lý tuần tự từng nhóm đích, không ngầm chọn bớt | Hiện số lượng và yêu cầu thu hẹp selection; không mất lựa chọn |
| ZIP local và backup | Giới hạn staging tổng 2 GiB giải nén/100.000 file cho một tác vụ backup/restore, kiểm tra dung lượng trống trước và trong giải nén; archive lồng không tự giải nén; mỗi Skill vẫn giới hạn riêng | Hủy an toàn; hướng dẫn xuất các nhóm Skill thành batch riêng để bảo toàn file; backup toàn bộ vượt ngưỡng phải báo không thể thực hiện, không âm thầm bỏ bớt; giữ nguyên nguồn |
| Dung lượng an toàn | Ước lượng staging + dữ liệu mới + backup bắt buộc + 256 MiB dự phòng; không chỉ tin size header; đếm byte streaming, chặn archive bomb, tên trùng canonical, hardlink/symlink không được phép | Giữ bản cũ; hiện thiếu dung lượng, không commit một nửa |
| Hash gói | SHA-256 của manifest version cố định gồm danh sách đường dẫn tương đối UTF-8 đã sắp xếp, loại entry, kích thước, byte hash từng file và quyền executable có ý nghĩa; framing có độ dài rõ, không dùng nối chuỗi mơ hồ. Không tính mtime, UUID, display_name; không đổi line endings | Không đọc đủ byte: unknown; không coi là cùng nội dung |
| Chọn SKILL.md rời | Chỉ nhập chính file; tạo root staging đúng slug nếu hợp lệ; thiếu tài nguyên tham chiếu đã biết thì báo chọn thư mục đầy đủ. Không ngầm lấy file anh em | Không cài gói thiếu tài nguyên bắt buộc đã xác định |

**Tương thích định dạng:** chuẩn Agent Skills portable khác format riêng của Agent. Một file `.claude/commands/*.md` hay OpenCode skill dạng một file có thể được Agent nhận diện, nhưng V9 chỉ quản lý gói thư mục SKILL.md theo chuẩn. Các dạng riêng được ghi nhận chỉ đọc nếu adapter xác minh; không tự convert, không tự nhập, không thêm nút chuyển đổi. Nếu gói không đạt chuẩn portable nhưng adapter thực tế hỗ trợ thì hiện lý do chính xác thay vì gọi toàn bộ Agent là lỗi. Validator phân biệt cấu trúc hợp lệ, tương thích Agent, an toàn nguồn và quyền quản lý; không suy ra một điều từ điều khác.

#### 16.2 Agent Registry — hợp đồng adapter và chính sách nguồn

Registry không phải chức năng UI riêng. Mỗi adapter có: key ổn định, phiên bản adapter, khoảng phiên bản Agent đã kiểm thử, bằng chứng executable/config, read roots, write root theo scope, cách xác định Project context, file format, rules nhận diện disabled/shadowed, ownership policy, cách xác minh canonical identity và trạng thái lỗi. Nếu chưa có quy tắc cho bản Agent mới, vẫn cho đọc root đã xác nhận, nhưng khả dụng = Chưa xác minh và chặn ghi vào root không rõ quy tắc. Không sửa config Agent để cấp quyền, không chạy lệnh kích hoạt Skill.

| Agent | Nguồn đọc được kiểm chứng theo tài liệu | Đích ghi mặc định của app | Quy tắc ưu tiên và ngoại lệ |
|---|---|---|---|
| Claude Code (`claude-code`) | `~/.claude/skills/`; `.claude/skills/` ở Project và thư mục con có phạm vi phù hợp; enterprise, plugin, bundled hoặc nguồn khác nếu có bằng chứng rõ | Global `~/.claude/skills/<slug>`; Project `<root>/.claude/skills/<slug>` | Enterprise > Personal > Project với tên trùng theo tài liệu hiện hành; plugin có namespace, tên dành riêng/bundled có ngoại lệ; added-directory có prefix theo phiên bản. Không suy ra tên trùng = một vị trí; không quét nội dung cloud Claude.ai hoặc MCP. Chính sách enterprise/plugin/bundled chỉ đọc; không nhận `synced` (thư mục đồng bộ Claude) hoặc `anthropic-skills` là Skill user portable để ghi |
| Codex (`codex`) | `~/.agents/skills/`; `.agents/skills` từ CWD đến repository root; `/etc/codex/skills` nếu có quyền đọc; system skills nếu adapter nhận diện | Global `~/.agents/skills/<slug>`; Project `<root>/.agents/skills/<slug>` | Codex có thể liệt kê nhiều Skill cùng name, không gộp theo tên. Đọc trạng thái `[[skills.config]]` trong `~/.codex/config.toml`, match path hoặc name, entry cuối phù hợp thắng; không chỉnh config. Admin/system chỉ đọc. Symlink được Agent hỗ trợ nhưng app chỉ quan sát/bảo vệ. Không tự dùng `$CODEX_HOME/skills` như root portable mặc định |
| OpenCode (`opencode`) | Global `~/.config/opencode/skills`, `~/.claude/skills`, `~/.agents/skills`; Project `.opencode/skills`, `.claude/skills`, `.agents/skills` theo ancestor; local paths khai báo trong config phù hợp phiên bản | Global root OpenCode; Project `<root>/.opencode/skills/<slug>` | V2 dùng ID theo path; nguồn đăng ký sau thắng: built-in → .claude (global rồi ancestor xa đến gần) → .agents tương tự → global OpenCode → project OpenCode xa đến gần → skills khai báo trong config theo thứ tự. Root phụ không phải đích cài mặc định. `opencode/autoinvoke:false` chỉ ẩn khỏi danh sách model, vẫn gọi tường minh được nếu có quyền; không coi là gỡ. Phiên bản cũ dùng rule riêng. Dạng Markdown root riêng và HTTP catalog không tự nhập. Chỉ đọc cấu hình đã xác minh; không fetch catalog bên ngoài GitHub Marketplace. Quyền skill của agent con có thể khác nhau; không khẳng định mọi session dùng được |
| Gemini CLI (`gemini-cli`) | `~/.gemini/skills`, `~/.agents/skills`; `.gemini/skills`, `.agents/skills` của workspace; extension/built-in nếu có dữ liệu | Global `~/.gemini/skills/<slug>`; Project `<root>/.gemini/skills/<slug>` | Workspace > User > Extension > Built-in; alias trong cùng tier phải xét theo version/config, không tự suy luận thứ tự. Disable/enable nếu đọc được cấu hình chính thức; extension/built-in chỉ đọc. Có thể cần reload session; app không tự chạy command |
| Custom (`custom:<uuid>`) | Root Global do user đăng ký; Project chỉ khi có adapter mapping rõ và đã xác nhận | Root Global đã xác minh | Không coi tên giống một Agent mặc định là adapter giống; không đoán prefix/precedence. Nếu thiếu mapping Project thì khóa Project cho Agent đó; root tùy chỉnh có thể quét như dữ liệu quan sát nhưng không tự trở thành write root |

**Giới hạn phạm vi sản phẩm:** không quét toàn bộ ancestor của mọi thư mục trên ổ cứng. Adapter có thể biết nguồn ngoài Project đã đăng ký, nhưng app chỉ đọc các root chuẩn đã được cấp quyền hoặc Project/root người dùng đăng ký. Nếu Agent có thể đọc nguồn ngoài phạm vi đó, hiển thị khả dụng chưa xác minh; không tuyên bố kiểm kê toàn bộ session. Không dùng quyền admin chỉ để tăng số kết quả. Khi Agent có quy tắc phiên bản khác với bảng, xác minh trước khi nâng adapter và ghi rõ version; không hardcode nhận định “mọi phiên bản”.

#### 16.3 Trạng thái vật lý, quyền sở hữu và khả dụng

Một record vị trí có các trục **độc lập**: presence (present/missing/unknown/untracked), integrity (same/old/modified/unknown), ownership (managed/adopted/unmanaged/protected), safety (valid/invalid/sensitive), consumers và availability (available/disabled/shadowed/unknown). `owner_skill_uuid` là liên kết dữ liệu, không phải quyền ghi OS. `managed` = app đã cài; `adopted` = người dùng đã xác nhận Thêm vào thư viện/Thêm bản riêng cho vị trí đó sau khi đọc phạm vi quản lý; `unmanaged` = chỉ quan sát hoặc tự liên kết; `protected` = không mutation. Nhập/link tự động không cấp quyền mutation. Vị trí unmanaged nhưng có owner xác minh, hợp lệ, writable có thể được người dùng cho phép **một thao tác cụ thể** bằng chính popup `update-conflict` hoặc `uninstall`/`scan-install-shared`, với nội dung xác nhận rõ đây là bản ngoài ứng dụng (§22.2); nếu không có đủ điều kiện thì khóa nút. Không cần popup cấp quyền riêng; không dùng xác nhận để vượt protected, quyền OS hoặc root ngoài phạm vi.

| Tình huống kết hợp | Nhãn chính ưu tiên ở danh sách | Chi tiết / hành động |
|---|---|---|
| Bất kỳ nguồn protected nào | Chỉ đọc | Kèm trạng thái lỗi/sensitive nếu có; metadata an toàn, không mutation |
| Presence unknown | Chưa xác minh | Giữ hồ sơ trước, không tính là missing, không ghi |
| Root không theo dõi và không được root khác phủ | Ngừng theo dõi | Chỉ hiện ở lịch sử/Agent, không trong kết quả scan hiện tại; muốn thao tác cần xác minh và root được cấp phép |
| Missing sau scan đầy đủ | Không còn thấy | Không tính bản cài active; giữ lịch sử |
| Present, gói vi phạm an toàn | Cần xem xét | Chặn import/install/cloud; không reveal secret |
| Present, format sai | Không hợp lệ | Xem lý do, không import/install |
| Present, valid, hash khác owner/nguồn tương ứng | Khác nội dung | So sánh, giữ bản riêng hoặc xử lý update nếu đủ quyền |
| Present, valid, hash đúng một owner | Đã liên kết | Mở thư viện; nếu consumer disabled/shadowed thì hiện ở chi tiết |
| Present, valid, không owner | Chưa quản lý | Có checkbox nhập nếu quyền và safety cho phép |

**Tổng hợp:** kết quả scan gom theo candidate slug + hash + source khi đủ chứng cứ; cùng slug khác hash là các nhóm riêng, không ép một nhãn toàn bộ. Nếu nhóm có vị trí hỗn hợp, nhãn ưu tiên protected/unknown/sensitive/invalid/conflict/new/matched chỉ dùng khi đúng cho toàn bộ hoặc kèm số vị trí từng trạng thái; checkbox chỉ chọn subset hợp lệ, không nhập vị trí protected. Trong Thư viện, lọc Đã cài đặt = có ít nhất một present đã xác minh và owner đúng, kể cả disabled/shadowed (tồn tại vật lý); số `N Agent` đếm distinct consumer xác minh, không có nghĩa đang hoạt động trong session. Cần cập nhật/xung đột = có ít nhất một vị trí old/modified có chứng cứ; xung đột ưu tiên hơn cập nhật. Chưa cài đặt = không có vị trí present đã xác minh và không có unresolved unknown; unknown-only xuất hiện trong Tất cả, không gán sai “chưa cài”. Detail luôn ghi số vị trí và các trạng thái cụ thể, không dùng count cũ làm chứng cứ.

**Owner cùng hash:** nếu owner hiện hành hợp lệ, giữ nguyên. Nếu không owner, ứng viên active duy nhất trùng identity/hash thì link; nhiều UUID phù hợp thì không chọn ngẫu nhiên khi tự quét. Khi người dùng chủ động cài một UUID, có thể dùng UUID đó làm owner nếu chưa có owner và không mâu thuẫn provenance. Trong batch cùng hash cùng đích, nếu nhiều UUID và không owner, chọn UUID có source identity đã xác minh phù hợp, nếu vẫn hòa chọn UUID nhỏ nhất theo byte để tạo đúng một owner; hiển thị tên owner ở review trước xác nhận. Các UUID khác không tăng count; user có thể quản lý qua owner. Khi adopt bản riêng, chuyển owner và consumer association của đúng physical key trong một transaction, giữ bản library cũ. Xóa library vào Trash giữ owner lịch sử; purge đặt owner null, không tự chuyển sang UUID khác. Quyền và trạng thái quản lý từng vị trí sau trash/purge được lưu độc lập theo §22.3; không cần UUID active để gỡ một vị trí mồ côi đã xác minh.

#### 16.4 Quy tắc lựa chọn, bản nháp và trạng thái nút

- Thư viện: thay query/nhóm/filter đã áp dụng → xóa selection; sort không làm đổi tập selection nếu chỉ đổi thứ tự; click dòng mở chi tiết, không chọn checkbox. Nếu dữ liệu động khiến UUID không active hoặc không còn trong tập lọc, loại khỏi selection và count ngay. Chọn tất cả gồm tập kết quả đã lọc, không chỉ viewport; checkbox partial khi 0 < selected < eligible. Các nút hàng loạt ẩn khi 0 mục; với >500 mục chọn, vẫn hiển thị count nhưng khóa commit kèm lý do.
- Scan: chọn tất cả chỉ tác động candidate đủ điều kiện đang hiển thị, giữ các lựa chọn ẩn còn hợp lệ trong cùng run; count trên nút bao gồm mục ẩn, ghi rõ nếu có. Đổi run, root, hoặc hash candidate → loại lựa chọn không còn hợp lệ, không tự lấy hash mới cho lựa chọn cũ; mặc định chọn tất cả eligible của run mới. `Để sau` bỏ draft, giữ hồ sơ quan sát. Không có lựa chọn hợp lệ → khóa Thêm.
- Bộ lọc và các trường trong modal dùng draft riêng, Hủy/X/Escape không commit. Quay lại wizard giữ lựa chọn/path hợp lệ, vô hiệu hóa plan khi dữ liệu đầu vào đổi. Phân trang Marketplace reset 20 khi query/filter/sort đổi; `Hiển thị thêm` chỉ tăng giới hạn đến tổng số.
- Editor giữ base hash, base revision, base package đầy đủ (pin tài nguyên), draft và trạng thái dirty. Draft recovery lưu local riêng, không sync/export; không phải revision library. Nếu library package bị đổi/xóa trong khi sửa, giữ draft và cho lưu bản riêng qua popup `import-conflict` đúng ngữ cảnh Editor (§22.1); không tự ghi đè/hồi sinh UUID. Nếu chỉ metadata đổi, lưu content và giữ metadata hiện hành. Đóng app/đổi trang áp dụng `discard-edit`; crash cho mở lại draft qua chính editor khi khởi động, không thêm màn hình. Không có lịch sử editor.
- Nút commit chỉ enable khi input hợp lệ, đủ quyền, có hành động thật và operation không khóa. Với xem trước có thể cho phép plan toàn mục blocked để giải thích; với Áp dụng/Cài hàng loạt không enable nếu chỉ bỏ qua. Một mục link đúng hash chưa ghi nhận là hành động thật. Không dùng CSS disabled giả mà vẫn chạy click/keyboard.
- Dữ liệu động: count xuất phát từ snapshot render, khi commit xác minh revision mới; nếu thay đổi có ý nghĩa thì hiển thị lại review, không commit theo snapshot cũ. Toast không phải bằng chứng file đã ghi; chỉ đóng khi có kết quả thật. Không có nút retry vô hạn, không bắt user chọn lại mọi thứ khi lỗi một mục.

#### 16.5 Marketplace — phân loại và thứ tự quyết định

Tách `availability` (cache/online/not found), `risk` (allowed/review/blocked), `library relationship` (active/trash/none), `update status` và `physical match`. Sử dụng bảng từ trên xuống, chọn trạng thái đầu tiên thỏa. Nếu nhiều item cùng source, exact upstream hash ưu tiên, sau đó owner đang được chọn; không tự thay cả hai; nếu mơ hồ mở detail/đối chiếu, không cập nhật hàng loạt ngầm.

| Ưu tiên | Điều kiện | Nhãn / hành động |
|---:|---|---|
| 1 | Có active item cùng source đã xác minh, nguồn mới khác hash và risk blocked | Đã tải (kèm lý do không thể cập nhật); Mở thư viện, không tải nguồn mới |
| 2 | Active cùng source, upstream hash mới đã xác minh khác upstream_base_hash và không bị block | Có cập nhật; mở update hoặc review, không coi local edit là upstream update |
| 3 | Active cùng source hoặc exact package identity đã xác minh, không có update hợp lệ | Đã tải; Mở thư viện |
| 4 | Có item Trash cùng source đã xác minh, không có active match | Trong thùng rác; Khôi phục bản local (không tải), dù upstream đã mất |
| 5 | Không có active/trash, physical hash đúng hoặc slug trùng có chứng cứ nhưng chưa xác minh | Có trên máy; Xem Skill trên máy, không tuyên bố đã tải đúng GitHub. Nếu nguồn blocked, chỉ cho xem bản local, không adopt từ nguồn bị block |
| 6 | Không có local match và nguồn blocked hoặc không còn public/không có quyền tái sử dụng đã xác định | Bị chặn; Xem lý do; không tải |
| 7 | Không có local match, nguồn hợp lệ/review | Chưa tải; Tải → review khi cần |

Nếu mạng lỗi: giữ catalog cache và trạng thái local; action tải/update cần mạng → lỗi phù hợp; không thay mọi entry thành Chưa tải. Sắp xếp Mặc định: nếu query, exact name > prefix name > token match tên > description > source; hòa theo normalized name rồi entry ID. Không query: thứ tự catalog seed/curated rank rồi tên và ID. Mới cập nhật: commit time đã xác minh giảm dần, unknown cuối; không dùng ngày refresh thay ngày cập nhật. Tên A–Z: locale vi, tie ID. Danh mục: từ metadata khai báo hợp lệ nếu khớp danh mục UI, nếu không dùng bộ từ khóa cục bộ có version, hòa theo thứ tự Coding, Nội dung, Prompt AI, Thiết kế, Nghiên cứu, Văn phòng, Khác; không chắc → Khác. Không AI, không tính sao repository làm đánh giá Skill.

License: đã biết license cho phép → review theo risk; thiếu/không rõ → báo chưa xác minh và chỉ tiếp tục sau xác nhận người dùng có quyền hợp pháp, không gắn license mặc định; biết bị cấm theo điều khoản → block. Script là cảnh báo review, không đồng nghĩa mã độc; không thực thi. Không tải submodule/LFS placeholder như gói hoàn chỉnh nếu chưa resolve và xác minh; nếu ngoài nguồn GitHub hoặc vượt phạm vi, chặn và báo gói thiếu.

### 17. Cloud Sync, sao lưu và khôi phục — quyết định cuối cùng

#### 17.1 Google OAuth, chi phí và phân vùng tài khoản

- OAuth External Production dùng Desktop client, system browser, loopback callback chỉ bind localhost, PKCE S256, state ngẫu nhiên và nonce khi dùng OpenID Connect. Scope `openid email profile` cho nhận diện, `https://www.googleapis.com/auth/drive.appdata` cho lưu trữ; không yêu cầu full Drive. Kiểm tra issuer/audience/nonce/expiry và subject trước khi dùng ID; email/avatar là dữ liệu hiển thị, không phải khóa. Nếu không cấp scope Drive thì không bật sync. Token lưu Keychain theo subject/client; không log, export hoặc sync token. Đăng xuất xóa credential local và dừng queue account; nếu revoke Google bị lỗi vẫn đăng xuất local, không tuyên bố revoke đã thành công.
- Developer chỉ thiết lập một OAuth project/app, branding/chính sách quyền riêng tư, consent, desktop client, Production; xác minh theo yêu cầu Google. Người dùng chỉ đăng nhập, không cài thêm gì. Không Personal Mode, không yêu cầu user cung cấp Client ID. AppDataFolder riêng app/account, dùng quota Drive của người dùng; không có nút xóa file Drive chung. AppDataFolder không hỗ trợ trash/share/move ra ngoài theo API thông thường. Trash là state logic của Skill Manager. Tài khoản không hoạt động lâu có thể bị xóa theo chính sách Google; OAuth token/client có vòng đời; không có cam kết miễn phí vĩnh viễn.
- Chỉ Standard Tier, không tự nâng Scaled Tier hoặc cấu hình billing tính phí. Theo tài liệu Drive cập nhật ngày đối chiếu, Standard Tier không phát sinh Google Cloud charges; từ 01/04/2027 các project không đăng ký tier tính phí trở về hạn mức Standard. Drive REST dùng quota units (tài liệu hiện ghi 1.000.000 units/phút/project, 325.000 units/phút/user/project; 1 TiB egress/ngày/project chưa thực thi tại ngày đối chiếu), không nhầm 5.000 request/ngày của MCP với REST. Đây là ứng dụng quản lý file cá nhân, không phải agent truy cập Workspace thay người dùng; kiểm tra lại phân loại chính sách trước release. Không dùng quota giả định để bảo đảm phục vụ vô hạn người dùng. Có lỗi quota/rate thì giữ dirty queue, retry theo server, không tự trả tiền; vẫn dùng local.
- Phân vùng: một workspace local hiển thị (UUID riêng), mỗi account subject có dataset UUID/epoch, base revision, queue, cache, profile và consent riêng. Không mở đồng thời hai sync session. Đăng xuất giữ workspace và ghi nguồn account gần nhất, dừng queue cũ; không chuyển queue/token/baseline qua account khác. Đăng nhập account khác, hoặc quay lại account cũ sau khi workspace đã gắn account khác/không rõ nguồn, phải đi `sync-first-new/existing` và xác nhận lại (§22.5). Cùng subject, cùng workspace binding và epoch đã xác nhận mới được nối baseline tự động; khác binding/epoch phải review first setup, không push mù. Nội dung popup phải nêu tài khoản đích, phạm vi library local, dữ liệu hồ sơ sẽ gửi, số mục đủ điều kiện/bị chặn và hướng dẫn Để sau. Không có chọn từng Skill để sync. Backup local trước merge khác account; không đổi dữ liệu hoặc hồ sơ account cũ.

#### 17.2 Hợp nhất từng trường, revision và xung đột

| Trường | So sánh ba chiều B/L/R | Quy tắc khi cả hai phía thay đổi |
|---|---|---|
| Gói file (package hash, slug, YAML, source/upstream_base_hash) | Nhóm dữ liệu nguyên tử của một revision; không tách source khỏi nội dung mà nó mô tả | Hash khác: conflict UI, mặc định giữ hai; hash bằng: hợp nhất provenance nếu không mâu thuẫn, nếu nguồn khác giữ source của revision được chọn, lưu provenance còn lại trong backup/log |
| display_name, description_override | So từng field riêng (null khác chuỗi) | Hai phía sửa hai field khác nhau: giữ cả hai; cùng field khác giá trị: ưu tiên L tại máy thực hiện merge, lưu R trong conflict backup (log chỉ ghi ID) và công bố revision hợp nhất; không dựa timestamp; không quyết định lại cùng conflict ID |
| group_uuid của Skill | So theo ID, không tên | Nếu cùng chuyển hai group khác nhau, L thắng như metadata; nếu group đích bị xóa đã xác minh → Chưa phân nhóm |
| Group name / order | Theo group UUID | Cùng field: L thắng, giữ tên thua trong backup dataset local; log chỉ ghi ID/lý do; hai UUID trùng normalized name: giữ cả hai, tên của UUID lớn hơn theo thứ tự lexical được thêm hậu tố ổn định đủ phân biệt; không gộp nhóm chỉ bằng tên |
| Group deletion | Tombstone ưu tiên với group record; không xóa Skill | Xóa một phía, sửa/chuyển mục ở phía kia: xóa group, mọi Skill tham chiếu → Chưa phân nhóm, giữ nội dung Skill |
| Repo preference enabled/name | Theo repo identity ổn định, không sync cache | Cùng field khác: L thắng, lưu bản thua trong backup dataset local; xóa vs bật: tombstone thắng đến khi user thêm lại với revision mới; không xóa library/source |
| Tùy chọn portable | So từng key | L thắng nếu cùng key, lưu bản thua trong backup dataset local; không sync window bounds, path, watcher hoặc state filter theo phiên |
| Device profile | Mỗi device UUID chỉ máy đó ghi trạng thái bản cài | Máy khác chỉ có quyền xóa hồ sơ đã xác nhận; không overwrite installations của thiết bị khác. Rename thiết bị hiện tại tại máy đó, hồ sơ remote không tự tái sinh sau xóa |
| Skill deletion | Tombstone explicit, giữ revision | Xóa vs sửa: modal mặc định giữ nội dung còn tồn tại; chọn xóa phải backup nội dung còn lại; không tự gỡ Agent |

B/L/R so sánh theo canonical payload, không chỉ updated_at. Clock lệch không quyết định bản thắng. ID conflict từ dataset + entity ID + base/branch revisions; lựa chọn gắn đúng ID, nếu branch thay đổi thì yêu cầu xem lại; retry idempotent không tạo thêm bản sao. Giữ hai: original UUID nhận L (hoặc bản còn tồn tại), UUID bản R mới xác định từ conflict ID trong namespace dataset, tên hiển thị hậu tố phân biệt, không auto-transfer owner. Nếu L/R không có base và khác UUID, giữ độc lập trừ khi identity nguồn và hash đã xác minh trùng, dùng alias mapping ổn định thay vì mất hồ sơ. Nếu cả hai bên sửa metadata và file, hợp nhất metadata độc lập trước; conflict file chỉ quyết định gói và source đi cùng, không làm mất field metadata đã hợp nhất. Backup lưu cả bản metadata thua nếu khác dưới dạng snapshot có thể phục hồi (không chỉ log); log chỉ ghi ID/lý do đã làm sạch, không chứa payload hoặc secret. Gói backup thuộc account/epoch và tuân thủ 17.4.

**Giao thức công bố đề xuất bắt buộc về tính chất (không giả định Drive có CAS):** immutable package object theo hash và immutable revision record với parents, dataset epoch, op UUID, manifest hash; kiểm tra object đã upload đọc được và checksum trước công bố revision. Không dùng file `latest` ghi đè làm nguồn duy nhất. Liệt kê revision hợp lệ, phát hiện nhiều head; merge theo common ancestor và giữ mọi branch. Marker commit chứa đủ tham chiếu; chỉ coi revision hợp lệ nếu manifest/gói bắt buộc đọc/kiểm được. Nếu list chưa đầy đủ/network lỗi, không kết luận xóa hoặc finalize destructive action. Tại máy local lưu journal/pending và baseline chỉ sau khi xác minh revision được công bố và local apply thành công. Retry cùng op UUID kiểm tra commit hiện có trước tạo mới. Branch mới sau lần xác minh là pending cho vòng sync kế tiếp, không mất branch. Nếu không thể đảm bảo trạng thái nhất quán qua API thực tế, dừng sync và báo `sync-error`; không hứa atomic đa file. Không có shared server lock hoặc database online.

#### 17.3 Xóa Cloud, xóa hồ sơ và ngăn hồi sinh dữ liệu

- `sync-delete`: chỉ xóa namespace app của subject đang đăng nhập; kiểm tra subject, xác nhận checkbox, dừng auto/pending commit và tạo reset marker epoch mới trước khi dọn payload cũ. Marker tối thiểu không chứa Skill/file/metadata cá nhân; giữ dataset ID/epoch/reset revision để các thiết bị cũ nhận biết. Thông báo trong popup: xóa bản sao Skill và hồ sơ Drive, giữ dữ liệu local, giữ marker kỹ thuật để ngăn upload lại. Không tuyên bố đã xóa hết mọi byte nếu marker còn. Nếu người dùng cần xóa cả marker qua Google, app lần sau gặp dataset mất phải coi là reset không rõ, yêu cầu thiết lập lại, không upload tự động.
- Máy có epoch cũ: ngừng sync, giữ local/queue cũ tách riêng; không push tự động. Tái sử dụng first setup khi người dùng chủ động xác nhận đồng bộ lại; xác nhận đúng account, epoch mới và nội dung local. Nếu máy cũ race công bố revision epoch cũ sau reset, reader bỏ qua nó; dọn orphan cũ sau xác minh. Không có cách cam kết mọi tiến trình bên ngoài không còn ghi nếu không kiểm soát client; báo incomplete nếu dọn thất bại. Trong mọi lỗi giữa reset và delete, tiếp tục cleanup idempotent, không báo đã xóa hoàn tất trước xác minh. `Tạm dừng`/`Đăng xuất` không xóa dữ liệu cloud.
- `Xóa hồ sơ` chỉ device khác được chọn; tạo tombstone cho device UUID, không xóa packages, library, file máy đó hay remote revoke credential. Máy bị xóa profile không tự tạo lại cùng UUID: lần kết nối sau thông báo cần đăng ký lại thiết bị bằng first setup; profile mới có UUID mới, giữ local. Máy hiện tại đổi tên qua dialog hiện có; không remote quản trị Agent.
- Tombstone không có TTL tự động khi thiết bị cũ còn có thể reconnect. Chỉ compact khi mọi thiết bị còn đăng ký xác nhận revision và có cơ chế epoch rõ ràng; không triển khai GC revision destructive nếu chưa chứng minh được tính an toàn; bản 2.1 mặc định giữ tombstone/marker nhỏ vô thời hạn (trừ reset hoặc xóa dữ liệu app có chủ đích). Không giữ bytes đã purge nếu không còn tham chiếu.

#### 17.4 Retention và garbage collection

| Dữ liệu | Mặc định đề xuất | Quy tắc xóa |
|---|---|---|
| Trash thư viện | Giữ đến khi user Xóa hẳn; không tự hết hạn | Purge chỉ đúng UUID/trash được chọn và sau xác nhận; không gỡ Agent |
| Backup thủ công xuất ZIP | Giữ tại path người dùng chọn; app không xóa | Người dùng quản lý file ngoài app |
| Bản sao xung đột sync | Lưu bền vững local theo account/epoch trước khi bỏ phiên bản; bản portable an toàn được lưu Drive cùng revision giải quyết conflict, metadata-only backup chứa đủ snapshot tham chiếu gói. Gói bị chặn upload chỉ giữ local, ghi rõ | Giữ đến khi người dùng xóa Cloud đúng account/epoch hoặc quản lý local qua bản sao/khôi phục hiện có; không có nút xóa từng backup. Xóa Cloud chỉ xóa bản remote, không xóa bản local. Bản local cũ vẫn dùng được qua Khôi phục từ file backup (§22.4); không tự upload lại |
| Backup tự động trước update/gỡ/restore | Giữ tối thiểu 30 ngày và 3 bản gần nhất mỗi Skill/vị trí; không tự xóa nếu còn tham chiếu conflict/journal | GC khi app rảnh sau 30 ngày và ngoài 3 bản gần nhất, không xóa backup user xuất hoặc bản còn được tham chiếu; nếu thiếu dung lượng để backup bắt buộc, chặn thao tác |
| Staging hoàn tất/hủy | Dọn ngay; staging crash giữ đến recovery | Dọn sau xác minh journal, không xóa dữ liệu đang commit |
| Cache Marketplace | TTL metadata 24h; stale vẫn xem; max 100 MiB local, LRU cho preview không pin | Không xóa gói library/backup khi dọn cache |
| Log local đã làm sạch | 30 ngày hoặc 10 MiB (đạt trước thì xóa log cũ) | Không chứa secrets; journal phục hồi không thuộc log thường, chỉ dọn sau commit/recovery |
| Object package không còn tham chiếu | Grace 30 ngày sau khi xác minh không head/revision/trash/backup/device profile pending còn tham chiếu | Cloud GC không dựa list thiếu; nếu không chứng minh an toàn thì giữ và báo quota; không xóa bản gốc local/remote vô tình |

Xóa hẳn library và xóa Cloud là hai phạm vi khác nhau: purge tạo tombstone nếu sync; package có thể còn tồn tại do backup/hồ sơ khác, UI không tuyên bố đã giải phóng toàn bộ byte. Nếu profile tham chiếu Skill đã purge nhưng không còn library item active, restore chỉ báo thiếu Skill, không tự tạo lại từ profile. Profile là chỉ dẫn cài, không phải quyền tự khôi phục bản đã xóa. Vị trí mồ côi vẫn quản lý theo §22.3; không tự tải, tạo lại owner hoặc gỡ khi purge. Backup ZIP chứa local path chỉ là bản tham chiếu, không tự map trên thiết bị khác. Khôi phục thay thế library phải xác nhận và backup trước; các cấu hình Agent/Project đang dùng không bị thay. Sau restore local, pause sync nếu baseline có thể thay đổi lớn; user Đồng bộ ngay để review; không tự upload sau restore destructive.

#### 17.5 Ánh xạ Agent tùy chỉnh và Project trên máy mới

Profile lưu adapter key, logical custom UUID (nếu custom), tên hiển thị, scope, project UUID/name, package hash; tuyệt đối không path. Built-in map đúng adapter key, không theo display name; nếu nhiều cấu hình tương thích, dùng write root đã được user chọn ở AI Agents, nếu chưa rõ chặn. Custom chỉ map tự động nếu máy mới đã có logical custom identity được xác nhận và root hợp lệ (ví dụ dữ liệu local cùng thiết bị được khôi phục an toàn); trên máy mới sạch, V9 không có UI nối logical ID thủ công nên không tự map custom. Nếu chưa, hiển thị Agent nguồn chưa cấu hình ở `sync-restore-agents`, khóa lựa chọn, hướng dẫn về AI Agents → Thêm Agent/Cấu hình. Không tự nhận custom cùng tên; có thể cài thủ công Skill library vào custom Agent sau khi xác nhận, không thêm màn mapping Agent riêng ngoài V9. Project mapping một field/UUID nguồn; nếu hai UUID map cùng root thì báo lỗi như V9, không auto gộp. Global và Project không fallback sang nhau. Khi root thay đổi sau review, preflight lại. Không upload path mapping, không sao chép profile máy nguồn sang bản hiện tại trước khi cài thật.

### 18. Ma trận tác vụ đồng thời và cơ chế khóa UI

Các lock dưới đây là hợp đồng nghiệp vụ, không phải backend triển khai. Không giữ lock toàn app trong lúc chờ network hoặc đọc file; draft được tạo khi dữ liệu rảnh, commit xác minh revision và quyền. Mỗi operation có idempotency key, input snapshot, scope lock và kết quả. Quy tắc “Chờ” dùng disable nút liên quan + lý do ngắn; không thêm hàng đợi UI riêng. Tác vụ độc lập tiếp tục, không khóa mọi nút.

| Tác vụ A | Tác vụ B | Quyết định |
|---|---|---|
| Tìm/lọc/xem | Mọi thao tác | Cho phép đọc snapshot; modal commit khóa tương tác nền theo V9 |
| Scan/watcher | Cài/cập nhật/gỡ cùng đích | Scan được quan sát, không commit association của path đang ghi; sau ghi invalidate và quét lại; preflight luôn đọc nguồn mới |
| Hai scan trùng scope | Scan khác | Gộp hoặc hủy scan cũ trước tạo run mới; scope khác có thể chạy tối đa 2 workers, không trộn result run |
| Cài/cập nhật/gỡ | Cài/cập nhật/gỡ cùng physical key | Chờ; serialize theo canonical path + volume identity, revalidate trước ghi; khác đích chạy giới hạn 2 workers |
| Cài/khôi phục từ package | Editor/import/sync đổi package cùng UUID | Plan pin hash; trước commit nếu library revision/hash thay đổi thì xem lại, không dùng file mới thay lựa chọn cũ |
| Metadata edit | Package edit cùng UUID | Có thể giữ hai draft, commit theo field revision; không ghi đè field khác |
| Xóa/purge Skill | Cài/đọc/export package cùng UUID | Chờ thao tác đang commit; export đang đọc pin package, purge không GC; xóa trước commit cài → chặn |
| Backup/export | Thay library | Dùng snapshot manifest/pinned package nhất quán; nếu không pin được thì chờ, không backup nửa cũ nửa mới |
| Restore replace / đổi storage root | Mọi writer local | Exclusive dataset migration lock; chờ/hủy tác vụ precommit, không đóng app giữa commit; sync tạm dừng, đọc dữ liệu cũ cho đến switch |
| Marketplace refresh | Tìm catalog/tải | Tìm snapshot cũ; tải pin source commit; refresh publish index mới chỉ sau hoàn tất; hủy giữ cache |
| Marketplace download | Sync/import cùng source/UUID | Stage song song giới hạn; dedup/revision lại khi commit, không tạo UUID lặp |
| Sync | Editor draft | Không mất draft, áp dụng quy tắc 16.4; conflict gói khi lưu |
| Hai sync cùng account trên máy | Sync | Gộp pending, chỉ 1 operation; máy khác dùng multi-head protocol |
| Đăng xuất/đổi account/xóa Cloud | Sync đang chạy | Hủy precommit hoặc chờ safe point; kiểm tra subject và epoch trước mọi remote commit, token cũ không được dùng sau chuyển |
| Đóng app | Operation đang chạy | Precommit cancel, commit chờ safe point hoặc journal recovery; không fake success; draft editor guard |

Retry: lỗi network/5xx/429/secondary rate limit → tôn trọng Retry-After hoặc reset server; nếu không có, backoff 2,4,8,16,32 giây + jitter, tối đa 5 lần một run. 401 refresh token tối đa một lần rồi `sync-expired`; 403 permission/invalid/license → không retry mù; quota storage → `sync-quota`, chờ user giải phóng, không auto xóa. Auto sync debounce 5 giây sau thay đổi committed, gom queue; tối thiểu 60 giây giữa các lần auto network run, kiểm tra remote khi mở app và mỗi 15 phút khi app mở và sync bật; không polling khi đóng/paused. Nếu lỗi dài, giữ queue và lần mở app tiếp theo hoặc Đồng bộ ngay. GitHub refresh một lần mỗi repo/run, concurrency 2; không search code toàn GitHub không auth; REST public thường 60 req/h/IP, đọc header rate limit thực, ưu tiên cache; không lách quota. Không có polling theo từng phím.

### 19. Mục tiêu nghiệm thu hiệu năng và trải nghiệm

Môi trường đích: MacBook Pro Apple M1, 16 GB RAM, macOS phiên bản hỗ trợ Tauri/WebKit, SSD còn ≥20 GB; chạy bản release không devtools, đo tối thiểu 30 cold start độc lập (reboot OS trước mỗi lượt nếu định nghĩa cold là cache OS lạnh; ghi rõ cách làm, không trộn với cold app process), 30 warm start và ≥50 lần mỗi thao tác tương tác cần P95. Với mỗi bộ đo: sắp xếp mẫu tăng dần, P95 theo nearest-rank `ceil(0.95*n)`, median theo định nghĩa thông thường; ghi n, phiên bản, fixture, cấu hình, median/P95/max; không loại ngoại lệ nếu không có nguyên nhân đo hỏng được ghi rõ. Tách mạng và thời gian người dùng nhập; ghi đầy đủ lượt thất bại/timeout, không thay bằng giá trị thuận lợi. Kết quả chỉ là ước lượng mẫu, không bảo đảm P95 tổng thể. Nếu cần so sánh release, giữ cùng phương pháp và thiết bị. Bộ fixture A: 1.000 Skill, 5.000 catalog entries, 20 Agent/root mappings, 50 Project, 2.000 vị trí, tổng package 500 MiB; B: 10.000 metadata entries và 1.000 ký tự mô tả; C: tên dài 400 ký tự, path 300 ký tự, chuỗi không khoảng trắng, 50 group, 40 device, popup nhiều lỗi. Số liệu sau là **mục tiêu nghiệm thu đề xuất**, chưa đo trên M1, không khẳng định đã đạt.

| Chỉ tiêu | Mục tiêu | Cách đo |
|---|---|---|
| Cold start đến danh sách có thể thao tác | ≤ 2,5 s median, ≤ 4 s P95 | Không chờ scan/remote; lần đầu có loading không khóa toàn app |
| Warm start | ≤ 1,5 s median | Tắt/mở app, cache local |
| Search/filter local | P95 ≤ 150 ms sau debounce 150 ms với 10k metadata | Đo từ input settle đến render, không network |
| Click mở popup/điều hướng | P95 ≤ 100 ms phản hồi đầu tiên | Data nặng hiện loading, không giả dữ liệu |
| Cuộn danh sách | Không mất nút/focus; mục tiêu 55–60 fps ở viewport desktop, P95 frame ≤ 25 ms | Virtualized list/pagination nếu cần, đo WebKit release |
| RAM idle | ≤ 250 MiB RSS tổng app + WebView liên quan; CPU idle median ≤ 2% một core sau 60 s | Activity Monitor/Instrument; không tính Agent đang chạy riêng |
| RAM khi quét/tải | ≤ 600 MiB RSS P95, streaming package | Không giữ ZIP + toàn bộ bytes cùng lúc; giới hạn 2 scan/IO workers |
| Quét warm không thay đổi | ≤ 3 s median cho fixture A | Cache invalidation và metadata check; hash thật chỉ khi cần, không dùng cache cho preflight ghi |
| Quét cold fixture A | ≤ 30 s median trên SSD local; nếu vượt vẫn responsive/cancel | Đo cả hash/validation; không áp cho network/ổ chậm |
| Hủy/tiến trình | Hủy phản hồi ≤ 200 ms, dừng trước safe point tiếp theo; tiến trình update tối đa 5 lần/s | Không giả tỷ lệ; partial result chính xác |
| Bố cục | 175/175 ở 7 kích thước, thêm fixture C; 0 tràn ngang ngoài vùng cuộn chủ ý, 0 nút chính bị che | Đo bounding box, scroll, focus, đọc screenshot; native WebKit bắt buộc |
| Accessibility | Tab/Shift+Tab/Enter/Escape, focus visible, tooltip/accessible name đầy đủ; text thường contrast ≥ 4.5:1 | Kiểm thử keyboard/VoiceOver; không dùng màu duy nhất |

Không lấy các mục tiêu performance làm điều kiện thay đổi thiết kế giao diện V9 đã duyệt. Nếu app native không đạt, tối ưu data/query/cache trước, giữ UI compact. Không thêm dịch vụ AI, vector DB, daemon, plugin engine hoặc cloud server để đạt hiệu năng.

### 20. Tiêu chí nghiệm thu bổ sung (AC61–AC100; xem AC101–AC120 ở §22.6)

| ID | Tình huống | Kết quả bắt buộc |
|---|---|---|
| AC61 | Slug có `--`, ký tự đầu/cuối `-`, dài 65 | Chặn portable import/editor, giữ nguồn |
| AC62 | Description >1024, compatibility >500, metadata không phải string map | Validation lỗi đúng field; không mất draft |
| AC63 | Folder name không khớp slug | Chặn portable package, không đổi tên nguồn tự động |
| AC64 | File SKILL.md rời có reference thiếu | Cảnh báo/chặn nếu cần tài nguyên, yêu cầu import folder |
| AC65 | Zip bomb, archive lồng, >100 MiB/gói, >5000 file | Dừng streaming, không tạo mục lỗi, giữ các mục đã commit |
| AC66 | Tên group có Unicode NFC tương đương | Không tạo nhóm trùng |
| AC67 | Hai file khác byte, cùng mtime/size | Preflight hash mới phát hiện khác |
| AC68 | Symlink vòng/ngoài root, case-insensitive path alias | Không follow nguy hiểm, một physical key đúng |
| AC69 | Claude enterprise và project cùng tên | Ưu tiên theo adapter, enterprise chỉ đọc |
| AC70 | Codex hai skill cùng name ở hai root | Không gộp theo name; disable config match đúng |
| AC71 | OpenCode root tương thích và nguồn HTTP | Nhận diện root local, không fetch catalog khác GitHub |
| AC72 | Gemini workspace/user trùng name | Ghi rõ ưu tiên/disabled, không xóa bản bị che |
| AC73 | Agent version chưa biết/Custom thiếu project mapping | Chưa xác minh, khóa mutation/scope không hỗ trợ |
| AC74 | Cùng candidate có protected và writable locations | Chỉ checkbox phần eligible, không mutation protected |
| AC75 | Hash giống nhiều UUID, owner hiện hữu | Owner giữ nguyên; không count trùng |
| AC76 | Batch cùng hash không owner, nhiều UUID | Chọn owner ổn định, review rõ, một physical copy |
| AC77 | Link automatic bản ngoài app | Không cấp quyền gỡ/chỉnh sửa ngầm |
| AC78 | Selection scan ẩn sau filter | Count gồm ẩn, không tự thêm candidate khác run |
| AC79 | Editor draft và remote đổi package | Giữ draft, chặn ghi đè, review conflict |
| AC80 | Editor draft và remote đổi group | Lưu content không mất group mới |
| AC81 | Active marketplace + source blocked | Mở local được, update bị chặn |
| AC82 | Trash marketplace + upstream update | Khôi phục local trước, không download tự động |
| AC83 | Cùng slug nhưng chưa xác minh nguồn | Có trên máy với cảnh báo, không Đã tải |
| AC84 | Nguồn mất mạng/cache | Không đổi mọi trạng thái thành chưa tải |
| AC85 | Metadata hai máy sửa hai field | Merge cả hai, không popup dư thừa |
| AC86 | Metadata cùng field khác giá trị | Quy tắc L, backup phục hồi được cho R (log chỉ ghi ID); retry idempotent |
| AC87 | Group xóa khi Skill chuyển vào | Chưa phân nhóm, không mất Skill |
| AC88 | Hai device công bố revision cùng base | Phát hiện hai head, merge, không overwrite branch |
| AC89 | Crash sau upload package trước revision | Orphan không thành dữ liệu active, retry an toàn |
| AC90 | Crash sau remote commit trước local baseline | Retry nhận diện op UUID, không duplicate |
| AC91 | Account A logout, account B login | Không upload A trước consent B; queue/token tách |
| AC92 | Thiếu scope Drive dù có profile | Không bật sync, local vẫn dùng |
| AC93 | Cloud reset khi máy khác lâu không mở | Epoch cũ không upload tự động, first setup lại |
| AC94 | Xóa Cloud một phần do API lỗi | Không báo success, resume cleanup đúng namespace |
| AC95 | Device bị xóa profile quay lại | Không tái tạo hồ sơ cũ, đăng ký mới có xác nhận |
| AC96 | Restore custom Agent cùng tên khác UUID | Không auto map, bỏ qua đến khi cấu hình xác nhận |
| AC97 | Backup/GC còn tham chiếu package | Không xóa bytes khi còn live reference/journal |
| AC98 | Restore replace và sync đang commit | Chờ safe point, exclusive migration, pause sync |
| AC99 | Rate limit/403/quota | Retry có giới hạn, tôn trọng server, không phát sinh phí |
| AC100 | Benchmark M1 và 175 màn native WebKit | Đo theo mục 19, không chốt release nếu còn lỗi blocker |

### 21. Nguồn chính thức và trạng thái xác minh

Đối chiếu ngày 14/12/2026. Đây là tài liệu nguồn cho các quy tắc bên ngoài, không thay thế kiểm thử theo phiên bản thật. Các ngưỡng app ở mục 16–19 là quyết định đề xuất của thiết kế, không trích từ nhà cung cấp.

1. Agent Skills specification: https://agentskills.io/specification — cấu trúc, metadata, name, description, compatibility, license.
2. Claude Code skills: https://code.claude.com/docs/en/skills — discovery, ưu tiên, namespace, bundled/enterprise.
3. Codex build skills: https://learn.chatgpt.com/docs/build-skills — repository/user/admin/system roots, same name, disable config.
4. OpenCode skills: https://opencode.ai/docs/skills/ — discovery, local sources, compatibility, IDs, precedence, permissions; phiên bản cũ cần adapter riêng.
5. Gemini CLI managing skills: https://geminicli.com/docs/cli/using-agent-skills/ — workspace/user/extension/built-in, alias và disable.
6. GitHub REST rate limits: https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api — public quota và rate handling.
7. Google Drive appDataFolder: https://developers.google.com/workspace/drive/api/guides/appdata — app-only scope, không trash trực tiếp.
8. Google Drive scopes: https://developers.google.com/workspace/drive/api/guides/api-specific-auth — quyền tối thiểu.
9. Google OAuth desktop: https://developers.google.com/identity/protocols/oauth2/native-app — desktop client/authorization flow.
10. Google Drive quotas: https://developers.google.com/workspace/drive/api/guides/quotas — Standard/Scaled, lịch thay đổi 2027, REST quota units.

Đối chiếu UI: file ZIP V9, 175 SVG tĩnh, 1 SVG tương tác, prototype và ma trận A. Phụ lục B cung cấp hợp đồng điều khiển theo màn và tham số động; không tạo thêm màn, không đổi UI, không viết backend. Mọi GAP prototype trong mục 15 vẫn là yêu cầu khi triển khai. Kiểm tra schema tài liệu và cross-reference không đồng nghĩa kiểm thử hành vi runtime. Các vấn đề mở không thể xác nhận từ tài liệu gồm phiên bản Agent cụ thể trên máy người dùng, WebKit native, giao thức sync thực tế, OAuth verification và hiệu năng đo thật; tất cả nằm trong tiêu chí nghiệm thu trước phát hành.


**Ghi chú an toàn bổ sung:** nhận diện secret và kiểm tra tĩnh chỉ là biện pháp giảm rủi ro, không chứng minh gói an toàn tuyệt đối. Không gửi nội dung nhạy cảm đến dịch vụ kiểm tra bên ngoài. Backup tự động local nằm trong thư mục dữ liệu app, mỗi bản có manifest và checksum tương thích với picker Khôi phục; đường dẫn hiển thị trong kết quả/chi tiết lỗi khi cần. Các bản sao không phải tính năng history riêng. Không yêu cầu người dùng gỡ Skill đang hoạt động chỉ để sửa metadata.


### 22. Quy tắc hoàn thiện 2.1 — các trường hợp biên bắt buộc

Mục này là phần quy phạm chuẩn, không phải danh sách tính năng mới. Giữ nguyên 175 trạng thái SVG và tất cả điều khiển V9; chỉ quy định nội dung động, trạng thái enable/disable và ngữ cảnh khi tái sử dụng component. Không sửa file SVG/HTML trong lần hoàn thiện tài liệu. Các tình huống mới dưới đây cần được nghiệm thu khi xây dựng UI/native, không khẳng định đã có trong prototype.

#### 22.1 Editor: lưu bản nháp khi nguồn thư viện thay đổi

Phân biệt rõ bản library được sửa và bản cài Agent. Khi mở `editor`, pin snapshot đầy đủ package tại `base_hash`, ghi base revision, UUID, workspace và draft text. Package staging dùng **tài nguyên của base package** cùng SKILL.md trong draft, tuyệt đối không ghép tài nguyên từ package mới thay đổi. Tên root staging phải khớp slug mới hợp lệ. Khi chỉ metadata thay đổi, không coi là xung đột package; giữ metadata mới nhất và commit content có điều kiện. Nếu draft byte giống base, không commit nội dung mới; cập nhật view nếu nguồn đã đổi. File Agent thay đổi độc lập không làm mất quyền lưu library.

| Trạng thái tại Lưu | Hiển thị / điều kiện | Kết quả |
|---|---|---|
| Draft sai YAML/validation | Inline error trong editor, Lưu khóa khi biết invalid | Giữ text và base pin; không ghi library |
| Active, base hash vẫn khớp | Lưu theo editor chuẩn | Commit package mới với metadata hiện hành, không sửa bản cài |
| Active nhưng package khác base | Dùng `import-conflict`, nội dung giải thích bản đang sửa đã thay đổi | Mặc định Giữ riêng dưới tên hiển thị khác; khóa Thay thế bản trong thư viện |
| UUID chuyển Trash hoặc đã purge | Cùng popup `import-conflict`, giải thích bản gốc không còn active | Chỉ lưu riêng nếu base snapshot còn đủ và an toàn; không hồi sinh UUID |
| Base thiếu tài nguyên/không kiểm chứng được | `error-state` (Xong/X về editor) | Giữ draft text; không tạo package thiếu; có thể sửa tiếp, hoặc Bỏ thay đổi có xác nhận |
| User chọn Bỏ qua Skill trùng tên, Hủy, X, Escape trong popup editor conflict | Trở về editor, hủy quyết định đang chờ | Giữ nguyên dirty draft, không diễn giải Bỏ qua thành xóa draft |
| User chọn Giữ riêng, nhấn Nhập | Dùng hợp đồng IMPORT_COMMIT với caller=editor; Nhập có nghĩa lưu gói draft thành bản riêng | UUID mới, hậu tố tên hiển thị, group còn tồn tại hoặc Chưa phân nhóm, giữ slug; bỏ provenance upstream đã không còn khớp; không chuyển owner Agent. Thành công mới xóa draft/recovery; hiện import-result, Xong về detail UUID mới. |
| Save conflict thất bại (hết dung lượng, revision đổi, gói lỗi) | error-state, Xong/X về editor; giữ nội dung | Không báo thành công hoặc tự bỏ draft; kiểm tra lại trước thử lần sau |

`import-conflict` dùng chính 3 radio và nút Hủy/Nhập của V9, chỉ thay nội dung ngữ cảnh và trạng thái radio. Không bổ sung nút Lưu thành bản riêng hoặc màn lịch sử. Trong ngữ cảnh editor, Bỏ qua và Nhập nếu chọn Bỏ qua đều quay lại editor, không chạy import thường; Thay thế bị khóa dù user có quyền sửa. Khi giữ riêng, tạo snapshot gói mới được kiểm tra, pin revision đích review; nếu nguồn library đổi lần nữa trước commit, review lại để hiển thị đúng thông tin, không overwrite. Người dùng có thể bỏ draft rồi Khôi phục UUID cũ bằng Trash nếu muốn; giữ riêng là lựa chọn không mất dữ liệu.

Draft recovery local là dữ liệu tạm riêng, ghi an toàn theo workspace/UUID; không sync, không chứa token, không log nội dung, không nằm trong backup xuất. Khi app crash hoặc buộc thoát, mở lại chính editor với draft chưa giải quyết (nếu nguồn đã xóa vẫn mở bản pin, lưu theo nhánh giữ riêng). Nếu nhiều draft recovery do crash cũ, mở lần lượt theo thời điểm gần nhất; rời một draft qua popup `discard-edit` hoặc lưu thành công rồi mới mở bản kế tiếp khi vào editor tương ứng. Không mở nhiều editor đồng thời. Đóng app thông thường, quay lại hoặc điều hướng khi dirty phải qua `discard-edit`; X/Escape giữ draft. Chỉ Lưu thành công hoặc Bỏ thay đổi có xác nhận mới giải phóng bản pin/recovery. Không tự xóa draft do thời gian hoặc thao tác xóa dữ liệu Cloud. Nếu recovery bytes hỏng, báo rõ lỗi, giữ phần đọc được; không cam kết khôi phục phần chưa ghi bền vững. Đây là yêu cầu lưu giữ, không phải chức năng backend đã triển khai.

#### 22.2 Quyền quản lý và luồng cài đặt/cập nhật/gỡ

Quyền OS, phạm vi root, provenance, quyền người dùng xác nhận là các điều kiện độc lập. Không diễn giải liên kết tự động thành quyền mutation. Phân loại dưới đây áp dụng nhất quán cho UI AI Agents, detail, scan, install và restore.

| Loại vị trí | Xem/liên kết | Cập nhật | Gỡ |
|---|---|---|---|
| Managed (do app cài) | Cho nếu đọc được | Qua `update-conflict`, owner active, đúng identity/hash, backup và xác nhận shared impact | Qua `uninstall`/shared confirm, kiểm tra mới và backup |
| Adopted (đã Thêm/Thêm bản riêng có xác nhận phạm vi) | Cho nếu đọc được | Như managed | Như managed |
| Unmanaged tự liên kết (owner xác minh) | Cho, không tự nâng quyền | Chỉ cho thao tác cụ thể nếu đúng owner active, identity/hash, root/writable; `update-conflict` nêu bản ngoài app, mọi Agent bị ảnh hưởng, backup; nút Áp dụng xác nhận cho lần đó | Chọn vị trí rồi xác nhận Gỡ tại popup hiện có, nội dung nêu file ngoài app và mọi consumer; chỉ cấp quyền lần đó |
| Unmanaged chưa có owner | Xem/Thêm nếu đủ điều kiện | Không cập nhật nếu chưa có owner active | Không gỡ trực tiếp khi chưa từng có owner và chưa có quyền quản lý; hướng dẫn Thêm vào thư viện/Thêm bản riêng hoặc gỡ ngoài app rồi quét lại. Ngoại lệ duy nhất: orphan sau purge có hồ sơ quyền/identity đã xác minh, xử lý theo §22.3 |
| Protected, symlink bảo vệ, system/plugin/org-managed | Chỉ đọc metadata/file an toàn, không cấp quyền | Khóa | Khóa |
| Unknown, invalid, mất quyền, untracked chưa cấp lại root | Xem lý do/Quét lại | Khóa | Khóa thao tác file; nếu xác minh đã mất chỉ dọn liên kết |

Thêm vào thư viện/Thêm bản riêng xác nhận adopt cho từng vị trí được liệt kê, không ghi trực tiếp Agent; đối với nhóm có cả protected và writable chỉ adopt subset đủ điều kiện. Nội dung helper/confirm trong popup có sẵn phải cho biết việc quản lý sau này bao gồm cập nhật và gỡ **khi người dùng yêu cầu và xác nhận**. Nếu không thể hiển thị đầy đủ phạm vi trong review, chỉ link unmanaged; không cấp adopted ngầm. Xác nhận quyền một lần không phải nút mới và không tự đổi ownership của vị trí khác. Sau update thành công app là bên đã ghi bản mới nên record có thể chuyển managed; sau gỡ record không còn active. Nếu chọn Giữ bản đang cài/Hủy, không đổi quyền. Mọi lỗi đều giữ quyền cũ.

| Hành động trong review | INSTALL_APPLY / CLOUD_COMMIT | UPDATE_APPLY | Giao diện phản hồi |
|---|---|---|---|
| Đích trống, package hợp lệ, quyền đủ | Cài mới không ghi đè | Không dùng | Sẵn sàng |
| Đích đúng hash, thiếu liên kết xác minh | Link, không copy hoặc đổi file/mtime | Không dùng | Trùng nội dung / cần liên kết |
| Đích đúng hash, đã liên kết đủ | Bỏ qua, không tính hành động commit | Không dùng | Đã cài đặt |
| Đích cùng owner, hash cũ/khác nội dung | Chặn ở review; không update | Chỉ khi user chọn Thay bằng bản thư viện và đã xác nhận đủ | Cần cập nhật/Xung đột, hướng dẫn Quay lại hoặc đóng, mở Xử lý từ detail/AI Agents |
| Owner khác hoặc nhiều hash cùng đích trong batch | Chặn | Không thay owner khác | Xung đột vị trí |
| Đích unknown/protected | Chặn | Chặn | Chưa xác minh/Chỉ đọc |

Áp dụng/Cài đặt hàng loạt chỉ enable nếu ≥1 cài mới hoặc link hợp lệ. Nếu toàn mục cần cập nhật, khóa và giải thích; không ẩn mục lỗi. Nút Xử lý dùng đúng `update-conflict` với 3 radio V9. Mặc định Giữ bản đang cài; Thay bằng bản thư viện thay **bản cài vật lý** bằng snapshot library đã xác minh, không bao giờ thay ngược library. Nút Áp dụng ở popup update chỉ hoạt động khi choice hợp lệ; Hủy thay đổi chọn rồi Áp dụng tương đương đóng không ghi. Backup lỗi, quyền hoặc identity đổi → không publish; revalidation không cấp quyền mới. Tất cả thao tác file dùng dữ liệu nguồn hiện hành, không dùng cache cũ; nếu không bảo đảm publication an toàn trước thay đổi ngoài app, chặn. UI mô phỏng có thể thể hiện trạng thái review/kết quả, không yêu cầu sửa backend ở giai đoạn này.

#### 22.3 Bản cài còn tồn tại sau khi xóa thư viện

| Trạng thái library | Record vật lý | AI Agents và hành động |
|---|---|---|
| Active | Owner active, hash xác minh | Quản lý theo §22.2 |
| Trash | Giữ UUID lịch sử, quyền và consumer; không tính count library active | Nhãn Không còn trong thư viện; Xem nội dung bản cài, gỡ có xác nhận nếu đủ quyền; cập nhật từ library bị khóa. Muốn dùng lại bản nguồn: Khôi phục Trash trước |
| Purged | `owner_skill_uuid=null`; giữ physical key, hash/identity cuối xác minh, quyền quản lý, consumers, dấu đã purge/tombstone, tên hiển thị snapshot | Xem/Quản lý vị trí/gỡ theo physical key; không mở detail library đã xóa, không cài/update từ nguồn thiếu; chỉ Thêm vào thư viện khi user chủ động nhập lại. Không tự tái gán owner cho UUID khác |
| Mất file đã xác minh | Dọn active association, giữ history/tombstone | Không hiện đã cài; nếu thao tác gỡ, báo đã không còn, không xóa gì |
| Mất quyền hoặc chưa quét | Giữ record, đánh dấu unknown | Khóa thao tác ghi/gỡ; không coi đã xóa |

Purge library không xóa quyền quản lý vật lý đã xác lập nhưng cũng không mở rộng quyền. Bản orphan managed/adopted có thể gỡ bằng `uninstall`/`scan-install-shared` từ AI Agents; không dựa UUID active hay slug hiện tại để resolve path. Bản orphan unmanaged phải có xác nhận thao tác một lần như §22.2. Gỡ vẫn yêu cầu kiểm tra identity/hash hiện hành, quyền, backup và shared impact. Nếu nội dung khác snapshot đã xác minh hoặc root không còn được cấp phép, khóa; user quét/đối chiếu lại. Sau khi Thêm thủ công tạo UUID mới, chuyển association đúng một physical key; không hồi sinh UUID đã purge. Không xóa file backup hoặc revision còn tham chiếu chỉ vì owner null. Sync profile không được biến orphan thành library active hay tự tải package đã purge. Trong restore từ thiết bị khác, record thiếu UUID active báo thiếu Skill và bỏ qua. Đây là cách giữ yêu cầu quản lý Skill có sẵn mà không biến xóa thư viện thành gỡ cài.

#### 22.4 Bản sao xung đột: phạm vi lưu, khôi phục và xóa

Bản sao được tạo trước khi chọn một phía làm mất phiên bản còn lại; chọn Giữ cả hai thì hai bản library đã bảo toàn nội dung, không cần tạo thêm bản sao trùng nếu không có trường metadata thua. Nếu metadata-only conflict, bản sao lưu metadata thua cùng tham chiếu package đủ để phục hồi. Danh sách `sync-conflict-backups` chỉ gồm snapshot Skill có đủ dữ liệu để phục hồi thành Skill mới; không đưa record nhóm/kho/tùy chọn độc lập vào nút Khôi phục bản sao Skill. Metadata nhóm/kho/tùy chọn thua được bảo toàn trong snapshot backup dataset local, phục hồi theo luồng `restore` có review, không giả thành Skill. Bản sao có `backup_id` ổn định theo conflict ID và revision phía bị thay, origin subject/dataset/epoch, manifest, hash, context an toàn, timestamp và nơi lưu. Không ghi token, path máy nguồn hoặc secret vào bản Cloud. Giữ bytes local nếu package remote bị thay; nếu không đọc đủ snapshot thua thì không commit quyết định phá dữ liệu. Phân biệt backup thường trước update/gỡ với conflict backup sync.

| Nơi lưu | Hiển thị tại UI hiện có | Khôi phục | Xóa |
|---|---|---|---|
| Conflict backup local đúng subject/epoch | `sync-conflict-backups`; local có thể đọc dù mất mạng nếu account session vẫn được phép | Khôi phục bản sao tạo UUID mới | Không tự xóa, không bị xóa theo purge item hoặc Cloud reset |
| Conflict backup Drive đúng subject/epoch | Cùng danh sách, dedup với local bằng backup_id, hiện nguồn Drive nếu chưa tải | Tải và verify rồi tạo UUID mới; lỗi mạng giữ danh sách và không tạo mục giả | `sync-delete` xóa bản remote cùng dataset; không xóa local |
| Backup local cũ sau logout, đổi account hoặc reset | Không hiện trong danh sách sync account khác/epoch mới | File backup riêng trong thư mục dữ liệu app, tương thích picker `restore` hiện có; dùng gộp dữ liệu/giữ bản hiện có; phục hồi conflict tạo UUID mới, không overwrite | Người dùng quản lý file backup local ngoài app; không nút xóa riêng trong V9 |
| Backup tự động trước cập nhật/gỡ/restore | Qua thư mục backup local và `restore` | Theo manifest, không tự ghi lại Agent | Retention §17.4: chỉ GC khi >30 ngày VÀ ngoài 3 bản gần nhất VÀ không tham chiếu |

Bản sao local bền vững là yêu cầu trước commit chọn một phía. Bản portable đủ an toàn, đúng consent và đủ quota được upload cùng revision giải quyết conflict; nếu backup an toàn nhưng upload lỗi/quota, giữ pending, chưa báo sync hoàn tất; nếu gói có secret/bị policy chặn, chỉ lưu local, không retry upload và báo giới hạn rõ ràng. Nếu không thể giữ bản thua an toàn local, chặn thao tác destructive. Không biến log thành backup. Khôi phục `sync-conflict-backups` chỉ trong namespace/epoch đang xác thực; backup không tự mất sau restore. Không dùng reset Cloud để xóa local, không auto upload lại bản local thuộc epoch cũ. Khi phục hồi chủ động từ picker local vào workspace đã gắn account, chỉ bản library mới đã được chấp nhận mới tham gia sync theo consent workspace hiện hành; không tự tái đưa backup record cũ lên Drive. Dung lượng Cloud hiển thị chỉ dữ liệu remote xác minh được; đếm backup dedup trong scope, không cộng gấp đôi local và remote.

#### 22.5 Đổi tài khoản: xác nhận đúng dữ liệu, không đồng bộ nhầm

Một thư viện local hiển thị, không thêm trình chuyển workspace. Giữ tài khoản, workspace binding, consent snapshot và queue theo subject/epoch. Tài khoản Google là `sub` đã xác minh; email/avatar chỉ hiển thị. Các lần khởi động đăng nhập lại tự động chỉ tiếp tục khi cùng subject + binding + epoch có consent còn hợp lệ; đăng nhập account khác hoặc workspace đã đổi nguồn phải xác nhận lần đầu lại, ngay cả khi account đó từng dùng trước đây.

Trong `sync-first-new`/`sync-first-existing` khi đổi account/binding, sử dụng vùng mô tả sẵn có, không thêm field hoặc nút:

- Tài khoản đích: email/tên đã xác minh. Nếu workspace từng sync account khác, hiện cảnh báo dữ liệu trên máy có thể thuộc tài khoản trước, không tự hiện email của account cũ nếu không cần.
- Nêu số Skill library active đủ điều kiện upload, số bị chặn vì thiếu gói/secret/chưa được chấp nhận; số nhóm, tùy chọn kho, hồ sơ thiết bị hiện tại hợp lệ sẽ đồng bộ. Không liệt kê hay upload path, token, draft, bản cài chưa chấp nhận hoặc backup account cũ.
- `Bắt đầu đồng bộ`: xác nhận upload dữ liệu local đủ điều kiện vào Drive account đích. `Khôi phục thư viện`: xác nhận **hợp nhất hai chiều**, nhận bản Drive và có thể gửi library local đủ điều kiện vào account đích; không phải nút tải-only. Hiện rõ ý nghĩa ngay cạnh nút bằng mô tả; `Tự động đồng bộ` chỉ hiệu lực sau consent. Nếu không muốn gửi library đang có, chọn Để sau, dùng backup/xóa library theo UI hiện có rồi quay lại; không yêu cầu xóa bản cài Agent.
- Consent lần đầu/đổi binding gắn `subject + workspace UUID + epoch + local revision/snapshot hash + remote revision/head set + phạm vi`. Sau khi đã gắn binding hợp lệ, thay đổi bình thường do người dùng thực hiện trong cùng workspace được đồng bộ theo phạm vi đã cấp, không yêu cầu xác nhận lại mỗi lần chỉnh Skill; vẫn phải kiểm tra dữ liệu an toàn, revision, xung đột và đúng account. Trước commit kiểm tra lại; thay đổi đáng kể (mục upload mới/đổi tài khoản/đổi nguồn) yêu cầu review mới, không tự dùng consent trước. Lần đầu backup local đủ để khôi phục trước khi merge khác binding. Không dùng queue, baseline, conflict backup, profile hoặc token của account trước như đầu vào account mới. Hồ sơ bản cài hiện tại chỉ tái lập từ trạng thái xác minh và item library được chấp nhận, không sao chép lịch sử/profile của account cũ.

| Thao tác | Kết quả |
|---|---|
| Đăng nhập bị hủy/lỗi | Không đổi local, không sync |
| OAuth thành công nhưng Để sau/X/Escape ở first setup | Giữ local, account đích có thể hiển thị nhưng sync paused/chưa consent; không upload/download nội dung; không tạo baseline/profile remote |
| Xem trước và xác nhận hợp lệ | Backup local nếu đổi binding, merge/commit an toàn; chỉ gắn binding mới sau verify, queue mới thuộc account đích |
| Mạng/quota/lỗi giữa merge | Giữ local và pending đúng namespace; không báo hoàn tất, nếu consent snapshot đổi yêu cầu review lại |
| Đăng xuất | Dừng sync, token local bị xóa, giữ local/Drive; queue cũ tách biệt |
| Quay lại A sau khi từng sync B | First setup lại, không tự đẩy library đã trộn B sang A |
| Xóa Cloud / epoch đổi | Dừng sync, giữ local, phải xác nhận first setup lại; không upload lại bản sao/reset cũ |

First setup cần phân biệt chỉ kiểm tra metadata manifest tối thiểu (để biết có dataset) với tải nội dung; trước consent không tải package hoặc hợp nhất dữ liệu. Nếu chưa thể xác minh account/dataset thì hiển thị lỗi hiện có, không cho commit. Người dùng không cần thiết lập OAuth riêng, không cài thêm ứng dụng. Các thay đổi copy/consent chỉ là đặc tả nội dung động của popup V9, không thêm UI chọn scope đồng bộ từng Skill.

#### 22.6 Tiêu chí nghiệm thu bổ sung và truy vết

Các ca dưới đây bổ sung AC01–AC100, không thay thế các ca cũ. Tất cả là yêu cầu **chưa chạy trên backend thật**, trong đó điều kiện hiển thị và điều hướng có thể nghiệm thu bằng prototype trước. Một ca lỗi safety không được bù bằng điểm thẩm mỹ hoặc trung bình; chưa chạy thì ghi chưa kiểm chứng.

| ID | Tình huống | Điều kiện đạt |
|---|---|---|
| AC101 | Editor dirty; remote đổi package | Lưu mở import-conflict đúng caller; Replace khóa, giữ draft và base package, file nguồn không bị ghi |
| AC102 | Editor chọn Giữ riêng rồi Nhập | UUID mới, đủ tài nguyên base + draft, không đổi bản cài/owner cũ; xóa recovery chỉ sau verify |
| AC103 | Editor conflict chọn Bỏ qua/Hủy/X/Escape | Về editor giữ nguyên draft, không có commit |
| AC104 | Library bị Trash/purge trong lúc editor dirty | Lưu riêng nếu base đủ; không hồi sinh UUID; base thiếu báo lỗi và giữ draft |
| AC105 | Crash có draft đã lưu recovery | Mở lại editor với nội dung recovery, không auto-save library, không sync draft |
| AC106 | Cài/restore chỉ có các vị trí cần cập nhật | Áp dụng/Cài hàng loạt khóa, hiển thị lý do, không thay file |
| AC107 | Update chọn Thay bằng bản thư viện | Backup file đang cài; thay đúng đích và consumer; library hash không đổi, không chạm vị trí khác |
| AC108 | Update chọn Giữ bản đang cài hoặc Hủy | Không ghi file, không chuyển quyền, vẫn hiển thị khác nội dung khi còn khác |
| AC109 | Quét auto-link bản unmanaged | Owner được link nhưng không có quyền mutation ngầm, không copy file |
| AC110 | Gỡ/cập nhật bản unmanaged có đủ điều kiện | Popup hiện có nêu bản ngoài app, đích/consumer, quyền một lần; hủy giữ file, xác nhận chỉ tác động đích đã kiểm tra |
| AC111 | Quét nhóm có protected và writable, chọn Thêm | Chỉ adopt subset đã xác nhận; protected giữ chỉ đọc; không ghi file Agent |
| AC112 | Trash rồi purge Skill vẫn đang cài | Bản cài còn, owner null sau purge, ledger/hash/quyền còn; không count library, không tự nhập lại |
| AC113 | Gỡ orphan managed đã xác minh | Gỡ đúng physical path/consumer, không cần UUID active, backup; không xóa library khác |
| AC114 | Orphan mất quyền hoặc nội dung đổi | Khóa gỡ, không suy ra file mất, không xóa bản ngoài app |
| AC115 | Conflict có bản sao local và Drive cùng ID | Một dòng backup, count đúng; restore tạo UUID mới, không tự xóa backup |
| AC116 | Xóa Cloud có conflict backup local | Chỉ xóa remote; local còn, không hiện ở account/epoch khác; phục hồi chủ động qua picker local |
| AC117 | Backup thiếu gói/quota/mất mạng khi restore | Không tạo Skill giả, giữ backup; báo trạng thái thật, có thể retry |
| AC118 | Đổi A → B, Để sau hoặc X/Escape | Không upload/download package, không áp dụng workspace mới; giữ local và queue A riêng |
| AC119 | Quay lại A sau merge B, hoặc snapshot thay đổi sau consent | First setup/review mới bắt buộc, không push tự động; hiển thị đúng account và phạm vi |
| AC120 | Đo hiệu năng M1 theo §19 | ≥30 cold, ≥30 warm, ≥50 tương tác đo P95; báo n/median/P95/max và thất bại; chưa đo không được đánh dấu đạt |

**Đối chiếu tám điểm rà soát 2.0:** UPDATE_CHOICE/UPDATE_APPLY → AC107–108; Editor draft → AC101–105; INSTALL_APPLY/CLOUD_COMMIT → AC106–107; quyền quản lý → AC109–111; trash/purge → AC112–114; bản sao → AC115–117; đổi account → AC118–119; P95 → AC120. Không thêm mã nút hoặc SVG; các trạng thái động được quy định trong bảng trên. Các khác biệt hành vi V9 đã ghi ở §15 vẫn là yêu cầu tích hợp khi phát triển, không coi đã sửa prototype.

---

<a id="phan-ii"></a>

## Phần II — PHỤ LỤC A — MA TRẬN 175 MÀN HÌNH VÀ NÚT UI V9

Đi kèm **Phần I — Đặc tả chức năng và logic** và **Phần III — Phụ lục B**. Danh sách này được tạo từ chính UI Kit V9, không phải danh mục giả định. Đã mở 175 scenario của `Skill_Manager_Prototype.html` bằng Chromium ở 1280 × 800 và đối chiếu tập ID với 175 file `svg/*.svg` trong ZIP. Số ID khớp: 175/175; không có page error trong lượt thu thập. Đây là phép kiểm kê điều khiển, không phải chạy lại 1.225 ca responsive hay xác nhận toàn bộ hành vi backend.

**Cách đọc:** ID màn chính là tên file SVG không đuôi. “Mục đặc tả” trỏ đến số mục trong tài liệu chính, nơi định nghĩa hành vi, điều kiện, dữ liệu và trường hợp lỗi của các nút. Nhãn trong ngoặc vuông sau tên nút là accessible name khi khác chữ hiển thị. Checkbox/radio và nút khóa ghi theo dữ liệu của đúng scenario. Khi có modal, chỉ ghi điều khiển của modal (nền inert); khi không có modal, ghi điều khiển chính của trang. 1.385 lần xuất hiện điều khiển trong 175 trạng thái mẫu (bao gồm 3 input chọn file nội bộ và các điều khiển lặp). Không phải 1.385 chức năng độc lập. Các hành động động bổ sung, shortcut và sidebar được mô tả ở bảng chung bên dưới. Prototype có dữ liệu test, những nhãn có chữ “mẫu” không phải nhãn production.

### Điều khiển toàn cục và điều khiển có điều kiện

| Điều khiển | Hiện khi | Mục đặc tả / hành vi |
|---|---|---|
| Thu gọn / mở sidebar | Mọi trang, ngoài modal | §2: mở/thu gọn, giữ trạng thái |
| Thư viện; Marketplace; AI Agents; Cài đặt | Mọi trang | §2: điều hướng, guard editor chưa lưu |
| Nhóm Skill [tên] | Sidebar đầy đủ | §4.2: lọc theo nhóm, count active |
| Thêm nhóm; Quản lý nhóm | Sidebar mở; quản lý khi nhóm người dùng đang chọn | §4.2: tạo/đổi/xóa nhóm |
| Đăng nhập / Tài khoản Google | Footer sidebar | §9.2: login/account, status nhỏ |
| Đóng thông báo | Có toast | §2.2: ẩn toast, không hoàn tác operation |
| Đóng hộp thoại; Xong; Hủy; Để sau; Quay lại | Theo từng modal | §2.2: đóng/hủy/giữ draft đúng ngữ cảnh; không commit ngoài xác nhận |
| Hiển thị thêm | Marketplace > 20 kết quả | §8.2: tăng giới hạn hiển thị thêm 20 |
| Bộ lọc đang dùng; chip danh mục/trạng thái/sắp xếp × | Có filter Marketplace | §8.2: mở/loại filter tương ứng |
| Có trên máy / Xem Skill trên máy; Trong thùng rác / Khôi phục Skill; Bị chặn | Theo trạng thái source Marketplace | §8.3: scan compare/detail, Trash restore, block |
| Gỡ cài đặt trong chế độ manage; Quản lý vị trí [path] trong popup uninstall | Có bản cài tương ứng | §7.1/7.5: chọn và xác nhận vị trí vật lý, không gỡ cả nhóm tự động |
| Mở thư viện trong scan detail | Có Skill đã liên kết | §6.4: điều hướng tới owner đã xác minh |
| Tự động đồng bộ; Bản sao xung đột (N); Tiếp tục đồng bộ | Đã đăng nhập, hoặc có backup/paused | §9.4/9.5: đúng trạng thái; không tạo dữ liệu giả |
| Xem thông tin nguồn → Quay lại; Tôi đã xem xét nguồn mới | Review nguồn / update có cảnh báo | §8.5: review và chấp nhận riêng |
| Giữ trạng thái xóa trên máy hoặc Drive | Conflict xóa/sửa theo phía | §9.4: tombstone có xác nhận và backup |
| File ZIP / SKILL.md / Thư mục; vùng kéo thả | Popup Nhập | §5.1: mở picker tương ứng, validate gói; pickzip/pickmd/pickdir là input nội bộ |
| references/; scripts/; tên file động | Chi tiết Skill / tab Tệp | §4.3, §8.2: đọc tệp thật, không chạy script |
| Cmd/Ctrl+K; Escape; Tab/Shift+Tab | Tùy ngữ cảnh | §2.2: tìm kiếm, đóng/guard, focus trap |

### Tổng kiểm kê

Bản 2.1 giữ nguyên kết quả kiểm kê UI V9. Xem Phụ lục B để tra điều kiện, action, đầu vào, kết quả và lỗi theo từng lượt điều khiển; Phụ lục A này chỉ là bằng chứng nhãn/trạng thái mẫu, không dùng fixture làm quy tắc production.

| Nhóm | Số trạng thái |
|---|---:|
| A1. Thư viện, AI Agents và Cài đặt | 62 |
| A2. Marketplace GitHub | 39 |
| A3. Tài khoản, đồng bộ và khôi phục | 43 |
| A4. Quét Skill và tích hợp chống trùng | 31 |
| **Tổng** | **175** |

### A1. Thư viện, AI Agents và Cài đặt (62 trạng thái)

#### `library.svg`

**Tình huống:** Thư viện mặc định: tất cả Skill active.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.1.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `3 Agent [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `2 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `1 Agent [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `1 Agent [Cài đặt UI Designer]`; `Thao tác UI Designer`.

#### `prompt-ai.svg`

**Tình huống:** Mở nhóm Prompt AI, danh sách và số lượng theo nhóm.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.1; 4.2.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `2 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`.

#### `sidebar-collapsed.svg`

**Tình huống:** Thu gọn sidebar, giữ trang và chức năng.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 2.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `3 Agent [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `2 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `1 Agent [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `1 Agent [Cài đặt UI Designer]`; `Thao tác UI Designer`.

#### `search-results.svg`

**Tình huống:** Có từ khóa khớp, danh sách đã lọc.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.1.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `2 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`.

#### `empty-search.svg`

**Tình huống:** Không có kết quả; xóa tìm kiếm/bộ lọc.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.1.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Xóa bộ lọc`.

#### `multi-select.svg`

**Tình huống:** Chọn nhiều Skill; thanh thao tác hàng loạt hiện.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.1; 4.4; 7.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Cài đặt`; `Xuất`; `Khác`; `Bỏ chọn`; `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (đã chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `3 Agent [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (đã chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (đã chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `2 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `1 Agent [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `1 Agent [Cài đặt UI Designer]`; `Thao tác UI Designer`.

#### `filter.svg`

**Tình huống:** Mở bộ lọc/sắp xếp thư viện; Áp dụng cập nhật view.  
**Ngữ cảnh:** Bộ lọc và sắp xếp · Popup · **Mục đặc tả:** 4.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Tất cả Skill` (đã chọn; radio); `Đã cài đặt` (chưa chọn; radio); `Chưa cài đặt` (chưa chọn; radio); `Cần cập nhật / xung đột` (chưa chọn; radio); `Tên A–Z` (đã chọn; radio); `Tên Z–A` (chưa chọn; radio); `Hủy`; `Áp dụng`.

#### `detail.svg`

**Tình huống:** Chọn một dòng Skill; panel chi tiết và cài đặt.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.3.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `3 Agent [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `2 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `1 Agent [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `1 Agent [Cài đặt UI Designer]`; `Thao tác UI Designer`; `Đóng chi tiết`; `Sửa thông tin`; `Quản lý cài đặt`; `Xử lý` ×2; `SKILL.md`; `references/`; `scripts/`; `Xuất`; `Thư mục`; `Xóa khỏi thư viện`.

#### `skill-menu.svg`

**Tình huống:** Menu thao tác một Skill.  
**Ngữ cảnh:** Thao tác Skill · Popup · **Mục đặc tả:** 4.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Chi tiết`; `Chỉnh sửa thông tin`; `Xuất Skill`; `Di chuyển nhóm`; `Mở thư mục`; `Xóa khỏi thư viện`; `Xong`.

#### `metadata.svg`

**Tình huống:** Chỉnh tên hiển thị, mô tả override, nhóm.  
**Ngữ cảnh:** Chỉnh sửa thông tin · Popup · **Mục đặc tả:** 4.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Tên hiển thị` (ô nhập); `Mô tả ngắn` (vùng nhập nhiều dòng); `Nhóm Skill` (chọn: Nội dung, Prompt AI, Thiết kế, Coding, Chưa phân nhóm); `Hủy`; `Lưu`.

#### `markdown.svg`

**Tình huống:** Xem SKILL.md chỉ đọc.  
**Ngữ cảnh:** Prompt Engineer / SKILL.md Chỉnh sửa · Trang/panel · **Mục đặc tả:** 4.3.

**Điều khiển V9:** `Quay lại chi tiết`; `Chỉnh sửa`.

#### `editor.svg`

**Tình huống:** Chỉnh sửa SKILL.md; Lưu kiểm tra nội dung.  
**Ngữ cảnh:** Prompt Engineer / SKILL.md Lưu · Trang/panel · **Mục đặc tả:** 4.3.

**Điều khiển V9:** `Quay lại chi tiết`; `Lưu`; `Nội dung chỉnh sửa` (vùng nhập nhiều dòng).

#### `discard-edit.svg`

**Tình huống:** Rời editor có draft chưa lưu; chọn giữ/bỏ.  
**Ngữ cảnh:** Bỏ thay đổi? · Popup · **Mục đặc tả:** 2; 4.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Tiếp tục chỉnh sửa`; `Bỏ thay đổi`.

#### `import-source.svg`

**Tình huống:** Chọn file/thư mục, kéo thả hoặc URL GitHub.  
**Ngữ cảnh:** Nhập Skill · Popup · **Mục đặc tả:** 5.1; 8.4.

**Điều khiển V9:** `Đóng hộp thoại`; `File ZIP`; `SKILL.md`; `Thư mục`; `pickzip` (input picker nội bộ, không phải nút hiển thị); `pickmd` (input picker nội bộ, không phải nút hiển thị); `pickdir` (input picker nội bộ, không phải nút hiển thị); `Nhập từ URL GitHub`; `Dùng dữ liệu mẫu`; `Xong`.

#### `import-preview.svg`

**Tình huống:** Preview ứng viên và nhóm đích.  
**Ngữ cảnh:** Nhập Skill · Popup · **Mục đặc tả:** 5.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Nhóm Skill` (chọn: Nội dung, Prompt AI, Thiết kế, Coding, Chưa phân nhóm); `Hủy`; `Tiếp tục`.

#### `import-conflict.svg`

**Tình huống:** Khác nội dung/trùng tên; quyết định nhập.  
**Ngữ cảnh:** Nhập Skill · Popup · **Mục đặc tả:** 5.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Bỏ qua Skill trùng tên` (đã chọn; radio); `Thay thế bản trong thư viện` (chưa chọn; radio); `Giữ riêng dưới tên hiển thị khác` (chưa chọn; radio); `Hủy`; `Nhập`.

#### `import-result.svg`

**Tình huống:** Kết quả nhập, số gói đã thêm/bỏ qua.  
**Ngữ cảnh:** Kết quả nhập · Popup · **Mục đặc tả:** 5.1; 2.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `export-single.svg`

**Tình huống:** Xuất một Skill, chọn định dạng/vị trí.  
**Ngữ cảnh:** Xuất Skill · Popup · **Mục đặc tả:** 5.2.

**Điều khiển V9:** `Đóng hộp thoại`; `ZIP` (đã chọn; radio); `Thư mục` (chưa chọn; radio); `Vị trí xuất` (ô nhập); `Hủy`; `Xuất`.

#### `export-bulk.svg`

**Tình huống:** Xuất nhiều Skill, cùng cơ chế export.  
**Ngữ cảnh:** Xuất Skill · Popup · **Mục đặc tả:** 5.2.

**Điều khiển V9:** `Đóng hộp thoại`; `ZIP` (đã chọn; radio); `Thư mục` (chưa chọn; radio); `Vị trí xuất` (ô nhập); `Hủy`; `Xuất`.

#### `install-single.svg`

**Tình huống:** Chọn Agent/scope cho một Skill.  
**Ngữ cảnh:** Cài đặt Skill · Popup · **Mục đặc tả:** 7.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code` (chưa chọn; checkbox); `Codex` (chưa chọn; checkbox); `OpenCode` (chưa chọn; checkbox); `Gemini CLI` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Global`; `Project`; `Hủy`; `Tiếp tục` (khóa ở trạng thái mẫu).

#### `install-bulk.svg`

**Tình huống:** Chọn Agent/scope cho nhiều Skill.  
**Ngữ cảnh:** Cài đặt Skill · Popup · **Mục đặc tả:** 7.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code` (chưa chọn; checkbox); `Codex` (chưa chọn; checkbox); `OpenCode` (chưa chọn; checkbox); `Gemini CLI` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Global`; `Project`; `Hủy`; `Tiếp tục` (khóa ở trạng thái mẫu).

#### `install-project.svg`

**Tình huống:** Chọn Project và nhập đường dẫn local.  
**Ngữ cảnh:** Cài đặt Skill · Popup · **Mục đặc tả:** 7.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code` (chưa chọn; checkbox); `Codex` (đã chọn; checkbox); `OpenCode` (chưa chọn; checkbox); `Gemini CLI` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Global`; `Project`; `Đường dẫn dự án` (ô nhập); `Hủy`; `Tiếp tục`.

#### `install-review.svg`

**Tình huống:** Xem kế hoạch cài; phân loại từng đích.  
**Ngữ cảnh:** Xác nhận cài đặt · Popup · **Mục đặc tả:** 7.2; 7.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Áp dụng`.

#### `install-result.svg`

**Tình huống:** Kết quả cài, link, skip và lỗi.  
**Ngữ cảnh:** Kết quả cài đặt · Popup · **Mục đặc tả:** 7.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `update-conflict.svg`

**Tình huống:** Giữ bản cài hoặc thay bản library có backup.  
**Ngữ cảnh:** Xử lý xung đột · Popup · **Mục đặc tả:** 7.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Giữ bản đang cài` (đã chọn; radio); `Thay bằng bản thư viện (sao lưu trước)` (chưa chọn; radio); `Hủy thay đổi` (chưa chọn; radio); `Hủy`; `Áp dụng`.

#### `uninstall.svg`

**Tình huống:** Chọn vị trí gỡ, không xóa library.  
**Ngữ cảnh:** Gỡ cài đặt Skill · Popup · **Mục đặc tả:** 7.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code · Global` (chưa chọn; checkbox); `Codex · Global` (đã chọn; checkbox); `Hủy`; `Gỡ bỏ`.

#### `delete-skill.svg`

**Tình huống:** Chuyển Skill library vào thùng rác.  
**Ngữ cảnh:** Xóa Skill khỏi thư viện · Popup · **Mục đặc tả:** 5.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Xóa`.

#### `add-group.svg`

**Tình huống:** Tạo nhóm mới.  
**Ngữ cảnh:** Thêm nhóm Skill · Popup · **Mục đặc tả:** 4.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Tên nhóm` (ô nhập); `Hủy`; `Lưu`.

#### `edit-group.svg`

**Tình huống:** Quản lý tên/xóa nhóm người dùng.  
**Ngữ cảnh:** Quản lý nhóm · Popup · **Mục đặc tả:** 4.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Tên nhóm` (ô nhập); `Xóa nhóm`; `Hủy`; `Lưu`.

#### `delete-group.svg`

**Tình huống:** Xóa nhóm, chuyển Skill sang Chưa phân nhóm.  
**Ngữ cảnh:** Xóa nhóm · Popup · **Mục đặc tả:** 4.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Xóa nhóm`.

#### `bulk-menu.svg`

**Tình huống:** Menu thao tác nhiều Skill.  
**Ngữ cảnh:** Thao tác hàng loạt · Popup · **Mục đặc tả:** 4.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Di chuyển nhóm`; `Gỡ cài đặt`; `Xóa khỏi thư viện`; `Xong`.

#### `move-group.svg`

**Tình huống:** Chọn nhóm đích và di chuyển.  
**Ngữ cảnh:** Di chuyển nhóm · Popup · **Mục đặc tả:** 4.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Nhóm đích` (chọn: Nội dung, Prompt AI, Thiết kế, Coding, Chưa phân nhóm); `Hủy`; `Di chuyển`.

#### `agents.svg`

**Tình huống:** Danh sách Agent, quét và cấu hình.  
**Ngữ cảnh:** AI Agents Quét Thêm Agent · Trang/panel · **Mục đặc tả:** 6.1.

**Điều khiển V9:** `Quét`; `Thêm Agent`; `Quét Skill`; `Phạm vi quét`; `Quản lý` ×4; `Cấu hình` ×4.

#### `agent-detail.svg`

**Tình huống:** Chi tiết Agent, bản cài, trạng thái và thao tác.  
**Ngữ cảnh:** Codex Cấu hình · Trang/panel · **Mục đặc tả:** 6.1; 7.4; 7.5.

**Điều khiển V9:** `Quay lại Agents`; `Cấu hình`; `Quét Skill`; `Phạm vi quét`; `Chi tiết`; `Gỡ cài đặt` ×3; `Xử lý` ×2.

#### `agent-config.svg`

**Tình huống:** Sửa cấu hình Agent hiện có.  
**Ngữ cảnh:** Cấu hình Agent · Popup · **Mục đặc tả:** 6.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Tên Agent` (ô nhập); `Thư mục Skill (Global)` (ô nhập); `Hủy`; `Lưu`.

#### `agent-custom.svg`

**Tình huống:** Thêm Agent tùy chỉnh.  
**Ngữ cảnh:** Thêm Agent tùy chỉnh · Popup · **Mục đặc tả:** 6.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Tên Agent` (ô nhập); `Thư mục Skill (Global)` (ô nhập); `Hủy`; `Lưu`.

#### `scan.svg`

**Tình huống:** Popup quét Agent cũ, tái sử dụng engine scan mới.  
**Ngữ cảnh:** Quét AI Agents · Popup · **Mục đặc tả:** 6.1; 6.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Quét`.

#### `scan-result.svg`

**Tình huống:** Kết quả nhận diện Agent dạng tổng hợp.  
**Ngữ cảnh:** Kết quả quét · Popup · **Mục đặc tả:** 6.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `settings.svg`

**Tình huống:** Trang Cài đặt khi chưa đăng nhập.  
**Ngữ cảnh:** Cài đặt · Trang/panel · **Mục đặc tả:** 11; 9; 6.

**Điều khiển V9:** `Đăng nhập`; `Theo dõi thư mục` (đã chọn; checkbox); `Quản lý`; `Thay đổi` ×2; `Sao lưu`; `Khôi phục`; `Mở`; `Xem`.

#### `storage.svg`

**Tình huống:** Thay thư mục library.  
**Ngữ cảnh:** Thư mục lưu trữ · Popup · **Mục đặc tả:** 11.

**Điều khiển V9:** `Đóng hộp thoại`; `Thư mục thư viện` (ô nhập); `Hủy`; `Lưu`.

#### `language.svg`

**Tình huống:** Chọn ngôn ngữ; English khóa trong V9.  
**Ngữ cảnh:** Ngôn ngữ · Popup · **Mục đặc tả:** 11.

**Điều khiển V9:** `Đóng hộp thoại`; `Tiếng Việt` (đã chọn; radio); `English` (chưa chọn; radio; khóa ở trạng thái mẫu); `Xong`.

#### `backup.svg`

**Tình huống:** Chọn đích sao lưu local.  
**Ngữ cảnh:** Sao lưu thư viện · Popup · **Mục đặc tả:** 5.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Thư mục lưu bản sao` (ô nhập); `Hủy`; `Sao lưu`.

#### `restore.svg`

**Tình huống:** Chọn file backup local.  
**Ngữ cảnh:** Khôi phục thư viện · Popup · **Mục đặc tả:** 5.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Chọn file sao lưu mẫu`; `Xong`.

#### `restore-review.svg`

**Tình huống:** Chọn gộp hoặc thay thế library.  
**Ngữ cảnh:** Khôi phục thư viện · Popup · **Mục đặc tả:** 5.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Gộp dữ liệu, giữ bản hiện có` (đã chọn; radio); `Thay thế dữ liệu thư viện` (chưa chọn; radio); `Hủy`; `Khôi phục`.

#### `trash.svg`

**Tình huống:** Danh sách Trash, khôi phục/xóa hẳn.  
**Ngữ cảnh:** Thùng rác · Popup · **Mục đặc tả:** 5.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Khôi phục [Khôi phục Thumbnail Designer]`; `Xóa hẳn [Xóa hẳn Thumbnail Designer]`; `Xong`.

#### `purge-trash.svg`

**Tình huống:** Xác nhận xóa vĩnh viễn khỏi library.  
**Ngữ cảnh:** Xóa vĩnh viễn · Popup · **Mục đặc tả:** 5.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Xóa hẳn`.

#### `logs.svg`

**Tình huống:** Nhật ký thao tác và lỗi.  
**Ngữ cảnh:** Nhật ký lỗi · Popup · **Mục đặc tả:** 11.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `error-state.svg`

**Tình huống:** Popup lỗi thao tác chung.  
**Ngữ cảnh:** Không thể cài đặt · Popup · **Mục đặc tả:** 13.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `files.svg`

**Tình huống:** Xem tài nguyên trong thư mục Skill.  
**Ngữ cảnh:** references/ · Popup · **Mục đặc tả:** 4.3.

**Điều khiển V9:** `Đóng hộp thoại`; `guide.md`; `Xong`.

#### `empty-library.svg`

**Tình huống:** Nhóm/library rỗng, CTA nhập.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.1.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Nhập Skill`.

#### `backup-result.svg`

**Tình huống:** Kết quả sao lưu.  
**Ngữ cảnh:** Kết quả sao lưu · Popup · **Mục đặc tả:** 5.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `import-progress.svg`

**Tình huống:** Đang nhập, có Hủy.  
**Ngữ cảnh:** Đang nhập Skill · Popup · **Mục đặc tả:** 5.1; 2.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `install-progress.svg`

**Tình huống:** Đang cài, có Hủy tại điểm an toàn.  
**Ngữ cảnh:** Đang cài đặt Skill · Popup · **Mục đặc tả:** 7.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `export-progress.svg`

**Tình huống:** Đang xuất, có Hủy.  
**Ngữ cảnh:** Đang xuất Skill · Popup · **Mục đặc tả:** 5.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `scan-progress.svg`

**Tình huống:** Đang quét Agent, có Hủy.  
**Ngữ cảnh:** Đang quét Agent · Popup · **Mục đặc tả:** 6.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `backup-progress.svg`

**Tình huống:** Đang sao lưu, có Hủy.  
**Ngữ cảnh:** Đang sao lưu · Popup · **Mục đặc tả:** 5.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `restore-progress.svg`

**Tình huống:** Đang khôi phục local, có Hủy.  
**Ngữ cảnh:** Đang khôi phục · Popup · **Mục đặc tả:** 5.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `export-result.svg`

**Tình huống:** Kết quả xuất, vị trí/tệp.  
**Ngữ cảnh:** Kết quả xuất · Popup · **Mục đặc tả:** 5.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `restore-result.svg`

**Tình huống:** Kết quả khôi phục local.  
**Ngữ cảnh:** Kết quả khôi phục · Popup · **Mục đặc tả:** 5.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `invalid-import.svg`

**Tình huống:** Gói nhập không hợp lệ/đường dẫn nguy hiểm.  
**Ngữ cảnh:** Không thể nhập Skill · Popup · **Mục đặc tả:** 5.1; 13.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `empty-trash.svg`

**Tình huống:** Thùng rác rỗng.  
**Ngữ cảnh:** Thùng rác · Popup · **Mục đặc tả:** 5.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `agent-unavailable.svg`

**Tình huống:** Agent chưa sẵn sàng, cần cấu hình.  
**Ngữ cảnh:** Agent chưa sẵn sàng · Popup · **Mục đặc tả:** 6.1; 7.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

### A2. Marketplace GitHub (39 trạng thái)

#### `marketplace.svg`

**Tình huống:** Danh mục Skill GitHub mặc định.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.1; 8.2; 8.3.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`.

#### `mp-search.svg`

**Tình huống:** Tìm từ khóa trong catalog local.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`.

#### `mp-filter.svg`

**Tình huống:** Popup danh mục/trạng thái/sắp xếp.  
**Ngữ cảnh:** Bộ lọc Marketplace · Popup · **Mục đặc tả:** 8.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Danh mục` (chọn: Tất cả, Coding, Nội dung, Prompt AI, Thiết kế, Nghiên cứu, Văn phòng, Khác); `Trạng thái` (chọn: Tất cả, Chưa tải, Đã tải, Có cập nhật, Trong thùng rác, Có trên máy); `Sắp xếp` (chọn: Mặc định, Mới cập nhật, Tên A–Z); `Đặt lại`; `Hủy`; `Áp dụng`.

#### `mp-filtered.svg`

**Tình huống:** Danh sách có chip lọc; bỏ từng chip.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Coding ×`; `Có cập nhật ×`; `Xóa lọc`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`.

#### `mp-empty-search.svg`

**Tình huống:** Không có kết quả từ khóa/bộ lọc.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Xóa bộ lọc`.

#### `mp-empty-catalog.svg`

**Tình huống:** Chưa có index; refresh hoặc quản lý kho.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2; 8.4.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục` ×2; `Thao tác Marketplace`; `Quản lý kho`.

#### `mp-detail.svg`

**Tình huống:** Panel Tổng quan và hành động theo trạng thái.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2; 8.3.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`; `Đóng chi tiết Marketplace`; `Tổng quan`; `SKILL.md`; `Tệp`; `Thông tin nguồn GitHub`; `Tải vào thư viện`.

#### `mp-content.svg`

**Tình huống:** Tab SKILL.md, nội dung chỉ đọc.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`; `Đóng chi tiết Marketplace`; `Tổng quan`; `SKILL.md`; `Tệp`; `Tải vào thư viện`.

#### `mp-files.svg`

**Tình huống:** Tab Tệp, danh sách tài nguyên.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`; `Đóng chi tiết Marketplace`; `Tổng quan`; `SKILL.md` ×2; `Tệp`; `references/guide.md`; `scripts/example.py`; `Tải vào thư viện`.

#### `mp-file-preview.svg`

**Tình huống:** Xem file nguồn trong tab Tệp.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`; `Đóng chi tiết Marketplace`; `Tổng quan`; `SKILL.md` ×2; `Tệp`; `references/guide.md`; `scripts/example.py`; `Tải vào thư viện`.

#### `mp-menu.svg`

**Tình huống:** Menu URL, kho, cập nhật.  
**Ngữ cảnh:** Marketplace · Popup · **Mục đặc tả:** 8.4; 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Nhập từ URL GitHub`; `Quản lý kho Skill`; `Kiểm tra cập nhật`; `Xong`.

#### `mp-repos.svg`

**Tình huống:** Danh sách repository, bật/tắt/xóa/thêm.  
**Ngữ cảnh:** Kho Skill GitHub · Popup · **Mục đặc tả:** 8.4.

**Điều khiển V9:** `Đóng hộp thoại`; `anthropics/skills` (đã chọn; checkbox); `Xóa kho anthropics/skills`; `openai/plugins` (đã chọn; checkbox); `Xóa kho openai/plugins`; `vercel-labs/agent-skills` (đã chọn; checkbox); `Xóa kho vercel-labs/agent-skills`; `github/awesome-copilot` (đã chọn; checkbox); `Xóa kho github/awesome-copilot`; `Thêm repository`; `Xong`.

#### `mp-add-repo.svg`

**Tình huống:** Nhập URL repo công khai.  
**Ngữ cảnh:** Thêm repository GitHub · Popup · **Mục đặc tả:** 8.4.

**Điều khiển V9:** `Đóng hộp thoại`; `URL repository` (ô nhập); `Hủy`; `Thêm kho`.

#### `mp-invalid-url.svg`

**Tình huống:** URL sai, sửa trong popup.  
**Ngữ cảnh:** Nhập từ URL GitHub · Popup · **Mục đặc tả:** 8.4; 13.1.

**Điều khiển V9:** `Đóng hộp thoại`; `URL repository hoặc thư mục Skill` (ô nhập); `Hủy`; `Xem trước`.

#### `mp-remove-repo.svg`

**Tình huống:** Xác nhận xóa khỏi catalog, giữ local.  
**Ngữ cảnh:** Xóa kho khỏi danh mục? · Popup · **Mục đặc tả:** 8.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Xóa kho`.

#### `mp-url.svg`

**Tình huống:** Nhập URL repo/tree/blob.  
**Ngữ cảnh:** Nhập từ URL GitHub · Popup · **Mục đặc tả:** 8.4.

**Điều khiển V9:** `Đóng hộp thoại`; `URL repository hoặc thư mục Skill` (ô nhập); `Hủy`; `Xem trước`.

#### `mp-url-preview.svg`

**Tình huống:** Danh sách Skill tìm được từ URL; hành động từng mục.  
**Ngữ cảnh:** Skill tìm thấy từ URL · Popup · **Mục đặc tả:** 8.4; 8.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Tải` ×3; `Xong`.

#### `mp-url-empty.svg`

**Tình huống:** URL không tìm được Skill hợp lệ.  
**Ngữ cảnh:** Skill tìm thấy từ URL · Popup · **Mục đặc tả:** 8.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `mp-refreshing.svg`

**Tình huống:** Tiến trình refresh catalog.  
**Ngữ cảnh:** Đang làm mới danh mục · Popup · **Mục đặc tả:** 8.1; 8.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `mp-refreshed.svg`

**Tình huống:** Catalog đã refresh, toast thành công.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.2; 2.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`.

#### `mp-download.svg`

**Tình huống:** Tiến trình tải package.  
**Ngữ cảnh:** Đang tải Skill · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `mp-validating.svg`

**Tình huống:** Tiến trình kiểm tra toàn vẹn/cấu trúc.  
**Ngữ cảnh:** Đang kiểm tra Skill · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `mp-review.svg`

**Tình huống:** Cảnh báo nguồn/license/script, checkbox chấp nhận.  
**Ngữ cảnh:** Kiểm tra trước khi tải · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem thông tin nguồn`; `Tôi đã xem xét và muốn tiếp tục` (chưa chọn; checkbox); `Hủy`; `Tải Skill` (khóa ở trạng thái mẫu).

#### `mp-source.svg`

**Tình huống:** Thông tin nguồn GitHub; có Quay lại nếu từ review.  
**Ngữ cảnh:** Nguồn GitHub · Popup · **Mục đặc tả:** 8.2; 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `mp-saved.svg`

**Tình huống:** Đã lưu library; khám phá tiếp hoặc mở thư viện.  
**Ngữ cảnh:** Đã lưu vào thư viện · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Tiếp tục khám phá`; `Mở thư viện`.

#### `mp-already-saved.svg`

**Tình huống:** Skill đã lưu; Mở thư viện, không tải lại.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.3.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Đã tải [Đã tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`; `Đóng chi tiết Marketplace`; `Tổng quan`; `SKILL.md`; `Tệp`; `Thông tin nguồn GitHub`; `Mở thư viện`.

#### `mp-updates.svg`

**Tình huống:** Danh sách có bản nguồn mới.  
**Ngữ cảnh:** Cập nhật Skill · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Cập nhật`; `Xong`.

#### `mp-update.svg`

**Tình huống:** Xác nhận cập nhật library.  
**Ngữ cảnh:** Cập nhật Skill · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Cập nhật`.

#### `mp-update-conflict.svg`

**Tình huống:** Bản local chỉnh sửa; checkbox đồng ý sao lưu/thay thế.  
**Ngữ cảnh:** Cập nhật Skill · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Đồng ý thay thế sau khi sao lưu` (chưa chọn; checkbox); `Hủy`; `Cập nhật` (khóa ở trạng thái mẫu).

#### `mp-updated.svg`

**Tình huống:** Đã cập nhật library, chưa thay bản cài.  
**Ngữ cảnh:** Đã cập nhật Skill · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Tiếp tục khám phá`; `Mở thư viện`.

#### `mp-duplicate.svg`

**Tình huống:** Cùng tên khác nguồn; lưu riêng hoặc hủy.  
**Ngữ cảnh:** Skill trùng tên · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Lưu riêng`.

#### `mp-trash.svg`

**Tình huống:** Đang trong Trash, khôi phục thay vì tải trùng.  
**Ngữ cảnh:** Skill đang trong thùng rác · Popup · **Mục đặc tả:** 5.3; 8.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Khôi phục`.

#### `mp-cached.svg`

**Tình huống:** Mất mạng, hiển thị cache và cảnh báo.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 8.1; 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Chi tiết`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`.

#### `mp-network-error.svg`

**Tình huống:** Lỗi kết nối, retry sau khi khắc phục.  
**Ngữ cảnh:** Không thể kết nối GitHub · Popup · **Mục đặc tả:** 8.5; 13.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Thử lại mẫu`.

#### `mp-rate-limit.svg`

**Tình huống:** GitHub rate limit, chờ và thử lại.  
**Ngữ cảnh:** Đạt giới hạn truy cập GitHub · Popup · **Mục đặc tả:** 8.5; 13.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Thử lại mẫu`.

#### `mp-failed.svg`

**Tình huống:** Tải/validate thất bại; giữ library.  
**Ngữ cảnh:** Tải Skill thất bại · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Thử lại`.

#### `mp-blocked.svg`

**Tình huống:** Gói bị chặn; không tải.  
**Ngữ cảnh:** Không thể tải Skill · Popup · **Mục đặc tả:** 8.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Xong`.

#### `mp-library-source.svg`

**Tình huống:** Chi tiết thư viện có liên kết nguồn Marketplace.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 4.3; 8.3.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `3 Agent [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Frontend Design` (chưa chọn; checkbox); `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Chi tiết Frontend Design]`; `Cài đặt [Cài đặt Frontend Design]`; `Thao tác Frontend Design`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `2 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `1 Agent [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `1 Agent [Cài đặt UI Designer]`; `Thao tác UI Designer`; `Đóng chi tiết`; `Xem trên Marketplace`; `Sửa thông tin`; `Quản lý cài đặt`; `SKILL.md`; `references/`; `scripts/`; `Xuất`; `Thư mục`; `Xóa khỏi thư viện`.

#### `mp-collapsed.svg`

**Tình huống:** Marketplace với sidebar thu gọn.  
**Ngữ cảnh:** Marketplace · Trang/panel · **Mục đặc tả:** 2; 8.2.

**Điều khiển V9:** `Tìm kiếm Marketplace` (ô nhập); `Bộ lọc Marketplace`; `Làm mới danh mục`; `Thao tác Marketplace`; `Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design]`; `Tải [Tải Frontend Design]`; `Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines]`; `Tải [Tải Web Design Guidelines]`; `PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF]`; `Tải [Tải PDF]`; `React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices]`; `Tải [Tải React Best Practices]`; `Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer]`; `Cập nhật [Cập nhật Code Reviewer]`; `Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit]`; `Tải [Tải Prompt Toolkit]`; `Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant]`; `Tải [Tải Writing Assistant]`; `Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes]`; `Tải [Tải Research Notes]`; `Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art]`; `Tải [Tải Algorithmic Art]`; `Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow]`; `Tải [Tải Document Workflow]`.

### A3. Tài khoản, đồng bộ và khôi phục (43 trạng thái)

#### `sync-signed-out.svg`

**Tình huống:** Cài đặt khi chưa đăng nhập.  
**Ngữ cảnh:** Cài đặt · Trang/panel · **Mục đặc tả:** 9.2; 11.

**Điều khiển V9:** `Đăng nhập`; `Theo dõi thư mục` (đã chọn; checkbox); `Quản lý`; `Thay đổi` ×2; `Sao lưu`; `Khôi phục`; `Mở`; `Xem`.

#### `sync-login.svg`

**Tình huống:** Giới thiệu đồng bộ tùy chọn.  
**Ngữ cảnh:** Đồng bộ thư viện · Popup · **Mục đặc tả:** 9.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Tiếp tục với Google`; `Để sau`.

#### `sync-authorize.svg`

**Tình huống:** Màn điều hướng OAuth; nút chọn tình huống chỉ để test.  
**Ngữ cảnh:** Đăng nhập Google · Popup · **Mục đặc tả:** 9.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Tài khoản đã có bản đồng bộ`; `Tài khoản mới`; `Mô phỏng lỗi đăng nhập`; `Hủy`.

#### `sync-auth-error.svg`

**Tình huống:** Lỗi/hủy xác thực, thử lại.  
**Ngữ cảnh:** Không thể đăng nhập · Popup · **Mục đặc tả:** 9.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Thử lại`.

#### `sync-first-new.svg`

**Tình huống:** Tài khoản chưa có dữ liệu, bắt đầu đồng bộ.  
**Ngữ cảnh:** Thiết lập đồng bộ · Popup · **Mục đặc tả:** 9.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Tự động đồng bộ` (đã chọn; checkbox); `Để sau`; `Bắt đầu đồng bộ`.

#### `sync-first-existing.svg`

**Tình huống:** Phát hiện dữ liệu đã lưu, hợp nhất/khôi phục.  
**Ngữ cảnh:** Phát hiện thư viện đã lưu · Popup · **Mục đặc tả:** 9.2; 9.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Tự động đồng bộ` (đã chọn; checkbox); `Để sau`; `Khôi phục thư viện`.

#### `sync-first-result.svg`

**Tình huống:** Library đã sẵn sàng, chọn restore hồ sơ nếu muốn.  
**Ngữ cảnh:** Thư viện đã sẵn sàng · Popup · **Mục đặc tả:** 9.2; 10.

**Điều khiển V9:** `Đóng hộp thoại`; `Về thư viện`; `Khôi phục cài đặt`.

#### `sync-settings.svg`

**Tình huống:** Cài đặt authenticated và trạng thái đồng bộ.  
**Ngữ cảnh:** Cài đặt · Trang/panel · **Mục đặc tả:** 9.5; 11.

**Điều khiển V9:** `Quản lý` ×2; `Tự động đồng bộ` (đã chọn; checkbox); `Đồng bộ ngay`; `Quản lý thiết bị`; `Quản lý dữ liệu`; `Theo dõi thư mục` (đã chọn; checkbox); `Thay đổi` ×2; `Sao lưu`; `Khôi phục`; `Mở`; `Xem`.

#### `sync-account.svg`

**Tình huống:** Menu tài khoản.  
**Ngữ cảnh:** Tài khoản Google · Popup · **Mục đặc tả:** 9.2; 9.5; 10.

**Điều khiển V9:** `Đóng hộp thoại`; `Đồng bộ ngay`; `Khôi phục cài đặt từ máy khác`; `Quản lý thiết bị`; `Cài đặt đồng bộ`; `Đăng xuất`; `Xong`.

#### `sync-library.svg`

**Tình huống:** Thư viện sau đăng nhập, trạng thái ở sidebar.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 2; 4; 9.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `Cài đặt [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `Cài đặt [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `Cài đặt [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `Cài đặt [Cài đặt UI Designer]`; `Thao tác UI Designer`.

#### `sync-devices.svg`

**Tình huống:** Danh sách hồ sơ thiết bị.  
**Ngữ cảnh:** Thiết bị và hồ sơ cài đặt · Popup · **Mục đặc tả:** 10.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Khôi phục [Khôi phục MacBook Pro]`; `Xóa hồ sơ MacBook Pro`; `Khôi phục [Khôi phục Mac mini]`; `Xóa hồ sơ Mac mini`; `Đổi tên [Đổi tên thiết bị]`; `Xong`.

#### `sync-rename-device.svg`

**Tình huống:** Đổi tên máy hiện tại.  
**Ngữ cảnh:** Đổi tên thiết bị · Popup · **Mục đặc tả:** 10.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Tên thiết bị` (ô nhập); `Hủy`; `Lưu`.

#### `sync-remove-device.svg`

**Tình huống:** Xóa hồ sơ máy khác, không xóa file từ xa.  
**Ngữ cảnh:** Xóa hồ sơ thiết bị · Popup · **Mục đặc tả:** 10.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Xóa hồ sơ`.

#### `sync-restore-select.svg`

**Tình huống:** Chọn thiết bị nguồn và các Skill.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Thiết bị nguồn` (chọn: MacBook Pro, Mac mini); `Chọn tất cả Skill` (đã chọn; checkbox); `Content Creator` (đã chọn; checkbox); `Script Writer` (đã chọn; checkbox); `Prompt Engineer` (đã chọn; checkbox); `Image Prompt` (đã chọn; checkbox); `UI Designer` (đã chọn; checkbox); `Hủy`; `Tiếp tục`.

#### `sync-restore-agents.svg`

**Tình huống:** Chọn Agent trên máy mới, nhập mapping Project.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code` (đã chọn; checkbox); `Codex` (đã chọn; checkbox); `Gemini CLI` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Website quản lý` (ô nhập); `Quay lại`; `Xem trước`.

#### `sync-restore-review.svg`

**Tình huống:** Review từng vị trí trước khôi phục.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2; 7.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Cài đặt hàng loạt`.

#### `sync-restore-project.svg`

**Tình huống:** Review có Project đã ánh xạ.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Cài đặt hàng loạt`.

#### `sync-restore-result.svg`

**Tình huống:** Kết quả khôi phục, Quản lý Agent.  
**Ngữ cảnh:** Kết quả khôi phục · Popup · **Mục đặc tả:** 10.2; 7.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Quản lý Agent`; `Xong`.

#### `sync-progress.svg`

**Tình huống:** Đang đồng bộ dữ liệu, hủy an toàn.  
**Ngữ cảnh:** Đang đồng bộ · Popup · **Mục đặc tả:** 9.3; 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `sync-restore-progress.svg`

**Tình huống:** Đang cài lại Skill, hủy an toàn.  
**Ngữ cảnh:** Đang cài đặt lại · Popup · **Mục đặc tả:** 10.2; 7.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `sync-success.svg`

**Tình huống:** Toast đồng bộ thành công, giữ thư viện.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `Cài đặt [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `Cài đặt [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `Cài đặt [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `Cài đặt [Cài đặt UI Designer]`; `Thao tác UI Designer`.

#### `sync-conflict.svg`

**Tình huống:** Xung đột đồng bộ một Skill.  
**Ngữ cảnh:** Phát hiện xung đột đồng bộ · Popup · **Mục đặc tả:** 9.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem đối chiếu`; `Giữ cả hai bản` (đã chọn; radio); `Giữ bản trên máy` (chưa chọn; radio); `Giữ bản đã lưu` (chưa chọn; radio); `Hủy`; `Áp dụng`.

#### `sync-conflict-compare.svg`

**Tình huống:** Mở phần đối chiếu hai bản.  
**Ngữ cảnh:** Phát hiện xung đột đồng bộ · Popup · **Mục đặc tả:** 9.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Ẩn đối chiếu`; `Giữ cả hai bản` (đã chọn; radio); `Giữ bản trên máy` (chưa chọn; radio); `Giữ bản đã lưu` (chưa chọn; radio); `Hủy`; `Áp dụng`.

#### `sync-restore-multi-project.svg`

**Tình huống:** Mapping nhiều Project riêng.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code` (đã chọn; checkbox); `Codex` (đã chọn; checkbox); `Gemini CLI` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Website quản lý` (ô nhập); `Ứng dụng Desktop` (ô nhập); `Quay lại`; `Xem trước`.

#### `sync-restore-multi-review.svg`

**Tình huống:** Review nhiều Project theo Skill và vị trí.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Cài đặt hàng loạt`.

#### `sync-restore-mapping-error.svg`

**Tình huống:** Mapping trùng/không hợp lệ, sửa tại bước Agent.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code` (đã chọn; checkbox); `Codex` (đã chọn; checkbox); `Gemini CLI` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Website quản lý` (ô nhập); `Ứng dụng Desktop` (ô nhập); `Quay lại`; `Xem trước`.

#### `sync-pending.svg`

**Tình huống:** Thư viện có thay đổi chờ đồng bộ.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. (đã sửa) [Chi tiết Content Creator]`; `Cài đặt [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `Cài đặt [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `Cài đặt [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `Cài đặt [Cài đặt UI Designer]`; `Thao tác UI Designer`.

#### `sync-data.svg`

**Tình huống:** Quản lý dữ liệu Drive, backup nếu có, pause/delete.  
**Ngữ cảnh:** Dữ liệu Google Drive · Popup · **Mục đặc tả:** 9.4; 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Tạm dừng đồng bộ`; `Xóa dữ liệu đã đồng bộ`; `Xong`.

#### `sync-pause.svg`

**Tình huống:** Xác nhận tạm dừng.  
**Ngữ cảnh:** Tạm dừng đồng bộ · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Tạm dừng`.

#### `sync-resume.svg`

**Tình huống:** Xác nhận tiếp tục, diff lại.  
**Ngữ cảnh:** Tiếp tục đồng bộ · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Tiếp tục`.

#### `sync-paused.svg`

**Tình huống:** Cài đặt ở trạng thái tạm dừng.  
**Ngữ cảnh:** Cài đặt · Trang/panel · **Mục đặc tả:** 9.5; 11.

**Điều khiển V9:** `Quản lý` ×2; `Tự động đồng bộ` (đã chọn; checkbox); `Đồng bộ ngay`; `Quản lý thiết bị`; `Quản lý dữ liệu`; `Theo dõi thư mục` (đã chọn; checkbox); `Thay đổi` ×2; `Sao lưu`; `Khôi phục`; `Mở`; `Xem`.

#### `sync-signout.svg`

**Tình huống:** Xác nhận đăng xuất, giữ local/Drive.  
**Ngữ cảnh:** Đăng xuất · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Đăng xuất`.

#### `sync-delete.svg`

**Tình huống:** Xóa cloud có checkbox xác nhận, tạm dừng.  
**Ngữ cảnh:** Xóa dữ liệu đã đồng bộ · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Tôi hiểu và muốn xóa dữ liệu đã lưu` (chưa chọn; checkbox); `Hủy`; `Xóa dữ liệu` (khóa ở trạng thái mẫu).

#### `sync-reauth.svg`

**Tình huống:** Kết nối lại đúng account.  
**Ngữ cảnh:** Kết nối lại tài khoản · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Tiếp tục với Google (mẫu)`.

#### `sync-offline.svg`

**Tình huống:** Mất mạng, giữ pending.  
**Ngữ cảnh:** Không có kết nối · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Thử lại mẫu`.

#### `sync-quota.svg`

**Tình huống:** Drive hết dung lượng, giữ local.  
**Ngữ cảnh:** Hết dung lượng Google Drive · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Thử lại mẫu`.

#### `sync-expired.svg`

**Tình huống:** Phiên OAuth hết hạn, cần đăng nhập lại.  
**Ngữ cảnh:** Cần đăng nhập lại · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Đăng nhập lại`.

#### `sync-error.svg`

**Tình huống:** Đồng bộ lỗi, không ghi đè dữ liệu.  
**Ngữ cảnh:** Đồng bộ chưa hoàn tất · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Thử lại mẫu`.

#### `sync-rate.svg`

**Tình huống:** Rate limit, retry sau.  
**Ngữ cảnh:** Tạm giới hạn yêu cầu · Popup · **Mục đặc tả:** 9.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Thử lại mẫu`.

#### `sync-conflict-backups.svg`

**Tình huống:** Danh sách bản sao xung đột; phục hồi thành Skill mới.  
**Ngữ cảnh:** Bản sao xung đột · Popup · **Mục đặc tả:** 9.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Khôi phục bản sao` ×2; `Quay lại`; `Xong`.

#### `sync-conflict-delete.svg`

**Tình huống:** Một máy xóa, máy khác sửa; giữ nội dung mặc định.  
**Ngữ cảnh:** Phát hiện xung đột đồng bộ · Popup · **Mục đặc tả:** 9.3; 9.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Ẩn đối chiếu`; `Giữ bản còn tồn tại` (đã chọn; radio); `Giữ bản trên máy` (chưa chọn; radio); `Giữ trạng thái xóa trên Drive` (chưa chọn; radio); `Hủy`; `Áp dụng`.

#### `sync-conflict-multiple.svg`

**Tình huống:** Nhiều xung đột, xử lý từng mục trước commit.  
**Ngữ cảnh:** Phát hiện xung đột đồng bộ · Popup · **Mục đặc tả:** 9.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Ẩn đối chiếu`; `Giữ cả hai bản` (đã chọn; radio); `Giữ bản trên máy` (chưa chọn; radio); `Giữ bản đã lưu` (chưa chọn; radio); `Hủy`; `Áp dụng`.

#### `sync-restore-destination-conflict.svg`

**Tình huống:** Khôi phục Cloud có xung đột đích, khóa commit khi không có mục an toàn.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2; 7.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Cài đặt hàng loạt` (khóa ở trạng thái mẫu).

### A4. Quét Skill và tích hợp chống trùng (31 trạng thái)

#### `scan-first-launch.svg`

**Tình huống:** Kết quả phát hiện Skill lần đầu.  
**Ngữ cảnh:** Skill trên máy tính · Popup · **Mục đặc tả:** 6.2; 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Tìm kiếm` (ô nhập); `Trạng thái` (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh); `Chọn Skill mới đang hiển thị` (đã chọn; checkbox); `Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer]`; `Chọn Frontend Design` (đã chọn; checkbox); `Frontend Design Claude Code · 1 vị trí [Xem Frontend Design]`; `Chọn Research Notes` (đã chọn; checkbox); `Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes]`; `Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer]`; `Skill Creator Claude Code · 1 vị trí [Xem Skill Creator]`; `System Tools Codex · 1 vị trí [Xem System Tools]`; `Linked Skill Claude Code · 1 vị trí [Xem Linked Skill]`; `Broken Skill Claude Code · 1 vị trí [Xem Broken Skill]`; `Private Workflow Claude Code · 1 vị trí [Xem Private Workflow]`; `Để sau`; `Thêm vào thư viện (2)`.

#### `scan-scope.svg`

**Tình huống:** Chọn Agent/Project cần quét.  
**Ngữ cảnh:** Phạm vi quét · Popup · **Mục đặc tả:** 6.1; 6.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Claude Code` (đã chọn; checkbox); `Codex` (đã chọn; checkbox); `OpenCode` (đã chọn; checkbox); `Gemini CLI` (chưa chọn; checkbox; khóa ở trạng thái mẫu); `Project đã đăng ký` (đã chọn; checkbox); `Quản lý thư mục`; `Hủy`; `Quét Skill`.

#### `scan-discovery-progress.svg`

**Tình huống:** Tiến trình quét Skill.  
**Ngữ cảnh:** Đang quét Skill · Popup · **Mục đặc tả:** 6.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`.

#### `scan-results.svg`

**Tình huống:** Kết quả tổng hợp, chọn mới, xem từng mục.  
**Ngữ cảnh:** Skill trên máy tính · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Tìm kiếm` (ô nhập); `Trạng thái` (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh); `Chọn Skill mới đang hiển thị` (đã chọn; checkbox); `Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer]`; `Chọn Frontend Design` (đã chọn; checkbox); `Frontend Design Claude Code · 1 vị trí [Xem Frontend Design]`; `Chọn Research Notes` (đã chọn; checkbox); `Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes]`; `Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer]`; `Skill Creator Claude Code · 1 vị trí [Xem Skill Creator]`; `System Tools Codex · 1 vị trí [Xem System Tools]`; `Linked Skill Claude Code · 1 vị trí [Xem Linked Skill]`; `Broken Skill Claude Code · 1 vị trí [Xem Broken Skill]`; `Private Workflow Claude Code · 1 vị trí [Xem Private Workflow]`; `Để sau`; `Thêm vào thư viện (2)`.

#### `scan-search.svg`

**Tình huống:** Kết quả scan lọc theo tên/Agent.  
**Ngữ cảnh:** Skill trên máy tính · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Tìm kiếm` (ô nhập); `Trạng thái` (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh); `Chọn Skill mới đang hiển thị` (đã chọn; checkbox); `Chọn Research Notes` (đã chọn; checkbox); `Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes]`; `Để sau`; `Thêm vào thư viện (2)`.

#### `scan-filter-conflict.svg`

**Tình huống:** Lọc Khác nội dung, xem compare.  
**Ngữ cảnh:** Skill trên máy tính · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Tìm kiếm` (ô nhập); `Trạng thái` (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh); `Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer]`; `Để sau`; `Thêm vào thư viện (2)`.

#### `scan-empty.svg`

**Tình huống:** Không phát hiện Skill; chọn lại scope.  
**Ngữ cảnh:** Skill trên máy tính · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Tìm kiếm` (ô nhập); `Trạng thái` (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh); `Phạm vi quét`; `Để sau`; `Thêm vào thư viện (0)` (khóa ở trạng thái mẫu).

#### `scan-permission.svg`

**Tình huống:** Chi tiết root chưa thể quét, giữ unknown.  
**Ngữ cảnh:** Thư mục chưa thể quét · Popup · **Mục đặc tả:** 6.3; 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Quét lại`.

#### `scan-partial.svg`

**Tình huống:** Kết quả một phần kèm lỗi quyền.  
**Ngữ cảnh:** Skill trên máy tính · Popup · **Mục đặc tả:** 6.3; 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Tìm kiếm` (ô nhập); `Trạng thái` (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh); `Chi tiết`; `Chọn Skill mới đang hiển thị` (đã chọn; checkbox); `Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer]`; `Chọn Frontend Design` (đã chọn; checkbox); `Frontend Design Claude Code · 1 vị trí [Xem Frontend Design]`; `Chọn Research Notes` (đã chọn; checkbox); `Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes]`; `Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer]`; `Skill Creator Claude Code · 1 vị trí [Xem Skill Creator]`; `System Tools Codex · 1 vị trí [Xem System Tools]`; `Linked Skill Claude Code · 1 vị trí [Xem Linked Skill]`; `Broken Skill Claude Code · 1 vị trí [Xem Broken Skill]`; `Private Workflow Claude Code · 1 vị trí [Xem Private Workflow]`; `Để sau`; `Thêm vào thư viện (2)`.

#### `scan-detail.svg`

**Tình huống:** Chi tiết Skill phát hiện, xem và thêm.  
**Ngữ cảnh:** Research Notes · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem SKILL.md`; `Quay lại`; `Thêm vào thư viện`.

#### `scan-readonly.svg`

**Tình huống:** Skill Plugin/chỉ đọc.  
**Ngữ cảnh:** Skill Creator · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem SKILL.md`; `Quay lại`.

#### `scan-system.svg`

**Tình huống:** Skill hệ thống, bảo vệ.  
**Ngữ cảnh:** System Tools · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem SKILL.md`; `Quay lại`.

#### `scan-symlink.svg`

**Tình huống:** Skill qua liên kết tượng trưng, chỉ đọc.  
**Ngữ cảnh:** Linked Skill · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem SKILL.md`; `Quay lại`.

#### `scan-invalid.svg`

**Tình huống:** Skill sai cấu trúc, không nhập.  
**Ngữ cảnh:** Broken Skill · Popup · **Mục đặc tả:** 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem SKILL.md`; `Quay lại`.

#### `scan-sensitive.svg`

**Tình huống:** Skill nhạy cảm cần xem xét, chặn auto-import/sync.  
**Ngữ cảnh:** Private Workflow · Popup · **Mục đặc tả:** 6.4; 9.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Xem SKILL.md`; `Quay lại`.

#### `scan-compare.svg`

**Tình huống:** Đối chiếu Skill khác nội dung, thêm bản riêng.  
**Ngữ cảnh:** Đối chiếu Skill khác nội dung · Popup · **Mục đặc tả:** 6.4; 3.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Thêm bản riêng`.

#### `scan-imported.svg`

**Tình huống:** Đã thêm Skill phát hiện, giữ bản cài, toast.  
**Ngữ cảnh:** Nhập · Trang/panel · **Mục đặc tả:** 6.4; 4.

**Điều khiển V9:** `Tìm kiếm Skill` (ô nhập); `Bộ lọc`; `Nhập`; `Chọn tất cả` (chưa chọn; checkbox); `Chọn Code Reviewer` (chưa chọn; checkbox); `Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer]`; `Cài đặt [Cài đặt Code Reviewer]`; `Thao tác Code Reviewer`; `Chọn Content Creator` (chưa chọn; checkbox); `Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator]`; `3 Agent [Cài đặt Content Creator]`; `Thao tác Content Creator`; `Chọn Image Prompt` (chưa chọn; checkbox); `Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt]`; `Cài đặt [Cài đặt Image Prompt]`; `Thao tác Image Prompt`; `Chọn Prompt Engineer` (chưa chọn; checkbox); `Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer]`; `3 Agent [Cài đặt Prompt Engineer]`; `Thao tác Prompt Engineer`; `Chọn Research Assistant` (chưa chọn; checkbox); `Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant]`; `Cài đặt [Cài đặt Research Assistant]`; `Thao tác Research Assistant`; `Chọn Research Notes` (chưa chọn; checkbox); `Research Notes Tổng hợp tài liệu và ghi chú. [Chi tiết Research Notes]`; `2 Agent [Cài đặt Research Notes]`; `Thao tác Research Notes`; `Chọn Script Writer` (chưa chọn; checkbox); `Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer]`; `1 Agent [Cài đặt Script Writer]`; `Thao tác Script Writer`; `Chọn Thumbnail Designer` (chưa chọn; checkbox); `Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer]`; `Cài đặt [Cài đặt Thumbnail Designer]`; `Thao tác Thumbnail Designer`; `Chọn UI Designer` (chưa chọn; checkbox); `UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer]`; `1 Agent [Cài đặt UI Designer]`; `Thao tác UI Designer`.

#### `scan-agent.svg`

**Tình huống:** Chi tiết Agent gồm Skill đã cài và ngoài thư viện.  
**Ngữ cảnh:** Codex Cấu hình · Trang/panel · **Mục đặc tả:** 6.1; 6.4; 7.

**Điều khiển V9:** `Quay lại Agents`; `Cấu hình`; `Quét Skill`; `Phạm vi quét`; `Chi tiết` ×4; `Gỡ cài đặt` ×5; `Xử lý`; `Xem [Xem Code Reviewer]`; `Xem [Xem System Tools]`.

#### `scan-roots.svg`

**Tình huống:** Quản lý root mặc định/tùy chỉnh.  
**Ngữ cảnh:** Thư mục quét · Popup · **Mục đặc tả:** 6.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Bỏ thư mục ~/Projects/demo`; `Thêm thư mục`; `Xong`.

#### `scan-add-root.svg`

**Tình huống:** Thêm root Global hoặc Project.  
**Ngữ cảnh:** Thêm thư mục quét · Popup · **Mục đặc tả:** 6.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Đường dẫn` (ô nhập); `Agent` (chọn: Claude Code, Codex, OpenCode, Gemini CLI); `Phạm vi` (chọn: Project, Global); `Quay lại`; `Thêm`.

#### `scan-root-error.svg`

**Tình huống:** Path sai/trùng, sửa inline.  
**Ngữ cảnh:** Thêm thư mục quét · Popup · **Mục đặc tả:** 6.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Đường dẫn` (ô nhập); `Agent` (chọn: Claude Code, Codex, OpenCode, Gemini CLI); `Phạm vi` (chọn: Project, Global); `Quay lại`; `Thêm`.

#### `scan-remove-root.svg`

**Tình huống:** Bỏ theo dõi, giữ file/hồ sơ.  
**Ngữ cảnh:** Bỏ thư mục quét? · Popup · **Mục đặc tả:** 6.1.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Bỏ theo dõi`.

#### `scan-external-changes.svg`

**Tình huống:** Phát hiện nội dung thay đổi bên ngoài.  
**Ngữ cảnh:** Thay đổi Skill trên máy · Popup · **Mục đặc tả:** 6.3; 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Xem kết quả`.

#### `scan-external-missing.svg`

**Tình huống:** Phát hiện vị trí mất sau xác minh.  
**Ngữ cảnh:** Thay đổi Skill trên máy · Popup · **Mục đặc tả:** 6.3; 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Xem kết quả`.

#### `scan-external-unknown.svg`

**Tình huống:** Chưa xác minh vị trí, không tự xóa.  
**Ngữ cảnh:** Skill trên máy tính · Popup · **Mục đặc tả:** 6.3; 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Tìm kiếm` (ô nhập); `Trạng thái` (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh); `Chọn Skill mới đang hiển thị` (đã chọn; checkbox); `Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer]`; `Chọn Frontend Design` (đã chọn; checkbox); `Frontend Design Claude Code · 1 vị trí [Xem Frontend Design]`; `Chọn Research Notes` (đã chọn; checkbox); `Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes]`; `Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer]`; `Skill Creator Claude Code · 1 vị trí [Xem Skill Creator]`; `System Tools Codex · 1 vị trí [Xem System Tools]`; `Linked Skill Claude Code · 1 vị trí [Xem Linked Skill]`; `Broken Skill Claude Code · 1 vị trí [Xem Broken Skill]`; `Private Workflow Claude Code · 1 vị trí [Xem Private Workflow]`; `Để sau`; `Thêm vào thư viện (2)`.

#### `scan-install-review.svg`

**Tình huống:** Review cài có trùng/dùng chung/xung đột.  
**Ngữ cảnh:** Xác nhận cài đặt · Popup · **Mục đặc tả:** 7.2; 7.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Áp dụng`.

#### `scan-install-shared.svg`

**Tình huống:** Xác nhận gỡ một vị trí vật lý dùng chung.  
**Ngữ cảnh:** Gỡ vị trí dùng chung? · Popup · **Mục đặc tả:** 7.5.

**Điều khiển V9:** `Đóng hộp thoại`; `Hủy`; `Gỡ bản cài mẫu`.

#### `scan-marketplace-existing.svg`

**Tình huống:** Marketplace nhận thấy Skill đã có trên máy.  
**Ngữ cảnh:** Skill đã có trên máy · Popup · **Mục đặc tả:** 8.3; 6.4.

**Điều khiển V9:** `Đóng hộp thoại`; `Để sau`; `Xem Skill trên máy`.

#### `scan-cloud-review.svg`

**Tình huống:** Restore Cloud đối chiếu Skill đã cài.  
**Ngữ cảnh:** Khôi phục cài đặt Skill · Popup · **Mục đặc tả:** 10.2; 7.2.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Cài đặt hàng loạt`.

#### `scan-settings.svg`

**Tình huống:** Cài đặt watcher và root.  
**Ngữ cảnh:** Cài đặt · Trang/panel · **Mục đặc tả:** 6.1; 11.

**Điều khiển V9:** `Đăng nhập`; `Theo dõi thư mục` (đã chọn; checkbox); `Quản lý`; `Thay đổi` ×2; `Sao lưu`; `Khôi phục`; `Mở`; `Xem`.

#### `install-destination-conflict.svg`

**Tình huống:** Hai nội dung cùng đích trong batch, khóa Áp dụng khi không có đích hợp lệ.  
**Ngữ cảnh:** Xác nhận cài đặt · Popup · **Mục đặc tả:** 7.2; 7.3.

**Điều khiển V9:** `Đóng hộp thoại`; `Quay lại`; `Áp dụng` (khóa ở trạng thái mẫu).

### A5. Đối chiếu và giới hạn

Tất cả 175 tên scenario có SVG tương ứng trong ZIP. Các nút lặp trong danh sách xử lý theo UUID, không theo tên mẫu; nút khóa phản ánh dữ liệu fixture, không phải trạng thái mặc định của mọi lần sử dụng. `Skill_Manager_Interactive.svg` là bản tổng hợp tương tác, không phải một màn bổ sung. Danh sách trên không thêm UI mới và không thay đổi V9. Các quy tắc nghiệp vụ chưa thực thi và các khác biệt nguồn được ghi trong mục 15 của đặc tả chính.

---

<a id="phan-iii"></a>

## Phần III — PHỤ LỤC B — HỢP ĐỒNG TỪNG NÚT VÀ ĐIỀU KHIỂN V9 (ĐẶC TẢ 2.1)

Tài liệu đọc cùng đặc tả chính và Phụ lục A. Mỗi mã hành vi có điều kiện hiển thị/enable, đầu vào theo ngữ cảnh, tác động, kết quả và xử lý lỗi. Mọi thao tác dùng ID thật; tên trong fixture chỉ minh họa. Không phải mã backend. Các nút mẫu được đánh dấu DEMO_ONLY, không tính là tính năng production.

**Phạm vi:** 175 trạng thái UI; 1,385 lượt điều khiển (kể cả input nội bộ và nút lặp); 195 hợp đồng hành vi dùng chung. Không gán mặc định cho điều khiển chưa nhận diện: quy trình lập ma trận dừng nếu còn mã UNMAPPED.

### B0. Quy tắc áp dụng chung

- Guard chuẩn: đúng màn/modal, đúng entity ID, revision/snapshot còn hợp lệ, permission và không bị operation lock. Nếu điều kiện không thỏa, nút bị khóa hoặc ẩn theo ngữ cảnh; lý do ngắn trong tooltip/inline hiện có. Mọi commit validate lại; không dùng trạng thái fixture làm chứng cứ.
- Hợp đồng trong cột Kết quả quy định dữ liệu bị thay đổi; các field khác không được sửa. Với hành động điều hướng hoặc draft, không ghi dữ liệu nghiệp vụ. Với tác vụ dài, UI dùng progress/result hiện có, không báo thành công trước xác minh.
- `Đóng hộp thoại`, `Hủy`, `Quay lại`, `Để sau`, `Xong` không đồng nghĩa nhau. Khi popup lồng, Xong/Quay lại trả caller đúng; khi progress đang commit áp dụng CANCEL/safe point. Các điều khiển keyboard dùng chung quy tắc mục 2.2 và 18.
- Tên mẫu trong ngoặc vuông là accessible name; binding thật là UUID/source ID/physical key/device ID, không tìm record bằng chuỗi label. Một dòng ×N được mở thành N lượt riêng (đánh số lần xuất hiện theo thứ tự ghi nhận, thực tế bind theo record ID).
- Cột “Trạng thái mẫu” giữ dữ liệu kiểm kê cũ, không phải điều kiện production. Chữ “mẫu” được bỏ khi tích hợp chức năng thật; không đổi bố cục. Phần B1 là bảng logic chuẩn, phần B2 là đường dẫn từng điều khiển tới logic đó; B3 bổ sung điều khiển động và điều hướng ngoài modal.

### B1. Danh mục hợp đồng hành vi

| Mã | Tham chiếu mục | Điều kiện / đầu vào | Hành vi và kết quả | Lỗi / ngoại lệ |
|---|---|---|---|---|
| CLOSE | 2.2;18;22.1;22.5 | Modal đang mở; không trong commit không thể hủy | Đóng modal, bỏ draft của chính modal chưa áp dụng, trả focus; discard-edit và import-conflict caller editor giữ editor draft; first setup chưa consent giữ paused; progress như CANCEL | Commit đang ghi chờ safe point; không mất dữ liệu |
| CANCEL | 2.2;18;22.1;22.5 | Tác vụ có thể hủy hoặc plan chưa commit | Hủy quyết định/plan hiện tại; nếu caller editor giữ editor recovery; first setup giữ local và paused; progress dừng trước safe point, dọn staging đúng scope | Nếu đã commit phần nào báo partial; không xóa draft/backup khác |
| DONE | 2.2;13;22.1 | Có popup kết quả, xem hoặc menu | Đóng, trả đúng caller và focus; import-result caller editor thành công về UUID mới, error-state caller editor về draft; không tự commit/undo | Nếu có lỗi giữ dữ liệu/log, không báo success giả |
| LATER | 2.2;9.2;6.4;22.5 | Onboarding, scan, thông báo hoặc lỗi sync | Bỏ qua bước tự chọn, giữ library/observation; first setup chưa consent paused, không upload/download package; giữ queue đúng account | Có thể mở lại qua nút đúng ngữ cảnh, không mất pending |
| BACK | 2.2;16.4 | Có bước trước trong wizard hoặc popup lồng | Trả về bước trước, giữ draft hợp lệ; invalidate plan nếu đổi input | Không ghi, nếu record biến mất thì báo và về danh sách |
| NAV | 2.1;16.4 | Ngoài modal hoặc điều hướng được xác nhận | Mở trang theo key; bảo vệ editor bẩn; giữ dữ liệu nguồn | Nếu editor bẩn mở discard-edit; hủy không đổi trang |
| SIDEBAR | 2.1 | Có sidebar hoặc cửa sổ hẹp | Đổi trạng thái mở/thu; không đổi trang hoặc selection | Không che nút chính; focus quay lại nút toggle |
| TOAST | 2.2 | Có toast | Ẩn thông báo, không hoàn tác tác vụ | Nếu lỗi còn tồn tại, trạng thái nguồn vẫn giữ |
| LIB_SEARCH | 4.1;16.4 | Thư viện đang hiển thị | Nhập query; debounce, lọc local theo nhóm/status; xóa selection khi query đổi | Không kết quả → empty-search; không gọi mạng |
| LIB_FILTER | 4.1 | Ngoài modal | Mở filter với draft hiện tại | Không đổi dữ liệu khi hủy |
| LIB_FILTER_DRAFT | 4.1;16.3 | Modal filter mở | Chọn một status/sort trong nhóm radio; chỉ sửa draft | Giá trị không hợp lệ không áp dụng |
| LIB_FILTER_APPLY | 4.1;16.4 | Draft hợp lệ | Áp dụng lọc/sort; xóa selection khi tập lọc đổi, giữ khi chỉ sort; đóng popup | Giữ filter cũ nếu lỗi |
| LIB_RESET | 4.1 | Thư viện không có kết quả | Xóa query/status; giữ nhóm và sort; cập nhật count/selection | Nếu nhóm rỗng hiện empty-library phù hợp |
| LIB_SELECT | 4.1;16.4 | UUID active và nằm trong tập kết quả | Toggle checkbox UUID; cập nhật thanh hàng loạt và count; không mở detail | Mục không còn hợp lệ thì bỏ khỏi selection |
| LIB_ALL | 4.1;16.4 | Có ít nhất một Skill active trong kết quả | Chọn/bỏ chọn tất cả tập lọc; partial khi chỉ một phần; cập nhật count | Không có mục → khóa |
| LIB_CLEAR | 4.1 | Selection khác rỗng | Bỏ toàn bộ selection, giữ view | Không thay đổi library |
| LIB_DETAIL | 4.3 | Skill UUID active | Mở panel đúng UUID, không chọn checkbox | Nếu mục bị xóa, đóng panel và báo |
| LIB_MENU | 4.4 | UUID active | Mở skill-menu mang UUID | Mục mất → đóng, refresh |
| LIB_BULK_MENU | 4.4 | Selection hợp lệ khác rỗng | Mở bulk-menu với snapshot UUID | Loại mục không active, báo count mới |
| DETAIL_CLOSE | 4.3;16.4 | Panel hiện | Đóng panel, giữ selection và query | Nếu editor bẩn guard trước điều hướng |
| META_OPEN | 4.3 | UUID active | Mở metadata, draft tên/mô tả override/nhóm | Nếu revision mất, báo rồi refresh |
| META_FIELD | 4.3;16.1 | Metadata modal mở | Cập nhật trường draft; validate name/description/group theo 16.1 | Hiện inline lỗi, không đổi record |
| META_SAVE | 4.3;16.1;17.2 | Draft hợp lệ, UUID active | Lưu field được sửa theo expected revision; không đổi slug/hash | Conflict field theo quy tắc 17.2; giữ draft |
| LIB_MD | 4.3 | Package đọc được | Mở markdown chỉ đọc theo UUID/hash | Lỗi đọc/sensitive → reason, không render HTML/script thực thi |
| EDITOR_OPEN | 4.3;16.4 | Package hợp lệ, có quyền sửa library | Tạo draft và base hash, mở editor | Không sửa bản cài; lỗi quyền giữ view |
| EDITOR_FIELD | 4.3;16.1;22.1 | Editor mở | Thay draft, cập nhật dirty/validation; lưu recovery riêng local, không phải save library | Giữ draft lỗi; không ghi library/Agent hoặc sync |
| EDITOR_SAVE | 4.3;16.4;22.1 | Draft valid, dirty, base package còn đọc được | Nếu active + base hash đúng: lưu library, giữ metadata hiện tại, đánh dấu vị trí; nếu base đổi/mục bị xóa: pin draft, mở import-conflict ở mode editor; chỉ cho giữ riêng hoặc quay lại | Không overwrite; nếu base thiếu/invalid hoặc backup lỗi, error-state trả editor giữ draft |
| EDITOR_BACK | 4.3;16.4 | Markdown/editor đang mở | Quay lại chi tiết; nếu dirty mở discard-edit | Guard nếu mục bị xóa, giữ draft |
| EDITOR_KEEP | 4.3;22.1 | Modal discard mở | Đóng xác nhận, giữ draft/recovery, hủy pending navigation | Không commit |
| EDITOR_DISCARD | 4.3;22.1 | Modal discard mở | Bỏ draft/recovery và pin tương ứng; thực hiện đúng điều hướng đang chờ | Không ghi library/Agent; nếu đích mất về danh sách |
| LIB_FILE | 4.3 | File/folder thuộc package, được đọc | Mở cây tệp hoặc preview text thật theo relative path; binary chỉ metadata | Chặn outside root/sensitive/oversize preview; không chạy script |
| OPEN_FOLDER | 4.3 | UUID active, thư mục local tồn tại | Mở Finder bằng API OS đúng root library | Mất quyền/path báo error-state, không shell |
| LIB_MP | 8.2 | Có nguồn đã lưu | Đi Marketplace đúng source/entry nếu còn | Nguồn mất báo không khả dụng, giữ local |
| GROUP_VIEW | 4.2 | Group tồn tại | Lọc library theo group UUID, xóa selection | Group mất → Chưa phân nhóm/Tất cả |
| GROUP_ADD | 4.2 | Ngoài modal | Mở add-group, draft tên | Không tự tạo trước Lưu |
| GROUP_EDIT | 4.2 | Group người dùng, không phải hệ thống | Mở edit-group đúng UUID | Group đã xóa → refresh |
| GROUP_FIELD | 4.2;16.1 | Modal group mở | Cập nhật tên draft, kiểm tra normalized name/reserved | Inline lỗi trùng/rỗng |
| GROUP_SAVE | 4.2;16.1 | Tên hợp lệ, group revision còn đúng | Tạo UUID hoặc rename UUID hiện tại, cập nhật sidebar/count | Xung đột/trùng → giữ draft, không đổi file |
| GROUP_DELETE_OPEN | 4.2 | Group người dùng | Mở delete-group, hiện phạm vi chuyển Skill | Không xóa trước xác nhận |
| GROUP_DELETE | 4.2;17.2 | Group còn tồn tại, xác nhận | Chuyển active/trash về Chưa phân nhóm, xóa group; đổi view | Conflict revision → báo, không xóa Skill |
| MOVE_OPEN | 4.2 | Có UUID active đơn/selection | Mở move-group với snapshot UUID | Mục không active loại/báo |
| MOVE_FIELD | 4.2 | Group đích tồn tại | Chọn UUID group trong draft | Group bị xóa → chọn lại |
| MOVE_COMMIT | 4.2 | Selection và group đích hợp lệ | Đổi group UUID mỗi mục, giữ hash/file, xóa selection sau thành công | Nếu group mất/mục thay đổi → review lại |
| IMPORT_OPEN | 5.1 | Ngoài modal, không lock migration | Mở import-source, nhóm mặc định đang mở hoặc Chưa phân nhóm | Không chọn nguồn thì không nhập |
| IMPORT_PICK | 5.1;16.1 | Popup nhập mở | Mở picker ZIP/SKILL.md/folder theo nút; staging read-only, validate và preview | Picker hủy giữ modal; invalid-import nếu không có gói hợp lệ |
| IMPORT_PICK_INTERNAL | 5.1 | Input native do nút picker kích hoạt | Nhận file/path người dùng chọn, không là điều khiển hiển thị | Hủy không thay đổi |
| IMPORT_GROUP | 5.1 | Preview có gói có thể nhập | Chọn group đích cho mục mới trong draft | Group mất chọn lại |
| IMPORT_NEXT | 5.1 | Có gói hợp lệ hoặc cần giải quyết xung đột | Resolve exact match/identity và hash; mở conflict nếu cần hoặc tiến trình | Invalid/sensitive bỏ qua/chặn theo từng mục |
| IMPORT_CHOICE | 5.1;22.1 | Conflict nhập hoặc Editor đã xác minh, đúng caller | Import: skip/replace/keep separate, mặc định skip; Editor: mặc định giữ riêng, replace khóa; skip trở về Editor giữ draft | Replace chỉ nhập thường đúng UUID + backup; không chọn nhầm vì tên |
| IMPORT_COMMIT | 5.1;16.1;22.1 | Quyết định hợp lệ, staging/revision còn đúng | Import: commit library từng gói; Editor: giữ riêng tạo UUID mới từ base package + draft, chỉ xóa draft sau verify; skip/cancel giữ draft | Không cài Agent; lỗi giữ draft/staging an toàn, partial cho batch nhập |
| EXPORT_OPEN | 5.2 | Có UUID active/package có thể xuất | Mở export-single hoặc export-bulk theo snapshot | Không có package → error-state |
| EXPORT_FORMAT | 5.2 | Export popup mở | Chọn ZIP hoặc folder vào draft | Không ghi trước Xuất |
| EXPORT_PATH | 5.2;16.1 | Export popup mở | Nhập/chọn path đích, xác minh quyền và dung lượng | Inline lỗi, giữ draft |
| EXPORT_COMMIT | 5.2;18 | Định dạng/path và snapshot hợp lệ, đủ dung lượng | Xuất package pin hash theo staging, không overwrite mặc định; kết quả đường dẫn thật | Disk full/trùng đích: giữ nguồn, báo partial hoặc dùng tên không xung đột đã hiển thị |
| DELETE_OPEN | 5.3 | Có UUID active hoặc selection | Mở delete-skill, nêu không gỡ Agent | Mục mất → cập nhật count |
| DELETE_COMMIT | 5.3;17.4 | Xác nhận đúng UUID active | Chuyển Trash, tombstone sync, giữ file Agent | Conflict revision → review; không xóa vật lý Agent |
| TRASH_OPEN | 5.3 | Trang settings, không migration lock | Mở trash hoặc empty-trash | Không có mục: empty-trash |
| TRASH_RESTORE | 5.3 | UUID trong Trash, package còn đọc được | Khôi phục UUID cũ, group fallback, reconcile owner/hash; không cài | Conflict/thiếu gói báo lỗi, không tạo bản giả |
| PURGE_OPEN | 5.3 | UUID trong Trash | Mở purge-trash cho UUID cụ thể | Không xóa trước xác nhận |
| PURGE_COMMIT | 5.3;17.4;22.3 | Xác nhận đúng trash revision | Xóa item, owner vật lý thành null, giữ quyền/physical ledger độc lập + tombstone; GC nếu không tham chiếu | Không gỡ Agent; nếu còn pin/backup giữ bytes, báo đúng phạm vi; không tự re-import |
| BACKUP_OPEN | 5.4 | Settings mở | Mở backup, chọn path | Không tự ghi |
| BACKUP_PATH | 5.4;16.1 | Backup popup mở | Nhập/chọn thư mục, kiểm tra writable/space | Inline lỗi |
| BACKUP_COMMIT | 5.4;18 | Path hợp lệ, snapshot có thể pin | Tạo ZIP manifest/schema/hash, không token; tiến trình và kết quả | Lỗi giữ library, dọn staging, không báo file thành công |
| RESTORE_OPEN | 5.4 | Settings mở | Mở restore để chọn ZIP local | Không tự khôi phục |
| RESTORE_PICK | 5.4 | Restore popup mở | Chọn ZIP thật, validate manifest, preview | File sai/hủy: giữ dữ liệu và báo lý do |
| RESTORE_MODE | 5.4 | Preview backup hợp lệ | Chọn Gộp hoặc Thay thế (cảnh báo); sửa draft | Không ghi trước Khôi phục |
| RESTORE_COMMIT | 5.4;17.4;18 | Manifest hợp lệ, xác nhận mode, backup trước replace, lock exclusive | Gộp hoặc replace library theo UUID/hash, giữ cấu hình máy và bản cài; reconcile, pause sync nếu cần | Lỗi rollback/journal, giữ dữ liệu cũ; không tự cài |
| AGENT_SCAN | 6.1 | Có root/Agent hợp lệ hoặc cần detect | Nhận diện Agent/root và quét phạm vi mặc định, tiến trình | Không quyền: partial; không giả detected |
| AGENT_ADD | 6.1 | AI Agents mở | Mở agent-custom draft tên và root | Không tạo trước Lưu |
| AGENT_MANAGE | 6.1 | Agent UUID tồn tại | Mở agent-detail, show vị trí và quan sát cả ngoài library | Agent unavailable → lý do, giữ hồ sơ |
| AGENT_CONFIG | 6.1 | Agent UUID tồn tại | Mở agent-config; draft tên/root | Không tự đổi path cũ |
| AGENT_FIELD | 6.1;16.1 | Agent modal mở | Nhập tên/path, validate quyền và root | Inline lỗi; không cấp admin |
| AGENT_SAVE | 6.1;16.2 | Tên/root hợp lệ; đổi path không có bản cài phụ thuộc | Tạo custom hoặc cập nhật Agent UUID; invalidate cache; không remap bản cài cũ | Root chưa sẵn sàng báo đúng; chặn đổi path đang dùng |
| AGENT_BACK | 6.1 | Agent detail mở | Về danh sách AI Agents, giữ hồ sơ | Không commit |
| SCAN_SCOPE | 6.1 | Có màn AI Agents/scan result/settings phù hợp | Mở scope; default từ Agent ngữ cảnh | Không đổi root trước xác nhận |
| SCAN_START | 6.1;6.2;16.2 | Có ≥1 root/Agent đủ điều kiện; không scan trùng đang chạy | Chạy scan đúng Agent/Project đã chọn; tạo run ID; giữ observation lịch sử | Lỗi quyền/partial/hủy → unknown, không xóa hồ sơ |
| SCAN_SCOPE_CHOICE | 6.1 | Scope popup mở | Toggle Agent/Project đã đăng ký; tính root set draft | Agent không sẵn sàng khóa; rỗng khóa Quét Skill |
| SCAN_RESULTS | 6.4 | Có run/result đã xác minh | Mở kết quả run phù hợp; nếu thông báo thay đổi, dùng run thay đổi mới nhất | Không có run → scope/scan, không giả kết quả |
| SCAN_SEARCH | 6.4;16.4 | Kết quả scan mở | Lọc tên/Agent/source trong run hiện tại; giữ selected ẩn hợp lệ | Không kết quả hiện empty; không chạy lại scan |
| SCAN_FILTER | 6.4;16.3 | Kết quả scan mở | Chọn status, cập nhật kết quả theo trạng thái từng vị trí | Không biến mất lịch sử hoặc đổi scope |
| SCAN_SELECT | 6.4;16.4 | Candidate đủ điều kiện nhập trong run | Toggle candidate/hash; cập nhật count tất cả chọn kể cả ẩn | Hash/record đổi → loại lựa chọn lỗi thời |
| SCAN_ALL | 6.4;16.4 | Có candidate eligible đang hiển thị | Chọn/bỏ chọn eligible hiện tại, giữ lựa chọn ẩn; partial/count | Rỗng khóa |
| SCAN_VIEW | 6.4;16.3 | Observation/candidate tồn tại | Mở scan-detail hoặc compare/readonly/system/symlink/invalid/sensitive theo trạng thái | Không đọc nội dung bí mật/ngoài root, unknown nếu mất quyền |
| SCAN_MD | 6.4 | File được phép preview | Xem SKILL.md chỉ đọc, đã lọc nội dung nhạy cảm | Chặn nếu không đủ quyền/secret; giữ detail |
| SCAN_ADOPT | 6.4;16.3;22.2 | Candidate/hash valid, được user chọn, phạm vi quản lý được nêu rõ | Copy gói hoặc link owner duy nhất sau verify, ghi adopted cho vị trí người dùng xác nhận, không cài lại; không sửa Agent file | Khác hash/owner → compare; protected bỏ qua; tự liên kết không cấp adopted |
| SCAN_COPY | 6.4;16.3;22.2 | Conflict hợp lệ, xác nhận Thêm bản riêng và phạm vi quản lý | UUID mới, chuyển association đúng physical key, ghi adopted nếu đủ quyền; không ghi file Agent | Đích đổi → review, không hai owner; không transfer protected |
| SCAN_PERMISSION | 6.4 | Có lỗi root/partial | Hiện root/lý do, đường dẫn local, hướng dẫn cấp quyền hợp lệ | Không coi là xóa; không nâng quyền tự động |
| SCAN_RETRY | 6.4 | Có scope cũ và có thể retry | Quét lại đúng phạm vi, giữ lịch sử; tạo run mới | Vẫn mất quyền → partial, không retry vô hạn |
| ROOTS_OPEN | 6.1 | AI Agents/scope/settings | Mở scan-roots; liệt kê mặc định và custom | Không quét toàn ổ |
| ROOT_ADD_OPEN | 6.1 | Danh sách roots mở | Mở scan-add-root với path/agent/scope | Không thay registry trước Thêm |
| ROOT_FIELD | 6.1;16.2 | Modal add root mở | Nhập path hoặc chọn Agent/scope draft | Validate canonical/path/role; inline lỗi |
| ROOT_ADD | 6.1;16.2 | Root hợp lệ, quyền đọc, không trùng mapping | Đăng ký root với UUID, watcher nếu bật; không auto ghi vào root | Root sai/trùng → scan-root-error, giữ draft |
| ROOT_REMOVE_OPEN | 6.1 | Root do user quản lý | Mở scan-remove-root theo root UUID | Không xóa file |
| ROOT_REMOVE | 6.1;16.3 | Xác nhận đúng root | Bỏ theo dõi; giữ observation/physical history; root khác phủ vẫn tracked | Không đánh dấu missing; không gỡ Skill |
| WATCH | 6.1;18 | Settings mở | Toggle watcher local khi app mở; không thay preflight | Nếu watcher lỗi đánh dấu cần scan; không auto xóa |
| INSTALL_OPEN | 7.1 | Skill active, package hợp lệ; đơn hoặc selection | Mở install-single/bulk/manage, chọn Agent/scope | Mục mất hoặc gói invalid → error-state |
| INSTALL_AGENT | 7.1;16.2 | Agent sẵn sàng, scope hỗ trợ | Toggle Agent trong draft; chưa ghi | Agent chưa nhận diện/protected khóa |
| INSTALL_SCOPE | 7.1 | Chọn Agent/đang draft | Global dùng write root; Project hiện path, giữ lựa chọn hợp lệ | Custom không hỗ trợ Project → khóa hoặc loại có giải thích |
| INSTALL_PATH | 7.1;16.1 | Project scope | Nhập/chọn Project root, validate path/permission; không dùng path máy cũ | Inline lỗi; không fallback Global |
| INSTALL_NEXT | 7.1–7.2 | Có Agent/scope/path và gói hợp lệ | Tạo preflight plan theo đích vật lý; review có cả mục blocked | Không có action an toàn vẫn xem lý do, commit khóa |
| INSTALL_APPLY | 7.2–7.3;18;22.2 | Plan mới, ≥1 hành động cài mới/link an toàn, không lock | Revalidate trực tiếp nguồn và đích; cài no-replace hoặc liên kết không ghi file; commit một physical key; không cấp quyền mutation ngầm | Đích đổi/khác hash/cần cập nhật → chặn; update riêng UPDATE_APPLY; partial, không overwrite |
| UPDATE_OPEN | 7.4 | Vị trí old/modified, có identity rõ | Mở update-conflict đúng physical key và owner, nêu shared impact | Protected/unknown chỉ xem lý do, không thay |
| UPDATE_CHOICE | 7.4;22.2 | Update conflict mở đúng physical key | Chọn Giữ bản đang cài / Thay bằng bản thư viện (sao lưu trước) / Hủy thay đổi; chỉ draft; thay **bản cài đích**, không thay library | Replace khóa nếu protected, chưa xác minh owner/identity, thiếu quyền OS/backup; bản unmanaged có thể xác nhận một lần theo §22.2 |
| UPDATE_APPLY | 7.4;18;22.2 | Có lựa chọn, library active + đúng revision và physical identity khi replace | Giữ/hủy không ghi; replace sao lưu bản cài trước, xác minh lại, thay đúng physical path bằng package library; xác nhận phạm vi mọi consumer và quyền một lần nếu unmanaged | Đích/library đổi, backup lỗi hoặc mất quyền → chặn; không thay library, không cập nhật vị trí khác |
| UNINSTALL_OPEN | 7.5 | Có vị trí gỡ được hoặc cần xem protected | Mở uninstall hoặc shared confirm đúng UUID/physical key | Không suy từ path Agent hiện tại; unknown/protected không gỡ |
| UNINSTALL_SELECT | 7.5;22.2–22.3 | Vị trí writable, xác minh identity/hash, managed/adopted hoặc unmanaged đủ điều kiện xác nhận một lần | Toggle physical key, gom consumer; ghi rõ bản ngoài app/mồ côi trong xác nhận cuối | Không chọn protected/unknown; thiếu owner active không tự khóa bản mồ côi đủ điều kiện |
| UNINSTALL_COMMIT | 7.5;16.3;22.2–22.3 | ≥1 vị trí hợp lệ, xác nhận rõ phạm vi consumer và quyền một lần nếu unmanaged; backup theo policy | Revalidate/gỡ đúng một lần/vị trí, cập nhật consumer/profile; giữ library và bản sao | Khác hash/identity/owner hoặc mất quyền: chặn; đã mất chỉ dọn ledger; không cần owner active nếu mồ côi đã xác minh |
| MP_SEARCH | 8.2;16.5 | Marketplace mở | Query local, reset 20 mục, sort theo quy tắc, đóng detail ngoài tập | Không gọi GitHub từng phím; empty-search |
| MP_FILTER | 8.2 | Marketplace mở | Mở mp-filter draft danh mục/status/sort | Hủy giữ cũ |
| MP_FILTER_FIELD | 8.2;16.5 | Popup filter mở | Chọn field trong draft | Không thay view trước Áp dụng |
| MP_FILTER_RESET | 8.2 | Popup filter mở | Reset draft về mặc định | Chưa áp dụng |
| MP_FILTER_APPLY | 8.2 | Draft hợp lệ | Commit filter, reset 20, update view và close | Giữ cũ nếu lỗi |
| MP_CHIP | 8.2 | Có chip filter active | Bỏ riêng filter tương ứng, giữ query, reset 20 | Không xóa catalog |
| MP_CLEAR | 8.2 | Có filter hoặc empty-search | Reset filter/sort; empty-search xóa query, toolbar Xóa lọc giữ query | Không xóa cache |
| MP_REFRESH | 8.1;8.2;18 | Có repo enabled, không refresh trùng; mạng/quota cho phép | Refresh catalog theo repo, giữ snapshot cũ đến khi publish | Mạng/rate → mp-network/rate; cache không mất |
| MP_MENU | 8.2 | Marketplace mở | Mở mp-menu | Không tự tải/refresh |
| MP_DETAIL | 8.2 | Catalog entry tồn tại | Mở chi tiết entry ID/commit, default Tổng quan | Cache stale ghi rõ; nguồn mất báo |
| MP_DETAIL_CLOSE | 8.2 | Panel mở | Đóng detail, giữ query/filter | Không thay library |
| MP_TAB | 8.2 | Detail mở | Chuyển Tổng quan/SKILL.md/Tệp, đọc đúng pinned commit | Lỗi đọc show reason, không chạy file |
| MP_FILE | 8.2;16.1 | File thuộc source directory | Preview file text pin commit, không thực thi | Oversize/binary/sensitive hiển thị thông tin an toàn |
| MP_SOURCE | 8.2;8.5 | Entry có source | Mở mp-source, hiện repo/path/commit/license | Không có metadata ghi chưa xác minh, không bịa |
| MP_ACTION | 8.3;16.5 | Có entry và action đúng trạng thái | Dispatcher theo thứ tự 16.5: tải/review, update, mở local, trash, xem trên máy hoặc blocked | Recheck nguồn, risk, mạng và hash; không tự cài Agent |
| MP_REPOS | 8.4 | Marketplace mở hoặc empty catalog | Mở mp-repos, list repo enabled/state/count | Không gọi API chỉ để mở modal |
| MP_REPO_TOGGLE | 8.4 | Repo tồn tại | Bật/tắt nguồn, invalidate catalog view; không xóa local | Lỗi refresh giữ cache/state rõ |
| MP_REPO_ADD_OPEN | 8.4 | Danh sách kho mở | Mở mp-add-repo với URL draft | Không thêm trước xác nhận |
| MP_URL_FIELD | 8.4;16.1 | URL modal mở | Nhập URL HTTPS GitHub, parse/validate | Inline lỗi, giữ draft |
| MP_REPO_ADD | 8.4 | URL repo public hợp lệ, không trùng identity | Thêm repo, index hoặc pending; lưu preferences | Private/trùng/rate báo lỗi, không tạo dữ liệu giả |
| MP_REPO_REMOVE_OPEN | 8.4 | Repo tồn tại | Mở mp-remove-repo, nêu library giữ | Không xóa GitHub repo |
| MP_REPO_REMOVE | 8.4 | Xác nhận đúng repo ID | Bỏ nguồn/catalog, giữ source của item đã tải | Concurrent change → refresh/review |
| MP_URL_OPEN | 8.4 | Ngoài modal hoặc import-source | Mở mp-url | Không tự tải |
| MP_URL_PREVIEW | 8.4 | URL hợp lệ, nguồn đọc được | Resolve repo/ref/path/commit, tìm SKILL.md trong phạm vi; preview entry | Invalid/private/rate/empty → popup tương ứng |
| MP_REVIEW_CHECK | 8.5 | Review nguồn mở, risk không blocked | Toggle xác nhận đã xem xét quyền sử dụng/risk | Không bypass blocked; khóa tải nếu chưa tick |
| MP_DOWNLOAD | 8.5;16.5 | Entry được phép tải, review đã xác nhận nếu cần, mạng/quota | Tải pin commit, validate gói, dedup library/physical; lưu library, không cài | Mạng/risk/hash mismatch → error/blocked/duplicate, giữ local |
| MP_UPDATES | 8.5 | Có source đã tải, kết nối phù hợp | Kiểm tra metadata nguồn mới; list có update hoặc không, không tải tự động | Cache stale ghi rõ; rate giữ danh sách cũ |
| MP_UPDATE_OPEN | 8.5 | Source có upstream change đã xác minh | Mở mp-update hoặc mp-update-conflict, hiện thay đổi local | Nguồn blocked/mất quyền: chặn, giữ local |
| MP_UPDATE_CHECK | 8.5 | Popup update có cảnh báo | Toggle đồng ý thay thế sau backup hoặc xem nguồn mới | Không tick → khóa Cập nhật |
| MP_UPDATE_COMMIT | 8.5;18 | Nguồn mới xác minh, đủ consent và backup | Thay package library, cập nhật source/base hash, đánh dấu bản cài update | Backup/download lỗi → giữ bản cũ; không overwrite Agent |
| MP_KEEP_SEPARATE | 8.5 | Duplicate khác identity/hash, gói đã validate | Lưu UUID riêng/tên hiển thị phân biệt, giữ slug thật | Không ghi đè; review lại nếu source đổi |
| MP_TRASH | 8.3;5.3 | Item Trash đã xác minh | Khôi phục bản local qua trash, không download | Thiếu package báo lỗi, không tạo bản mới |
| MP_OPEN_LIBRARY | 8.3 | Có UUID active tương ứng | Mở Thư viện đúng UUID | Nếu item mất, cập nhật trạng thái catalog |
| MP_CONTINUE | 8.5 | Popup lưu/update thành công | Đóng popup về Marketplace, giữ query/filter | Không tải lần nữa |
| MP_RETRY | 8.5;18 | Lỗi tạm thời, hết thời gian chờ | Chạy lại chính request/entry/refresh đã lỗi; revalidate | Không retry mù 403/blocked, giữ cache |
| MP_CACHE_DETAIL | 8.2 | Có cảnh báo cache/rate/network | Mở popup lý do và retry tương ứng | Không đổi dữ liệu catalog |
| MP_SHOW_MORE | 8.2 | Còn kết quả ngoài giới hạn | Tăng 20 mục local, giữ query/filter | Không gọi API nếu cache đầy đủ |
| MP_ON_MACHINE | 8.3;6.4 | Có candidate trên máy | Mở scan detail/compare đúng observation, không download/cài lại | Nếu hash chưa xác minh ghi rõ; không coi Đã tải |
| SET_STORAGE | 11 | Settings mở | Mở storage với path hiện tại | Không di chuyển trước Lưu |
| STORAGE_FIELD | 11;16.1 | Storage popup mở | Nhập/chọn path mới, kiểm tra không lồng root Agent | Inline lỗi path/space |
| STORAGE_SAVE | 11;18 | Path hợp lệ, đủ space, exclusive lock | Staging copy, verify, đổi pointer sau commit; giữ nguồn cũ đến xác minh | Lỗi giữ path cũ, journal recovery |
| SET_LANGUAGE | 11 | Settings mở | Mở language, Tiếng Việt mặc định | English chưa triển khai khóa |
| LANG_SELECT | 11 | Language modal mở | Tiếng Việt giữ; English disabled trong V9 | Không bật khi i18n chưa đủ |
| LOG_OPEN | 11;17.4 | Settings mở | Mở nhật ký lỗi local đã làm sạch | Rỗng báo không có lỗi; không upload log |
| LOGIN_OPEN | 9.2 | Chưa đăng nhập | Mở sync-login, giải thích tùy chọn | Không ép login |
| ACCOUNT_OPEN | 9.2 | Đã đăng nhập | Mở sync-account đúng subject, trạng thái | Nếu phiên hết hạn vẫn xem trạng thái, hướng reauth |
| OAUTH | 9.2;17.1 | Có consent, app không sync commit | Mở system browser OAuth desktop, PKCE/state; xác minh subject/scope, phân nhánh first-new/existing | Hủy/lỗi giữ local; thiếu scope không sync |
| DEMO_ONLY | 0;15 | Chỉ prototype V9 | Nút/nhãn mô phỏng không phải chức năng production; thay bằng dữ liệu/provider thật hoặc ẩn | Không dùng để kết luận auth/import thành công |
| SYNC_AUTO | 9.2;9.5;18 | Có account/first setup, không reset pending | Toggle auto preference; first setup chỉ draft; paused không tự resume | Mất mạng giữ pending; không upload trước consent |
| SYNC_INIT_NEW | 9.2;17.1;22.5 | Account xác minh, dataset chưa có/reset được xác nhận; consent snapshot đúng | Bắt đầu đồng bộ xác nhận account/phạm vi đã hiển thị; backup local khi đổi binding; tạo baseline/profile sau verify | Nếu subject/epoch/workspace/revision đổi, review lại; không upload trước consent; lỗi giữ local |
| SYNC_INIT_EXISTING | 9.2;17.2;22.5 | Account xác minh, dataset hợp lệ, consent snapshot đúng | Khôi phục thư viện = hợp nhất hai chiều, gồm upload local đủ điều kiện; backup trước khi đổi binding, resolve conflict, baseline sau verify | Hủy/lỗi/quota giữ local; subject/epoch/snapshot đổi thì review lại; không tự cài |
| SYNC_RUN | 9.5;18;22.5 | Account có thể sync; không commit trùng | Nếu thiếu consent/binding hoặc epoch khác, mở first setup; nếu paused hợp lệ mở resume; nếu sẵn sàng đối chiếu 3 chiều; status/toast sau verify | Offline/quota/auth/rate đúng popup, giữ queue theo account; không upload trước consent |
| SYNC_RETRY | 9.5;18;22.5 | Lỗi retry được, đã qua thời gian chờ, đúng account/epoch/binding/consent | Retry đúng operation/account; xác minh lại; consent cũ không hợp lệ thì mở first setup | Lỗi vĩnh viễn/auth yêu cầu sửa/reauth; không retry vô hạn hoặc dùng queue khác account |
| SYNC_REAUTH_OPEN | 9.5 | Phiên hết hạn | Mở sync-reauth, hướng dẫn đăng nhập lại đúng subject | Không nhập tài khoản khác vào queue cũ |
| SYNC_REAUTH | 9.5;17.1;22.5 | Có consent reauth | OAuth lại, kiểm subject/binding/epoch; cùng account và binding hợp lệ giữ baseline; khác subject/binding/epoch first setup | Hủy/lỗi giữ local; không upload trước consent |
| SYNC_SETTINGS | 9.2 | Account menu mở | Đi Cài đặt, focus đồng bộ | Không tự sync |
| SYNC_LIBRARY | 9.2 | Kết quả khôi phục library đã xác minh | Về Thư viện | Không cài tự động |
| DEVICE_LIST | 10.1 | Account có profile đã đọc được | Mở sync-devices, count từ snapshot; phân biệt máy hiện tại | Mạng lỗi dùng cache có dấu stale, không xóa hồ sơ |
| DEVICE_RENAME_OPEN | 10.1 | Máy hiện tại | Mở sync-rename-device với tên draft | Không rename máy khác |
| DEVICE_FIELD | 10.1;16.1 | Rename modal mở | Nhập tên device, validate 1–80 ký tự | Inline lỗi; tên trùng hiển thị phân biệt |
| DEVICE_SAVE | 10.1 | Tên hợp lệ, đúng current device UUID | Lưu tên, mark pending profile | Nếu subject đổi chặn, giữ draft |
| DEVICE_REMOVE_OPEN | 10.1 | Device khác tồn tại | Mở xác nhận xóa hồ sơ đúng UUID | Không remote gỡ cài |
| DEVICE_REMOVE | 10.1;17.3 | Xác nhận device khác, đúng subject | Tombstone hồ sơ, giữ library và file máy đó | Lỗi quota/network giữ pending, không báo xóa hoàn tất giả |
| CLOUD_RESTORE_OPEN | 10.2 | Có account và hồ sơ máy khác hoặc đã chọn device | Mở restore-select; pin profile revision | Profile thiếu → thông báo, về devices |
| CLOUD_DEVICE_FIELD | 10.2 | Restore select mở | Chọn device UUID; reset selection/mapping cũ, default chọn eligible | Profile mất → refresh list |
| CLOUD_SKILL_SELECT | 10.2 | Skill trong hồ sơ nguồn, đủ điều kiện chọn | Toggle UUID hoặc chọn tất cả profile; count distinct Skill | Thiếu package có reason trong review, không tạo file |
| CLOUD_NEXT | 10.2 | Có ≥1 Skill chọn | Mở restore-agents, map adapter và Project source IDs | Agent chưa sẵn sàng khóa, giữ library |
| CLOUD_AGENT | 10.2;17.5 | Agent map hợp lệ ở máy này | Toggle target Agent trong draft; project list recompute | Custom chưa map/unsupported khóa |
| CLOUD_PROJECT | 10.2;17.5 | Có project ID nguồn cần map | Nhập path riêng cho từng Project; trống bỏ qua; validate | Trùng canonical/relative/permission → mapping-error; không Global fallback |
| CLOUD_PREVIEW | 10.2;7.2 | Có selection và mapping đã kiểm tra | Resolve current library package, preflight chung, hiển thị per-position/consumer | Mapping sai giữ draft; conflict blocked, có thể review tất cả bỏ qua |
| CLOUD_COMMIT | 10.2;7.3;22.2 | ≥1 action cài mới/link an toàn; plan mới | Cài/link engine chung, không update file khác hash, không sửa profile nguồn; ghi pending profile local sau verify | Đích đổi/quyền lỗi chặn; partial; không overwrite hoặc cấp quyền mutation ngầm |
| CLOUD_AGENT_MANAGE | 10.2 | Kết quả restore | Mở AI Agents máy hiện tại để xem bản cài | Không remote manage máy nguồn |
| SYNC_COMPARE | 9.4;17.2 | Conflict popup mở | Hiện/ẩn đối chiếu B/L/R, manifest và SKILL.md an toàn | Không lộ secret, chưa đủ file ghi chưa xác minh |
| SYNC_CHOICE | 9.4;17.2 | Conflict revision còn đúng | Chọn giữ hai/L/R/còn tồn tại/tombstone theo đúng hai phía; chỉ draft | Nếu chọn xóa backup bản còn tồn tại; revision đổi → review |
| SYNC_APPLY | 9.4;17.2 | Conflict có lựa chọn hợp lệ, account/epoch đúng | Lưu lựa chọn cho conflict ID, chuyển mục kế; commit sau tất cả và verify | Hủy giữ dữ liệu; branch đổi yêu cầu xem lại |
| SYNC_DATA | 9.5 | Account đang chọn | Mở sync-data, số lượng/dung lượng thật và trạng thái | Không bịa quota; stale ghi rõ |
| SYNC_PAUSE_OPEN | 9.5 | Sync đang bật hoặc có thể tạm dừng | Mở sync-pause | Không đổi trạng thái trước xác nhận |
| SYNC_PAUSE | 9.5;18 | Xác nhận đúng account | Dừng auto/future run, safe point; giữ pending/Drive/local | Nếu commit đang chạy chờ an toàn |
| SYNC_RESUME_OPEN | 9.5 | Paused | Mở sync-resume | Không upload trước xác nhận |
| SYNC_RESUME | 9.5;17.3;22.5 | Đúng account, binding/epoch được xác minh | Nếu thiếu consent/đổi binding/reset: first setup; nếu hợp lệ tiếp tục bằng đối chiếu mới, không upload mù | Lỗi giữ pending riêng namespace; không dùng queue account khác |
| SYNC_LOGOUT_OPEN | 9.5 | Đã đăng nhập | Mở sync-signout, nêu giữ local | Không xóa dữ liệu |
| SYNC_LOGOUT | 9.5;17.1 | Xác nhận đúng subject | Dừng sync safe point, xóa token local, giữ dữ liệu/namespace | Nếu revoke lỗi ghi rõ; không dùng token cũ |
| SYNC_DELETE_OPEN | 9.5;17.3 | Account xác minh | Mở sync-delete, nêu phạm vi và marker kỹ thuật | Không xóa trước xác nhận |
| SYNC_DELETE_CHECK | 9.5 | Modal delete mở | Toggle checkbox hiểu hậu quả, cập nhật enable Xóa dữ liệu | Chưa tick khóa |
| SYNC_DELETE | 9.5;17.3 | Đã tick, subject/epoch đúng, không commit trùng | Tạo reset marker, dọn payload cũ, pause; giữ file local và Agent | Partial cleanup báo rõ, retry idempotent; không xóa Drive chung |
| SYNC_BACKUPS | 9.4;17.4;22.4 | Có backup của account/epoch đang kết nối | Hiện danh sách dedup theo backup ID, nguồn local/Drive, khả dụng; count đúng phạm vi | Không trộn tài khoản/epoch; không backup → ẩn/khóa; bản local cũ dùng picker Khôi phục |
| SYNC_BACKUP_RESTORE | 9.4;17.4;22.4 | Backup đúng account/epoch, đọc được và đủ manifest/hash | Đọc local hoặc download Drive, tạo UUID mới từ snapshot; không ghi đè/cài, không tự xóa backup | Thiếu gói/quota/mạng/đổi subject → error, giữ backup; không tạo mục giả |
| MP_SOURCE_DONE | 8.2;8.5 | Source info opened from detail or review | Đóng thông tin nguồn về đúng caller; nếu từ review giữ consent draft (không tự tick) | Nếu entry revision đổi, reset consent và yêu cầu xem lại |

### B2. Đối chiếu từng màn hình và từng nút

#### `library.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | 3 Agent [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 16 | Thao tác Image Prompt | — | `LIB_MENU` |
| 17 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 19 | 2 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 20 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 21 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 23 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 24 | Thao tác Research Assistant | — | `LIB_MENU` |
| 25 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 27 | 1 Agent [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 28 | Thao tác Script Writer | — | `LIB_MENU` |
| 29 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 31 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 33 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 35 | 1 Agent [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác UI Designer | — | `LIB_MENU` |

#### `prompt-ai.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 8 | Thao tác Image Prompt | — | `LIB_MENU` |
| 9 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 11 | 2 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 12 | Thao tác Prompt Engineer | — | `LIB_MENU` |

#### `sidebar-collapsed.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | 3 Agent [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 16 | Thao tác Image Prompt | — | `LIB_MENU` |
| 17 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 19 | 2 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 20 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 21 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 23 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 24 | Thao tác Research Assistant | — | `LIB_MENU` |
| 25 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 27 | 1 Agent [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 28 | Thao tác Script Writer | — | `LIB_MENU` |
| 29 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 31 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 33 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 35 | 1 Agent [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác UI Designer | — | `LIB_MENU` |

#### `search-results.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 8 | Thao tác Image Prompt | — | `LIB_MENU` |
| 9 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 11 | 2 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 12 | Thao tác Prompt Engineer | — | `LIB_MENU` |

#### `empty-search.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `LIB_ALL` |
| 5 | Xóa bộ lọc | — | `LIB_RESET` |

#### `multi-select.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Cài đặt | — | `INSTALL_OPEN` |
| 6 | Xuất | — | `EXPORT_OPEN` |
| 7 | Khác | — | `LIB_BULK_MENU` |
| 8 | Bỏ chọn | — | `LIB_CLEAR` |
| 9 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 11 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 12 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 13 | Chọn Content Creator | (đã chọn; checkbox) | `LIB_SELECT` |
| 14 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 15 | 3 Agent [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 16 | Thao tác Content Creator | — | `LIB_MENU` |
| 17 | Chọn Image Prompt | (đã chọn; checkbox) | `LIB_SELECT` |
| 18 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 19 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 20 | Thao tác Image Prompt | — | `LIB_MENU` |
| 21 | Chọn Prompt Engineer | (đã chọn; checkbox) | `LIB_SELECT` |
| 22 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 23 | 2 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 24 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 25 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 27 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 28 | Thao tác Research Assistant | — | `LIB_MENU` |
| 29 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 31 | 1 Agent [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Script Writer | — | `LIB_MENU` |
| 33 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 35 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 37 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 38 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 39 | 1 Agent [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 40 | Thao tác UI Designer | — | `LIB_MENU` |

#### `filter.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tất cả Skill | (đã chọn; radio) | `LIB_FILTER_DRAFT` |
| 3 | Đã cài đặt | (chưa chọn; radio) | `LIB_FILTER_DRAFT` |
| 4 | Chưa cài đặt | (chưa chọn; radio) | `LIB_FILTER_DRAFT` |
| 5 | Cần cập nhật / xung đột | (chưa chọn; radio) | `LIB_FILTER_DRAFT` |
| 6 | Tên A–Z | (đã chọn; radio) | `LIB_FILTER_DRAFT` |
| 7 | Tên Z–A | (chưa chọn; radio) | `LIB_FILTER_DRAFT` |
| 8 | Hủy | — | `CANCEL` |
| 9 | Áp dụng | — | `LIB_FILTER_APPLY` |

#### `detail.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | 3 Agent [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 16 | Thao tác Image Prompt | — | `LIB_MENU` |
| 17 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 19 | 2 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 20 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 21 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 23 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 24 | Thao tác Research Assistant | — | `LIB_MENU` |
| 25 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 27 | 1 Agent [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 28 | Thao tác Script Writer | — | `LIB_MENU` |
| 29 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 31 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 33 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 35 | 1 Agent [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác UI Designer | — | `LIB_MENU` |
| 37 | Đóng chi tiết | — | `DETAIL_CLOSE` |
| 38 | Sửa thông tin | — | `META_OPEN` |
| 39 | Quản lý cài đặt | — | `INSTALL_OPEN` |
| 40 | Xử lý | — | `UPDATE_OPEN` |
| 41 | Xử lý (lượt 2) | — | `UPDATE_OPEN` |
| 42 | SKILL.md | — | `LIB_MD` |
| 43 | references/ | — | `LIB_FILE` |
| 44 | scripts/ | — | `LIB_FILE` |
| 45 | Xuất | — | `EXPORT_OPEN` |
| 46 | Thư mục | — | `OPEN_FOLDER` |
| 47 | Xóa khỏi thư viện | — | `DELETE_OPEN` |

#### `skill-menu.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Chi tiết | — | `LIB_DETAIL` |
| 3 | Chỉnh sửa thông tin | — | `META_OPEN` |
| 4 | Xuất Skill | — | `EXPORT_OPEN` |
| 5 | Di chuyển nhóm | — | `MOVE_OPEN` |
| 6 | Mở thư mục | — | `OPEN_FOLDER` |
| 7 | Xóa khỏi thư viện | — | `DELETE_OPEN` |
| 8 | Xong | — | `DONE` |

#### `metadata.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tên hiển thị | (ô nhập) | `META_FIELD` |
| 3 | Mô tả ngắn | (vùng nhập nhiều dòng) | `META_FIELD` |
| 4 | Nhóm Skill | (chọn: Nội dung, Prompt AI, Thiết kế, Coding, Chưa phân nhóm) | `META_FIELD` |
| 5 | Hủy | — | `CANCEL` |
| 6 | Lưu | — | `META_SAVE` |

#### `markdown.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Quay lại chi tiết | — | `EDITOR_BACK` |
| 2 | Chỉnh sửa | — | `EDITOR_OPEN` |

#### `editor.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Quay lại chi tiết | — | `EDITOR_BACK` |
| 2 | Lưu | — | `EDITOR_SAVE` |
| 3 | Nội dung chỉnh sửa | (vùng nhập nhiều dòng) | `EDITOR_FIELD` |

#### `discard-edit.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tiếp tục chỉnh sửa | — | `EDITOR_KEEP` |
| 3 | Bỏ thay đổi | — | `EDITOR_DISCARD` |

#### `import-source.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | File ZIP | — | `IMPORT_PICK` |
| 3 | SKILL.md | — | `IMPORT_PICK` |
| 4 | Thư mục | — | `IMPORT_PICK` |
| 5 | pickzip | (input picker nội bộ, không phải nút hiển thị) | `IMPORT_PICK_INTERNAL` |
| 6 | pickmd | (input picker nội bộ, không phải nút hiển thị) | `IMPORT_PICK_INTERNAL` |
| 7 | pickdir | (input picker nội bộ, không phải nút hiển thị) | `IMPORT_PICK_INTERNAL` |
| 8 | Nhập từ URL GitHub | — | `MP_URL_OPEN` |
| 9 | Dùng dữ liệu mẫu | — | `DEMO_ONLY` |
| 10 | Xong | — | `DONE` |

#### `import-preview.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Nhóm Skill | (chọn: Nội dung, Prompt AI, Thiết kế, Coding, Chưa phân nhóm) | `IMPORT_GROUP` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Tiếp tục | — | `IMPORT_NEXT` |

#### `import-conflict.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Bỏ qua Skill trùng tên | (đã chọn; radio) | `IMPORT_CHOICE` |
| 3 | Thay thế bản trong thư viện | (chưa chọn; radio) | `IMPORT_CHOICE` |
| 4 | Giữ riêng dưới tên hiển thị khác | (chưa chọn; radio) | `IMPORT_CHOICE` |
| 5 | Hủy | — | `CANCEL` |
| 6 | Nhập | — | `IMPORT_COMMIT` |

#### `import-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `export-single.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | ZIP | (đã chọn; radio) | `EXPORT_FORMAT` |
| 3 | Thư mục | (chưa chọn; radio) | `EXPORT_FORMAT` |
| 4 | Vị trí xuất | (ô nhập) | `EXPORT_PATH` |
| 5 | Hủy | — | `CANCEL` |
| 6 | Xuất | — | `EXPORT_COMMIT` |

#### `export-bulk.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | ZIP | (đã chọn; radio) | `EXPORT_FORMAT` |
| 3 | Thư mục | (chưa chọn; radio) | `EXPORT_FORMAT` |
| 4 | Vị trí xuất | (ô nhập) | `EXPORT_PATH` |
| 5 | Hủy | — | `CANCEL` |
| 6 | Xuất | — | `EXPORT_COMMIT` |

#### `install-single.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 3 | Codex | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 4 | OpenCode | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 5 | Gemini CLI | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `INSTALL_AGENT` |
| 6 | Global | — | `INSTALL_SCOPE` |
| 7 | Project | — | `INSTALL_SCOPE` |
| 8 | Hủy | — | `CANCEL` |
| 9 | Tiếp tục | (khóa ở trạng thái mẫu) | `INSTALL_NEXT` |

#### `install-bulk.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 3 | Codex | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 4 | OpenCode | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 5 | Gemini CLI | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `INSTALL_AGENT` |
| 6 | Global | — | `INSTALL_SCOPE` |
| 7 | Project | — | `INSTALL_SCOPE` |
| 8 | Hủy | — | `CANCEL` |
| 9 | Tiếp tục | (khóa ở trạng thái mẫu) | `INSTALL_NEXT` |

#### `install-project.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 3 | Codex | (đã chọn; checkbox) | `INSTALL_AGENT` |
| 4 | OpenCode | (chưa chọn; checkbox) | `INSTALL_AGENT` |
| 5 | Gemini CLI | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `INSTALL_AGENT` |
| 6 | Global | — | `INSTALL_SCOPE` |
| 7 | Project | — | `INSTALL_SCOPE` |
| 8 | Đường dẫn dự án | (ô nhập) | `INSTALL_PATH` |
| 9 | Hủy | — | `CANCEL` |
| 10 | Tiếp tục | — | `INSTALL_NEXT` |

#### `install-review.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Áp dụng | — | `INSTALL_APPLY` |

#### `install-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `update-conflict.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Giữ bản đang cài | (đã chọn; radio) | `UPDATE_CHOICE` |
| 3 | Thay bằng bản thư viện (sao lưu trước) | (chưa chọn; radio) | `UPDATE_CHOICE` |
| 4 | Hủy thay đổi | (chưa chọn; radio) | `UPDATE_CHOICE` |
| 5 | Hủy | — | `CANCEL` |
| 6 | Áp dụng | — | `UPDATE_APPLY` |

#### `uninstall.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code · Global | (chưa chọn; checkbox) | `UNINSTALL_SELECT` |
| 3 | Codex · Global | (đã chọn; checkbox) | `UNINSTALL_SELECT` |
| 4 | Hủy | — | `CANCEL` |
| 5 | Gỡ bỏ | — | `UNINSTALL_COMMIT` |

#### `delete-skill.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Xóa | — | `DELETE_COMMIT` |

#### `add-group.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tên nhóm | (ô nhập) | `GROUP_FIELD` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Lưu | — | `GROUP_SAVE` |

#### `edit-group.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tên nhóm | (ô nhập) | `GROUP_FIELD` |
| 3 | Xóa nhóm | — | `GROUP_DELETE_OPEN` |
| 4 | Hủy | — | `CANCEL` |
| 5 | Lưu | — | `GROUP_SAVE` |

#### `delete-group.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Xóa nhóm | — | `GROUP_DELETE` |

#### `bulk-menu.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Di chuyển nhóm | — | `MOVE_OPEN` |
| 3 | Gỡ cài đặt | — | `UNINSTALL_OPEN` |
| 4 | Xóa khỏi thư viện | — | `DELETE_OPEN` |
| 5 | Xong | — | `DONE` |

#### `move-group.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Nhóm đích | (chọn: Nội dung, Prompt AI, Thiết kế, Coding, Chưa phân nhóm) | `MOVE_FIELD` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Di chuyển | — | `MOVE_COMMIT` |

#### `agents.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Quét | — | `AGENT_SCAN` |
| 2 | Thêm Agent | — | `AGENT_ADD` |
| 3 | Quét Skill | — | `SCAN_START` |
| 4 | Phạm vi quét | — | `SCAN_SCOPE` |
| 5 | Quản lý | — | `AGENT_MANAGE` |
| 6 | Quản lý (lượt 2) | — | `AGENT_MANAGE` |
| 7 | Quản lý (lượt 3) | — | `AGENT_MANAGE` |
| 8 | Quản lý (lượt 4) | — | `AGENT_MANAGE` |
| 9 | Cấu hình | — | `AGENT_CONFIG` |
| 10 | Cấu hình (lượt 2) | — | `AGENT_CONFIG` |
| 11 | Cấu hình (lượt 3) | — | `AGENT_CONFIG` |
| 12 | Cấu hình (lượt 4) | — | `AGENT_CONFIG` |

#### `agent-detail.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Quay lại Agents | — | `AGENT_BACK` |
| 2 | Cấu hình | — | `AGENT_CONFIG` |
| 3 | Quét Skill | — | `SCAN_START` |
| 4 | Phạm vi quét | — | `SCAN_SCOPE` |
| 5 | Chi tiết | — | `LIB_DETAIL` |
| 6 | Gỡ cài đặt | — | `UNINSTALL_OPEN` |
| 7 | Gỡ cài đặt (lượt 2) | — | `UNINSTALL_OPEN` |
| 8 | Gỡ cài đặt (lượt 3) | — | `UNINSTALL_OPEN` |
| 9 | Xử lý | — | `UPDATE_OPEN` |
| 10 | Xử lý (lượt 2) | — | `UPDATE_OPEN` |

#### `agent-config.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tên Agent | (ô nhập) | `AGENT_FIELD` |
| 3 | Thư mục Skill (Global) | (ô nhập) | `AGENT_FIELD` |
| 4 | Hủy | — | `CANCEL` |
| 5 | Lưu | — | `AGENT_SAVE` |

#### `agent-custom.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tên Agent | (ô nhập) | `AGENT_FIELD` |
| 3 | Thư mục Skill (Global) | (ô nhập) | `AGENT_FIELD` |
| 4 | Hủy | — | `CANCEL` |
| 5 | Lưu | — | `AGENT_SAVE` |

#### `scan.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Quét | — | `AGENT_SCAN` |

#### `scan-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `settings.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đăng nhập | — | `LOGIN_OPEN` |
| 2 | Theo dõi thư mục | (đã chọn; checkbox) | `WATCH` |
| 3 | Quản lý | — | `ROOTS_OPEN` |
| 4 | Thay đổi | — | `SET_STORAGE` |
| 5 | Thay đổi (lượt 2) | — | `SET_LANGUAGE` |
| 6 | Sao lưu | — | `BACKUP_OPEN` |
| 7 | Khôi phục | — | `RESTORE_OPEN` |
| 8 | Mở | — | `TRASH_OPEN` |
| 9 | Xem | — | `LOG_OPEN` |

#### `storage.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Thư mục thư viện | (ô nhập) | `STORAGE_FIELD` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Lưu | — | `STORAGE_SAVE` |

#### `language.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tiếng Việt | (đã chọn; radio) | `LANG_SELECT` |
| 3 | English | (chưa chọn; radio; khóa ở trạng thái mẫu) | `LANG_SELECT` |
| 4 | Xong | — | `DONE` |

#### `backup.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Thư mục lưu bản sao | (ô nhập) | `BACKUP_PATH` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Sao lưu | — | `BACKUP_COMMIT` |

#### `restore.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Chọn file sao lưu mẫu | — | `RESTORE_PICK` |
| 3 | Xong | — | `DONE` |

#### `restore-review.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Gộp dữ liệu, giữ bản hiện có | (đã chọn; radio) | `RESTORE_MODE` |
| 3 | Thay thế dữ liệu thư viện | (chưa chọn; radio) | `RESTORE_MODE` |
| 4 | Hủy | — | `CANCEL` |
| 5 | Khôi phục | — | `RESTORE_COMMIT` |

#### `trash.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Khôi phục [Khôi phục Thumbnail Designer] | — | `TRASH_RESTORE` |
| 3 | Xóa hẳn [Xóa hẳn Thumbnail Designer] | — | `PURGE_OPEN` |
| 4 | Xong | — | `DONE` |

#### `purge-trash.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Xóa hẳn | — | `PURGE_COMMIT` |

#### `logs.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `error-state.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `files.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | guide.md | — | `LIB_FILE` |
| 3 | Xong | — | `DONE` |

#### `empty-library.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `LIB_ALL` |
| 5 | Nhập Skill | — | `IMPORT_OPEN` |

#### `backup-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `import-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `install-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `export-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `scan-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `backup-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `restore-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `export-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `restore-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `invalid-import.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `empty-trash.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `agent-unavailable.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `marketplace.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |

#### `mp-search.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |

#### `mp-filter.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Danh mục | (chọn: Tất cả, Coding, Nội dung, Prompt AI, Thiết kế, Nghiên cứu, Văn phòng, Khác) | `MP_FILTER_FIELD` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa tải, Đã tải, Có cập nhật, Trong thùng rác, Có trên máy) | `MP_FILTER_FIELD` |
| 4 | Sắp xếp | (chọn: Mặc định, Mới cập nhật, Tên A–Z) | `MP_FILTER_FIELD` |
| 5 | Đặt lại | — | `MP_FILTER_RESET` |
| 6 | Hủy | — | `CANCEL` |
| 7 | Áp dụng | — | `MP_FILTER_APPLY` |

#### `mp-filtered.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Coding × | — | `MP_CHIP` |
| 6 | Có cập nhật × | — | `MP_CHIP` |
| 7 | Xóa lọc | — | `MP_CLEAR` |
| 8 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 9 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |

#### `mp-empty-search.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Xóa bộ lọc | — | `MP_CLEAR` |

#### `mp-empty-catalog.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Làm mới danh mục (lượt 2) | — | `MP_REFRESH` |
| 5 | Thao tác Marketplace | — | `MP_MENU` |
| 6 | Quản lý kho | — | `MP_REPOS` |

#### `mp-detail.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |
| 25 | Đóng chi tiết Marketplace | — | `MP_DETAIL_CLOSE` |
| 26 | Tổng quan | — | `MP_TAB` |
| 27 | SKILL.md | — | `MP_TAB` |
| 28 | Tệp | — | `MP_TAB` |
| 29 | Thông tin nguồn GitHub | — | `MP_SOURCE` |
| 30 | Tải vào thư viện | — | `MP_ACTION` |

#### `mp-content.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |
| 25 | Đóng chi tiết Marketplace | — | `MP_DETAIL_CLOSE` |
| 26 | Tổng quan | — | `MP_TAB` |
| 27 | SKILL.md | — | `MP_TAB` |
| 28 | Tệp | — | `MP_TAB` |
| 29 | Tải vào thư viện | — | `MP_ACTION` |

#### `mp-files.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |
| 25 | Đóng chi tiết Marketplace | — | `MP_DETAIL_CLOSE` |
| 26 | Tổng quan | — | `MP_TAB` |
| 27 | SKILL.md | — | `MP_TAB` |
| 28 | SKILL.md (lượt 2) | — | `MP_TAB` |
| 29 | Tệp | — | `MP_TAB` |
| 30 | references/guide.md | — | `MP_FILE` |
| 31 | scripts/example.py | — | `MP_FILE` |
| 32 | Tải vào thư viện | — | `MP_ACTION` |

#### `mp-file-preview.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |
| 25 | Đóng chi tiết Marketplace | — | `MP_DETAIL_CLOSE` |
| 26 | Tổng quan | — | `MP_TAB` |
| 27 | SKILL.md | — | `MP_TAB` |
| 28 | SKILL.md (lượt 2) | — | `MP_TAB` |
| 29 | Tệp | — | `MP_TAB` |
| 30 | references/guide.md | — | `MP_FILE` |
| 31 | scripts/example.py | — | `MP_FILE` |
| 32 | Tải vào thư viện | — | `MP_ACTION` |

#### `mp-menu.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Nhập từ URL GitHub | — | `MP_URL_OPEN` |
| 3 | Quản lý kho Skill | — | `MP_REPOS` |
| 4 | Kiểm tra cập nhật | — | `MP_UPDATES` |
| 5 | Xong | — | `DONE` |

#### `mp-repos.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | anthropics/skills | (đã chọn; checkbox) | `MP_REPO_TOGGLE` |
| 3 | Xóa kho anthropics/skills | — | `MP_REPO_REMOVE_OPEN` |
| 4 | openai/plugins | (đã chọn; checkbox) | `MP_REPO_TOGGLE` |
| 5 | Xóa kho openai/plugins | — | `MP_REPO_REMOVE_OPEN` |
| 6 | vercel-labs/agent-skills | (đã chọn; checkbox) | `MP_REPO_TOGGLE` |
| 7 | Xóa kho vercel-labs/agent-skills | — | `MP_REPO_REMOVE_OPEN` |
| 8 | github/awesome-copilot | (đã chọn; checkbox) | `MP_REPO_TOGGLE` |
| 9 | Xóa kho github/awesome-copilot | — | `MP_REPO_REMOVE_OPEN` |
| 10 | Thêm repository | — | `MP_REPO_ADD_OPEN` |
| 11 | Xong | — | `DONE` |

#### `mp-add-repo.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | URL repository | (ô nhập) | `MP_URL_FIELD` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Thêm kho | — | `MP_REPO_ADD` |

#### `mp-invalid-url.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | URL repository hoặc thư mục Skill | (ô nhập) | `MP_URL_FIELD` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Xem trước | — | `MP_URL_PREVIEW` |

#### `mp-remove-repo.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Xóa kho | — | `MP_REPO_REMOVE` |

#### `mp-url.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | URL repository hoặc thư mục Skill | (ô nhập) | `MP_URL_FIELD` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Xem trước | — | `MP_URL_PREVIEW` |

#### `mp-url-preview.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tải | — | `MP_ACTION` |
| 3 | Tải (lượt 2) | — | `MP_ACTION` |
| 4 | Tải (lượt 3) | — | `MP_ACTION` |
| 5 | Xong | — | `DONE` |

#### `mp-url-empty.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `mp-refreshing.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `mp-refreshed.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |

#### `mp-download.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `mp-validating.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `mp-review.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem thông tin nguồn | — | `MP_SOURCE` |
| 3 | Tôi đã xem xét và muốn tiếp tục | (chưa chọn; checkbox) | `MP_REVIEW_CHECK` |
| 4 | Hủy | — | `CANCEL` |
| 5 | Tải Skill | (khóa ở trạng thái mẫu) | `MP_DOWNLOAD` |

#### `mp-source.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `MP_SOURCE_DONE` |

#### `mp-saved.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tiếp tục khám phá | — | `MP_CONTINUE` |
| 3 | Mở thư viện | — | `MP_OPEN_LIBRARY` |

#### `mp-already-saved.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Đã tải [Đã tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |
| 25 | Đóng chi tiết Marketplace | — | `MP_DETAIL_CLOSE` |
| 26 | Tổng quan | — | `MP_TAB` |
| 27 | SKILL.md | — | `MP_TAB` |
| 28 | Tệp | — | `MP_TAB` |
| 29 | Thông tin nguồn GitHub | — | `MP_SOURCE` |
| 30 | Mở thư viện | — | `MP_OPEN_LIBRARY` |

#### `mp-updates.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Cập nhật | — | `MP_UPDATE_OPEN` |
| 3 | Xong | — | `DONE` |

#### `mp-update.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Cập nhật | — | `MP_UPDATE_COMMIT` |

#### `mp-update-conflict.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Đồng ý thay thế sau khi sao lưu | (chưa chọn; checkbox) | `MP_UPDATE_CHECK` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Cập nhật | (khóa ở trạng thái mẫu) | `MP_UPDATE_COMMIT` |

#### `mp-updated.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tiếp tục khám phá | — | `MP_CONTINUE` |
| 3 | Mở thư viện | — | `MP_OPEN_LIBRARY` |

#### `mp-duplicate.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Lưu riêng | — | `MP_KEEP_SEPARATE` |

#### `mp-trash.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Khôi phục | — | `MP_TRASH` |

#### `mp-cached.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Chi tiết | — | `MP_CACHE_DETAIL` |
| 6 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 7 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 8 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 9 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 10 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 11 | Tải [Tải PDF] | — | `MP_ACTION` |
| 12 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 13 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 14 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 15 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 16 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 17 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 18 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 19 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 20 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 21 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 22 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 23 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 24 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 25 | Tải [Tải Document Workflow] | — | `MP_ACTION` |

#### `mp-network-error.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Thử lại mẫu | — | `MP_RETRY` |

#### `mp-rate-limit.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Thử lại mẫu | — | `MP_RETRY` |

#### `mp-failed.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Thử lại | — | `MP_RETRY` |

#### `mp-blocked.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xong | — | `DONE` |

#### `mp-library-source.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | 3 Agent [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Frontend Design | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Chi tiết Frontend Design] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Frontend Design] | — | `INSTALL_OPEN` |
| 16 | Thao tác Frontend Design | — | `LIB_MENU` |
| 17 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 19 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 20 | Thao tác Image Prompt | — | `LIB_MENU` |
| 21 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 23 | 2 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 24 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 25 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 27 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 28 | Thao tác Research Assistant | — | `LIB_MENU` |
| 29 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 31 | 1 Agent [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Script Writer | — | `LIB_MENU` |
| 33 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 35 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 37 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 38 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 39 | 1 Agent [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 40 | Thao tác UI Designer | — | `LIB_MENU` |
| 41 | Đóng chi tiết | — | `DETAIL_CLOSE` |
| 42 | Xem trên Marketplace | — | `LIB_MP` |
| 43 | Sửa thông tin | — | `META_OPEN` |
| 44 | Quản lý cài đặt | — | `INSTALL_OPEN` |
| 45 | SKILL.md | — | `LIB_MD` |
| 46 | references/ | — | `LIB_FILE` |
| 47 | scripts/ | — | `LIB_FILE` |
| 48 | Xuất | — | `EXPORT_OPEN` |
| 49 | Thư mục | — | `OPEN_FOLDER` |
| 50 | Xóa khỏi thư viện | — | `DELETE_OPEN` |

#### `mp-collapsed.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Marketplace | (ô nhập) | `MP_SEARCH` |
| 2 | Bộ lọc Marketplace | — | `MP_FILTER` |
| 3 | Làm mới danh mục | — | `MP_REFRESH` |
| 4 | Thao tác Marketplace | — | `MP_MENU` |
| 5 | Frontend Design Thiết kế giao diện web rõ ràng, có tính thẩm mỹ. [Xem Frontend Design] | — | `MP_DETAIL` |
| 6 | Tải [Tải Frontend Design] | — | `MP_ACTION` |
| 7 | Web Design Guidelines Rà soát trải nghiệm người dùng và chất lượng giao diện. [Xem Web Design Guidelines] | — | `MP_DETAIL` |
| 8 | Tải [Tải Web Design Guidelines] | — | `MP_ACTION` |
| 9 | PDF Đọc, phân tích và xử lý tài liệu PDF. [Xem PDF] | — | `MP_DETAIL` |
| 10 | Tải [Tải PDF] | — | `MP_ACTION` |
| 11 | React Best Practices Tối ưu cấu trúc và hiệu năng ứng dụng React. [Xem React Best Practices] | — | `MP_DETAIL` |
| 12 | Tải [Tải React Best Practices] | — | `MP_ACTION` |
| 13 | Code Reviewer Kiểm tra mã nguồn, phát hiện lỗi và rủi ro. [Xem Code Reviewer] | — | `MP_DETAIL` |
| 14 | Cập nhật [Cập nhật Code Reviewer] | — | `MP_ACTION` |
| 15 | Prompt Toolkit Xây dựng và tối ưu prompt theo mục tiêu. [Xem Prompt Toolkit] | — | `MP_DETAIL` |
| 16 | Tải [Tải Prompt Toolkit] | — | `MP_ACTION` |
| 17 | Writing Assistant Viết và biên tập nội dung theo yêu cầu. [Xem Writing Assistant] | — | `MP_DETAIL` |
| 18 | Tải [Tải Writing Assistant] | — | `MP_ACTION` |
| 19 | Research Notes Tổng hợp tài liệu và quản lý ghi chú nghiên cứu. [Xem Research Notes] | — | `MP_DETAIL` |
| 20 | Tải [Tải Research Notes] | — | `MP_ACTION` |
| 21 | Algorithmic Art Tạo hình ảnh bằng quy trình sáng tạo thuật toán. [Xem Algorithmic Art] | — | `MP_DETAIL` |
| 22 | Tải [Tải Algorithmic Art] | — | `MP_ACTION` |
| 23 | Document Workflow Chuẩn hóa quy trình xử lý tài liệu. [Xem Document Workflow] | — | `MP_DETAIL` |
| 24 | Tải [Tải Document Workflow] | — | `MP_ACTION` |

#### `sync-signed-out.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đăng nhập | — | `LOGIN_OPEN` |
| 2 | Theo dõi thư mục | (đã chọn; checkbox) | `WATCH` |
| 3 | Quản lý | — | `ROOTS_OPEN` |
| 4 | Thay đổi | — | `SET_STORAGE` |
| 5 | Thay đổi (lượt 2) | — | `SET_LANGUAGE` |
| 6 | Sao lưu | — | `BACKUP_OPEN` |
| 7 | Khôi phục | — | `RESTORE_OPEN` |
| 8 | Mở | — | `TRASH_OPEN` |
| 9 | Xem | — | `LOG_OPEN` |

#### `sync-login.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tiếp tục với Google | — | `OAUTH` |
| 3 | Để sau | — | `LATER` |

#### `sync-authorize.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tài khoản đã có bản đồng bộ | — | `DEMO_ONLY` |
| 3 | Tài khoản mới | — | `DEMO_ONLY` |
| 4 | Mô phỏng lỗi đăng nhập | — | `DEMO_ONLY` |
| 5 | Hủy | — | `CANCEL` |

#### `sync-auth-error.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Thử lại | — | `OAUTH` |

#### `sync-first-new.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tự động đồng bộ | (đã chọn; checkbox) | `SYNC_AUTO` |
| 3 | Để sau | — | `LATER` |
| 4 | Bắt đầu đồng bộ | — | `SYNC_INIT_NEW` |

#### `sync-first-existing.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tự động đồng bộ | (đã chọn; checkbox) | `SYNC_AUTO` |
| 3 | Để sau | — | `LATER` |
| 4 | Khôi phục thư viện | — | `SYNC_INIT_EXISTING` |

#### `sync-first-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Về thư viện | — | `SYNC_LIBRARY` |
| 3 | Khôi phục cài đặt | — | `CLOUD_RESTORE_OPEN` |

#### `sync-settings.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Quản lý | — | `ACCOUNT_OPEN` |
| 2 | Quản lý (lượt 2) | — | `ROOTS_OPEN` |
| 3 | Tự động đồng bộ | (đã chọn; checkbox) | `SYNC_AUTO` |
| 4 | Đồng bộ ngay | — | `SYNC_RUN` |
| 5 | Quản lý thiết bị | — | `DEVICE_LIST` |
| 6 | Quản lý dữ liệu | — | `SYNC_DATA` |
| 7 | Theo dõi thư mục | (đã chọn; checkbox) | `WATCH` |
| 8 | Thay đổi | — | `SET_STORAGE` |
| 9 | Thay đổi (lượt 2) | — | `SET_LANGUAGE` |
| 10 | Sao lưu | — | `BACKUP_OPEN` |
| 11 | Khôi phục | — | `RESTORE_OPEN` |
| 12 | Mở | — | `TRASH_OPEN` |
| 13 | Xem | — | `LOG_OPEN` |

#### `sync-account.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Đồng bộ ngay | — | `SYNC_RUN` |
| 3 | Khôi phục cài đặt từ máy khác | — | `CLOUD_RESTORE_OPEN` |
| 4 | Quản lý thiết bị | — | `DEVICE_LIST` |
| 5 | Cài đặt đồng bộ | — | `SYNC_SETTINGS` |
| 6 | Đăng xuất | — | `SYNC_LOGOUT_OPEN` |
| 7 | Xong | — | `DONE` |

#### `sync-library.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | Cài đặt [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 16 | Thao tác Image Prompt | — | `LIB_MENU` |
| 17 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 19 | Cài đặt [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 20 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 21 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 23 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 24 | Thao tác Research Assistant | — | `LIB_MENU` |
| 25 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 27 | Cài đặt [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 28 | Thao tác Script Writer | — | `LIB_MENU` |
| 29 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 31 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 33 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 35 | Cài đặt [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác UI Designer | — | `LIB_MENU` |

#### `sync-devices.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Khôi phục [Khôi phục MacBook Pro] | — | `CLOUD_RESTORE_OPEN` |
| 3 | Xóa hồ sơ MacBook Pro | — | `DEVICE_REMOVE_OPEN` |
| 4 | Khôi phục [Khôi phục Mac mini] | — | `CLOUD_RESTORE_OPEN` |
| 5 | Xóa hồ sơ Mac mini | — | `DEVICE_REMOVE_OPEN` |
| 6 | Đổi tên [Đổi tên thiết bị] | — | `DEVICE_RENAME_OPEN` |
| 7 | Xong | — | `DONE` |

#### `sync-rename-device.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tên thiết bị | (ô nhập) | `DEVICE_FIELD` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Lưu | — | `DEVICE_SAVE` |

#### `sync-remove-device.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Xóa hồ sơ | — | `DEVICE_REMOVE` |

#### `sync-restore-select.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Thiết bị nguồn | (chọn: MacBook Pro, Mac mini) | `CLOUD_DEVICE_FIELD` |
| 3 | Chọn tất cả Skill | (đã chọn; checkbox) | `CLOUD_SKILL_SELECT` |
| 4 | Content Creator | (đã chọn; checkbox) | `CLOUD_SKILL_SELECT` |
| 5 | Script Writer | (đã chọn; checkbox) | `CLOUD_SKILL_SELECT` |
| 6 | Prompt Engineer | (đã chọn; checkbox) | `CLOUD_SKILL_SELECT` |
| 7 | Image Prompt | (đã chọn; checkbox) | `CLOUD_SKILL_SELECT` |
| 8 | UI Designer | (đã chọn; checkbox) | `CLOUD_SKILL_SELECT` |
| 9 | Hủy | — | `CANCEL` |
| 10 | Tiếp tục | — | `CLOUD_NEXT` |

#### `sync-restore-agents.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code | (đã chọn; checkbox) | `CLOUD_AGENT` |
| 3 | Codex | (đã chọn; checkbox) | `CLOUD_AGENT` |
| 4 | Gemini CLI | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `CLOUD_AGENT` |
| 5 | Website quản lý | (ô nhập) | `CLOUD_PROJECT` |
| 6 | Quay lại | — | `BACK` |
| 7 | Xem trước | — | `CLOUD_PREVIEW` |

#### `sync-restore-review.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Cài đặt hàng loạt | — | `CLOUD_COMMIT` |

#### `sync-restore-project.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Cài đặt hàng loạt | — | `CLOUD_COMMIT` |

#### `sync-restore-result.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quản lý Agent | — | `CLOUD_AGENT_MANAGE` |
| 3 | Xong | — | `DONE` |

#### `sync-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `sync-restore-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `sync-success.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | Cài đặt [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 16 | Thao tác Image Prompt | — | `LIB_MENU` |
| 17 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 19 | Cài đặt [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 20 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 21 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 23 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 24 | Thao tác Research Assistant | — | `LIB_MENU` |
| 25 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 27 | Cài đặt [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 28 | Thao tác Script Writer | — | `LIB_MENU` |
| 29 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 31 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 33 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 35 | Cài đặt [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác UI Designer | — | `LIB_MENU` |

#### `sync-conflict.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem đối chiếu | — | `SYNC_COMPARE` |
| 3 | Giữ cả hai bản | (đã chọn; radio) | `SYNC_CHOICE` |
| 4 | Giữ bản trên máy | (chưa chọn; radio) | `SYNC_CHOICE` |
| 5 | Giữ bản đã lưu | (chưa chọn; radio) | `SYNC_CHOICE` |
| 6 | Hủy | — | `CANCEL` |
| 7 | Áp dụng | — | `SYNC_APPLY` |

#### `sync-conflict-compare.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Ẩn đối chiếu | — | `SYNC_COMPARE` |
| 3 | Giữ cả hai bản | (đã chọn; radio) | `SYNC_CHOICE` |
| 4 | Giữ bản trên máy | (chưa chọn; radio) | `SYNC_CHOICE` |
| 5 | Giữ bản đã lưu | (chưa chọn; radio) | `SYNC_CHOICE` |
| 6 | Hủy | — | `CANCEL` |
| 7 | Áp dụng | — | `SYNC_APPLY` |

#### `sync-restore-multi-project.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code | (đã chọn; checkbox) | `CLOUD_AGENT` |
| 3 | Codex | (đã chọn; checkbox) | `CLOUD_AGENT` |
| 4 | Gemini CLI | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `CLOUD_AGENT` |
| 5 | Website quản lý | (ô nhập) | `CLOUD_PROJECT` |
| 6 | Ứng dụng Desktop | (ô nhập) | `CLOUD_PROJECT` |
| 7 | Quay lại | — | `BACK` |
| 8 | Xem trước | — | `CLOUD_PREVIEW` |

#### `sync-restore-multi-review.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Cài đặt hàng loạt | — | `CLOUD_COMMIT` |

#### `sync-restore-mapping-error.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code | (đã chọn; checkbox) | `CLOUD_AGENT` |
| 3 | Codex | (đã chọn; checkbox) | `CLOUD_AGENT` |
| 4 | Gemini CLI | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `CLOUD_AGENT` |
| 5 | Website quản lý | (ô nhập) | `CLOUD_PROJECT` |
| 6 | Ứng dụng Desktop | (ô nhập) | `CLOUD_PROJECT` |
| 7 | Quay lại | — | `BACK` |
| 8 | Xem trước | — | `CLOUD_PREVIEW` |

#### `sync-pending.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. (đã sửa) [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | Cài đặt [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 16 | Thao tác Image Prompt | — | `LIB_MENU` |
| 17 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 19 | Cài đặt [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 20 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 21 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 23 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 24 | Thao tác Research Assistant | — | `LIB_MENU` |
| 25 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 27 | Cài đặt [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 28 | Thao tác Script Writer | — | `LIB_MENU` |
| 29 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 31 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 33 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 35 | Cài đặt [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác UI Designer | — | `LIB_MENU` |

#### `sync-data.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tạm dừng đồng bộ | — | `SYNC_PAUSE_OPEN` |
| 3 | Xóa dữ liệu đã đồng bộ | — | `SYNC_DELETE_OPEN` |
| 4 | Xong | — | `DONE` |

#### `sync-pause.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Tạm dừng | — | `SYNC_PAUSE` |

#### `sync-resume.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Tiếp tục | — | `SYNC_RESUME` |

#### `sync-paused.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Quản lý | — | `ACCOUNT_OPEN` |
| 2 | Quản lý (lượt 2) | — | `ROOTS_OPEN` |
| 3 | Tự động đồng bộ | (đã chọn; checkbox) | `SYNC_AUTO` |
| 4 | Đồng bộ ngay | — | `SYNC_RUN` |
| 5 | Quản lý thiết bị | — | `DEVICE_LIST` |
| 6 | Quản lý dữ liệu | — | `SYNC_DATA` |
| 7 | Theo dõi thư mục | (đã chọn; checkbox) | `WATCH` |
| 8 | Thay đổi | — | `SET_STORAGE` |
| 9 | Thay đổi (lượt 2) | — | `SET_LANGUAGE` |
| 10 | Sao lưu | — | `BACKUP_OPEN` |
| 11 | Khôi phục | — | `RESTORE_OPEN` |
| 12 | Mở | — | `TRASH_OPEN` |
| 13 | Xem | — | `LOG_OPEN` |

#### `sync-signout.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Đăng xuất | — | `SYNC_LOGOUT` |

#### `sync-delete.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tôi hiểu và muốn xóa dữ liệu đã lưu | (chưa chọn; checkbox) | `SYNC_DELETE_CHECK` |
| 3 | Hủy | — | `CANCEL` |
| 4 | Xóa dữ liệu | (khóa ở trạng thái mẫu) | `SYNC_DELETE` |

#### `sync-reauth.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Tiếp tục với Google (mẫu) | — | `SYNC_REAUTH` |

#### `sync-offline.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Thử lại mẫu | — | `SYNC_RETRY` |

#### `sync-quota.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Thử lại mẫu | — | `SYNC_RETRY` |

#### `sync-expired.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Đăng nhập lại | — | `SYNC_REAUTH_OPEN` |

#### `sync-error.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Thử lại mẫu | — | `SYNC_RETRY` |

#### `sync-rate.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Thử lại mẫu | — | `SYNC_RETRY` |

#### `sync-conflict-backups.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Khôi phục bản sao | — | `SYNC_BACKUP_RESTORE` |
| 3 | Khôi phục bản sao (lượt 2) | — | `SYNC_BACKUP_RESTORE` |
| 4 | Quay lại | — | `BACK` |
| 5 | Xong | — | `DONE` |

#### `sync-conflict-delete.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Ẩn đối chiếu | — | `SYNC_COMPARE` |
| 3 | Giữ bản còn tồn tại | (đã chọn; radio) | `SYNC_CHOICE` |
| 4 | Giữ bản trên máy | (chưa chọn; radio) | `SYNC_CHOICE` |
| 5 | Giữ trạng thái xóa trên Drive | (chưa chọn; radio) | `SYNC_CHOICE` |
| 6 | Hủy | — | `CANCEL` |
| 7 | Áp dụng | — | `SYNC_APPLY` |

#### `sync-conflict-multiple.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Ẩn đối chiếu | — | `SYNC_COMPARE` |
| 3 | Giữ cả hai bản | (đã chọn; radio) | `SYNC_CHOICE` |
| 4 | Giữ bản trên máy | (chưa chọn; radio) | `SYNC_CHOICE` |
| 5 | Giữ bản đã lưu | (chưa chọn; radio) | `SYNC_CHOICE` |
| 6 | Hủy | — | `CANCEL` |
| 7 | Áp dụng | — | `SYNC_APPLY` |

#### `sync-restore-destination-conflict.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Cài đặt hàng loạt | (khóa ở trạng thái mẫu) | `CLOUD_COMMIT` |

#### `scan-first-launch.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tìm kiếm | (ô nhập) | `SCAN_SEARCH` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh) | `SCAN_FILTER` |
| 4 | Chọn Skill mới đang hiển thị | (đã chọn; checkbox) | `SCAN_ALL` |
| 5 | Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer] | — | `SCAN_VIEW` |
| 6 | Chọn Frontend Design | (đã chọn; checkbox) | `SCAN_SELECT` |
| 7 | Frontend Design Claude Code · 1 vị trí [Xem Frontend Design] | — | `SCAN_VIEW` |
| 8 | Chọn Research Notes | (đã chọn; checkbox) | `SCAN_SELECT` |
| 9 | Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes] | — | `SCAN_VIEW` |
| 10 | Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer] | — | `SCAN_VIEW` |
| 11 | Skill Creator Claude Code · 1 vị trí [Xem Skill Creator] | — | `SCAN_VIEW` |
| 12 | System Tools Codex · 1 vị trí [Xem System Tools] | — | `SCAN_VIEW` |
| 13 | Linked Skill Claude Code · 1 vị trí [Xem Linked Skill] | — | `SCAN_VIEW` |
| 14 | Broken Skill Claude Code · 1 vị trí [Xem Broken Skill] | — | `SCAN_VIEW` |
| 15 | Private Workflow Claude Code · 1 vị trí [Xem Private Workflow] | — | `SCAN_VIEW` |
| 16 | Để sau | — | `LATER` |
| 17 | Thêm vào thư viện (2) | — | `SCAN_ADOPT` |

#### `scan-scope.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Claude Code | (đã chọn; checkbox) | `SCAN_SCOPE_CHOICE` |
| 3 | Codex | (đã chọn; checkbox) | `SCAN_SCOPE_CHOICE` |
| 4 | OpenCode | (đã chọn; checkbox) | `SCAN_SCOPE_CHOICE` |
| 5 | Gemini CLI | (chưa chọn; checkbox; khóa ở trạng thái mẫu) | `SCAN_SCOPE_CHOICE` |
| 6 | Project đã đăng ký | (đã chọn; checkbox) | `SCAN_SCOPE_CHOICE` |
| 7 | Quản lý thư mục | — | `ROOTS_OPEN` |
| 8 | Hủy | — | `CANCEL` |
| 9 | Quét Skill | — | `SCAN_START` |

#### `scan-discovery-progress.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |

#### `scan-results.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tìm kiếm | (ô nhập) | `SCAN_SEARCH` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh) | `SCAN_FILTER` |
| 4 | Chọn Skill mới đang hiển thị | (đã chọn; checkbox) | `SCAN_ALL` |
| 5 | Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer] | — | `SCAN_VIEW` |
| 6 | Chọn Frontend Design | (đã chọn; checkbox) | `SCAN_SELECT` |
| 7 | Frontend Design Claude Code · 1 vị trí [Xem Frontend Design] | — | `SCAN_VIEW` |
| 8 | Chọn Research Notes | (đã chọn; checkbox) | `SCAN_SELECT` |
| 9 | Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes] | — | `SCAN_VIEW` |
| 10 | Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer] | — | `SCAN_VIEW` |
| 11 | Skill Creator Claude Code · 1 vị trí [Xem Skill Creator] | — | `SCAN_VIEW` |
| 12 | System Tools Codex · 1 vị trí [Xem System Tools] | — | `SCAN_VIEW` |
| 13 | Linked Skill Claude Code · 1 vị trí [Xem Linked Skill] | — | `SCAN_VIEW` |
| 14 | Broken Skill Claude Code · 1 vị trí [Xem Broken Skill] | — | `SCAN_VIEW` |
| 15 | Private Workflow Claude Code · 1 vị trí [Xem Private Workflow] | — | `SCAN_VIEW` |
| 16 | Để sau | — | `LATER` |
| 17 | Thêm vào thư viện (2) | — | `SCAN_ADOPT` |

#### `scan-search.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tìm kiếm | (ô nhập) | `SCAN_SEARCH` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh) | `SCAN_FILTER` |
| 4 | Chọn Skill mới đang hiển thị | (đã chọn; checkbox) | `SCAN_ALL` |
| 5 | Chọn Research Notes | (đã chọn; checkbox) | `SCAN_SELECT` |
| 6 | Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes] | — | `SCAN_VIEW` |
| 7 | Để sau | — | `LATER` |
| 8 | Thêm vào thư viện (2) | — | `SCAN_ADOPT` |

#### `scan-filter-conflict.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tìm kiếm | (ô nhập) | `SCAN_SEARCH` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh) | `SCAN_FILTER` |
| 4 | Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer] | — | `SCAN_VIEW` |
| 5 | Để sau | — | `LATER` |
| 6 | Thêm vào thư viện (2) | — | `SCAN_ADOPT` |

#### `scan-empty.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tìm kiếm | (ô nhập) | `SCAN_SEARCH` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh) | `SCAN_FILTER` |
| 4 | Phạm vi quét | — | `SCAN_SCOPE` |
| 5 | Để sau | — | `LATER` |
| 6 | Thêm vào thư viện (0) | (khóa ở trạng thái mẫu) | `SCAN_ADOPT` |

#### `scan-permission.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Quét lại | — | `SCAN_RETRY` |

#### `scan-partial.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tìm kiếm | (ô nhập) | `SCAN_SEARCH` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh) | `SCAN_FILTER` |
| 4 | Chi tiết | — | `SCAN_PERMISSION` |
| 5 | Chọn Skill mới đang hiển thị | (đã chọn; checkbox) | `SCAN_ALL` |
| 6 | Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer] | — | `SCAN_VIEW` |
| 7 | Chọn Frontend Design | (đã chọn; checkbox) | `SCAN_SELECT` |
| 8 | Frontend Design Claude Code · 1 vị trí [Xem Frontend Design] | — | `SCAN_VIEW` |
| 9 | Chọn Research Notes | (đã chọn; checkbox) | `SCAN_SELECT` |
| 10 | Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes] | — | `SCAN_VIEW` |
| 11 | Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer] | — | `SCAN_VIEW` |
| 12 | Skill Creator Claude Code · 1 vị trí [Xem Skill Creator] | — | `SCAN_VIEW` |
| 13 | System Tools Codex · 1 vị trí [Xem System Tools] | — | `SCAN_VIEW` |
| 14 | Linked Skill Claude Code · 1 vị trí [Xem Linked Skill] | — | `SCAN_VIEW` |
| 15 | Broken Skill Claude Code · 1 vị trí [Xem Broken Skill] | — | `SCAN_VIEW` |
| 16 | Private Workflow Claude Code · 1 vị trí [Xem Private Workflow] | — | `SCAN_VIEW` |
| 17 | Để sau | — | `LATER` |
| 18 | Thêm vào thư viện (2) | — | `SCAN_ADOPT` |

#### `scan-detail.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem SKILL.md | — | `SCAN_MD` |
| 3 | Quay lại | — | `BACK` |
| 4 | Thêm vào thư viện | — | `SCAN_ADOPT` |

#### `scan-readonly.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem SKILL.md | — | `SCAN_MD` |
| 3 | Quay lại | — | `BACK` |

#### `scan-system.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem SKILL.md | — | `SCAN_MD` |
| 3 | Quay lại | — | `BACK` |

#### `scan-symlink.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem SKILL.md | — | `SCAN_MD` |
| 3 | Quay lại | — | `BACK` |

#### `scan-invalid.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem SKILL.md | — | `SCAN_MD` |
| 3 | Quay lại | — | `BACK` |

#### `scan-sensitive.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Xem SKILL.md | — | `SCAN_MD` |
| 3 | Quay lại | — | `BACK` |

#### `scan-compare.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Thêm bản riêng | — | `SCAN_COPY` |

#### `scan-imported.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Tìm kiếm Skill | (ô nhập) | `LIB_SEARCH` |
| 2 | Bộ lọc | — | `LIB_FILTER` |
| 3 | Nhập | — | `IMPORT_OPEN` |
| 4 | Chọn tất cả | (chưa chọn; checkbox) | `LIB_ALL` |
| 5 | Chọn Code Reviewer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 6 | Code Reviewer Kiểm tra chất lượng và lỗi mã nguồn. [Chi tiết Code Reviewer] | — | `LIB_DETAIL` |
| 7 | Cài đặt [Cài đặt Code Reviewer] | — | `INSTALL_OPEN` |
| 8 | Thao tác Code Reviewer | — | `LIB_MENU` |
| 9 | Chọn Content Creator | (chưa chọn; checkbox) | `LIB_SELECT` |
| 10 | Content Creator Phân tích nội dung và lên ý tưởng. [Chi tiết Content Creator] | — | `LIB_DETAIL` |
| 11 | 3 Agent [Cài đặt Content Creator] | — | `INSTALL_OPEN` |
| 12 | Thao tác Content Creator | — | `LIB_MENU` |
| 13 | Chọn Image Prompt | (chưa chọn; checkbox) | `LIB_SELECT` |
| 14 | Image Prompt Xây dựng prompt tạo hình ảnh. [Chi tiết Image Prompt] | — | `LIB_DETAIL` |
| 15 | Cài đặt [Cài đặt Image Prompt] | — | `INSTALL_OPEN` |
| 16 | Thao tác Image Prompt | — | `LIB_MENU` |
| 17 | Chọn Prompt Engineer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 18 | Prompt Engineer Xây dựng và tối ưu prompt AI. [Chi tiết Prompt Engineer] | — | `LIB_DETAIL` |
| 19 | 3 Agent [Cài đặt Prompt Engineer] | — | `INSTALL_OPEN` |
| 20 | Thao tác Prompt Engineer | — | `LIB_MENU` |
| 21 | Chọn Research Assistant | (chưa chọn; checkbox) | `LIB_SELECT` |
| 22 | Research Assistant Nghiên cứu và tổng hợp thông tin. [Chi tiết Research Assistant] | — | `LIB_DETAIL` |
| 23 | Cài đặt [Cài đặt Research Assistant] | — | `INSTALL_OPEN` |
| 24 | Thao tác Research Assistant | — | `LIB_MENU` |
| 25 | Chọn Research Notes | (chưa chọn; checkbox) | `LIB_SELECT` |
| 26 | Research Notes Tổng hợp tài liệu và ghi chú. [Chi tiết Research Notes] | — | `LIB_DETAIL` |
| 27 | 2 Agent [Cài đặt Research Notes] | — | `INSTALL_OPEN` |
| 28 | Thao tác Research Notes | — | `LIB_MENU` |
| 29 | Chọn Script Writer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 30 | Script Writer Viết kịch bản video chuyên nghiệp. [Chi tiết Script Writer] | — | `LIB_DETAIL` |
| 31 | 1 Agent [Cài đặt Script Writer] | — | `INSTALL_OPEN` |
| 32 | Thao tác Script Writer | — | `LIB_MENU` |
| 33 | Chọn Thumbnail Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 34 | Thumbnail Designer Thiết kế concept thumbnail. [Chi tiết Thumbnail Designer] | — | `LIB_DETAIL` |
| 35 | Cài đặt [Cài đặt Thumbnail Designer] | — | `INSTALL_OPEN` |
| 36 | Thao tác Thumbnail Designer | — | `LIB_MENU` |
| 37 | Chọn UI Designer | (chưa chọn; checkbox) | `LIB_SELECT` |
| 38 | UI Designer Thiết kế giao diện và design system. [Chi tiết UI Designer] | — | `LIB_DETAIL` |
| 39 | 1 Agent [Cài đặt UI Designer] | — | `INSTALL_OPEN` |
| 40 | Thao tác UI Designer | — | `LIB_MENU` |

#### `scan-agent.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Quay lại Agents | — | `AGENT_BACK` |
| 2 | Cấu hình | — | `AGENT_CONFIG` |
| 3 | Quét Skill | — | `SCAN_START` |
| 4 | Phạm vi quét | — | `SCAN_SCOPE` |
| 5 | Chi tiết | — | `LIB_DETAIL` |
| 6 | Chi tiết (lượt 2) | — | `LIB_DETAIL` |
| 7 | Chi tiết (lượt 3) | — | `LIB_DETAIL` |
| 8 | Chi tiết (lượt 4) | — | `LIB_DETAIL` |
| 9 | Gỡ cài đặt | — | `UNINSTALL_OPEN` |
| 10 | Gỡ cài đặt (lượt 2) | — | `UNINSTALL_OPEN` |
| 11 | Gỡ cài đặt (lượt 3) | — | `UNINSTALL_OPEN` |
| 12 | Gỡ cài đặt (lượt 4) | — | `UNINSTALL_OPEN` |
| 13 | Gỡ cài đặt (lượt 5) | — | `UNINSTALL_OPEN` |
| 14 | Xử lý | — | `UPDATE_OPEN` |
| 15 | Xem [Xem Code Reviewer] | — | `SCAN_VIEW` |
| 16 | Xem [Xem System Tools] | — | `SCAN_VIEW` |

#### `scan-roots.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Bỏ thư mục ~/Projects/demo | — | `ROOT_REMOVE_OPEN` |
| 3 | Thêm thư mục | — | `ROOT_ADD_OPEN` |
| 4 | Xong | — | `DONE` |

#### `scan-add-root.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Đường dẫn | (ô nhập) | `ROOT_FIELD` |
| 3 | Agent | (chọn: Claude Code, Codex, OpenCode, Gemini CLI) | `ROOT_FIELD` |
| 4 | Phạm vi | (chọn: Project, Global) | `ROOT_FIELD` |
| 5 | Quay lại | — | `BACK` |
| 6 | Thêm | — | `ROOT_ADD` |

#### `scan-root-error.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Đường dẫn | (ô nhập) | `ROOT_FIELD` |
| 3 | Agent | (chọn: Claude Code, Codex, OpenCode, Gemini CLI) | `ROOT_FIELD` |
| 4 | Phạm vi | (chọn: Project, Global) | `ROOT_FIELD` |
| 5 | Quay lại | — | `BACK` |
| 6 | Thêm | — | `ROOT_ADD` |

#### `scan-remove-root.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Bỏ theo dõi | — | `ROOT_REMOVE` |

#### `scan-external-changes.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Xem kết quả | — | `SCAN_RESULTS` |

#### `scan-external-missing.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Xem kết quả | — | `SCAN_RESULTS` |

#### `scan-external-unknown.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Tìm kiếm | (ô nhập) | `SCAN_SEARCH` |
| 3 | Trạng thái | (chọn: Tất cả, Chưa quản lý, Đã liên kết, Khác nội dung, Chỉ đọc, Không hợp lệ, Cần xem xét, Không còn thấy, Chưa xác minh) | `SCAN_FILTER` |
| 4 | Chọn Skill mới đang hiển thị | (đã chọn; checkbox) | `SCAN_ALL` |
| 5 | Prompt Engineer Codex · OpenCode · 1 vị trí [Xem Prompt Engineer] | — | `SCAN_VIEW` |
| 6 | Chọn Frontend Design | (đã chọn; checkbox) | `SCAN_SELECT` |
| 7 | Frontend Design Claude Code · 1 vị trí [Xem Frontend Design] | — | `SCAN_VIEW` |
| 8 | Chọn Research Notes | (đã chọn; checkbox) | `SCAN_SELECT` |
| 9 | Research Notes Codex · OpenCode · 2 vị trí [Xem Research Notes] | — | `SCAN_VIEW` |
| 10 | Code Reviewer Codex · OpenCode · 1 vị trí [Xem Code Reviewer] | — | `SCAN_VIEW` |
| 11 | Skill Creator Claude Code · 1 vị trí [Xem Skill Creator] | — | `SCAN_VIEW` |
| 12 | System Tools Codex · 1 vị trí [Xem System Tools] | — | `SCAN_VIEW` |
| 13 | Linked Skill Claude Code · 1 vị trí [Xem Linked Skill] | — | `SCAN_VIEW` |
| 14 | Broken Skill Claude Code · 1 vị trí [Xem Broken Skill] | — | `SCAN_VIEW` |
| 15 | Private Workflow Claude Code · 1 vị trí [Xem Private Workflow] | — | `SCAN_VIEW` |
| 16 | Để sau | — | `LATER` |
| 17 | Thêm vào thư viện (2) | — | `SCAN_ADOPT` |

#### `scan-install-review.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Áp dụng | — | `INSTALL_APPLY` |

#### `scan-install-shared.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Hủy | — | `CANCEL` |
| 3 | Gỡ bản cài mẫu | — | `UNINSTALL_COMMIT` |

#### `scan-marketplace-existing.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Để sau | — | `LATER` |
| 3 | Xem Skill trên máy | — | `MP_ON_MACHINE` |

#### `scan-cloud-review.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Cài đặt hàng loạt | — | `CLOUD_COMMIT` |

#### `scan-settings.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đăng nhập | — | `LOGIN_OPEN` |
| 2 | Theo dõi thư mục | (đã chọn; checkbox) | `WATCH` |
| 3 | Quản lý | — | `ROOTS_OPEN` |
| 4 | Thay đổi | — | `SET_STORAGE` |
| 5 | Thay đổi (lượt 2) | — | `SET_LANGUAGE` |
| 6 | Sao lưu | — | `BACKUP_OPEN` |
| 7 | Khôi phục | — | `RESTORE_OPEN` |
| 8 | Mở | — | `TRASH_OPEN` |
| 9 | Xem | — | `LOG_OPEN` |

#### `install-destination-conflict.svg`

| STT | Điều khiển hiển thị / accessible name | Trạng thái mẫu (nếu có) | Hợp đồng B1 |
|---:|---|---|---|
| 1 | Đóng hộp thoại | — | `CLOSE` |
| 2 | Quay lại | — | `BACK` |
| 3 | Áp dụng | (khóa ở trạng thái mẫu) | `INSTALL_APPLY` |

### B3. Điều khiển dùng chung và có điều kiện (không cộng vào 1.385 lượt mẫu)

| Ngữ cảnh | Điều khiển | Hợp đồng B1 hoặc mục đặc tả |
|---|---|---|
| Mọi trang | Thu gọn/mở sidebar | SIDEBAR |
| Mọi trang | Thư viện / Marketplace / AI Agents / Cài đặt | NAV |
| Sidebar | Nhóm Skill theo UUID | GROUP_VIEW |
| Sidebar | Thêm nhóm | GROUP_ADD |
| Sidebar | Quản lý nhóm | GROUP_EDIT |
| Sidebar | Đăng nhập | LOGIN_OPEN |
| Sidebar | Tài khoản đã đăng nhập | ACCOUNT_OPEN |
| Thông báo | Đóng toast | TOAST |
| Marketplace | Hiển thị thêm | MP_SHOW_MORE |
| Marketplace | Bộ lọc đang dùng | MP_FILTER |
| Marketplace | Chip danh mục / trạng thái / sort × | MP_CHIP |
| Marketplace | Có trên máy / Đã tải / Cập nhật / Trong thùng rác / Bị chặn | MP_ACTION |
| Marketplace | Khôi phục Skill | MP_TRASH |
| Marketplace | Mở thư viện | MP_OPEN_LIBRARY |
| mp-update-conflict | Tôi đã xem xét nguồn mới | MP_UPDATE_CHECK |
| mp-review | Xem thông tin nguồn | MP_SOURCE |
| install-single/manage | Gỡ cài đặt | UNINSTALL_OPEN |
| uninstall | Quản lý vị trí [physical key] | UNINSTALL_OPEN |
| scan-detail | Mở thư viện | LIB_DETAIL |
| scan-results | Chọn Skill mới đang hiển thị | SCAN_ALL |
| scan-results | Để sau | LATER |
| AI Agents | Xem kết quả | SCAN_RESULTS |
| sync-data | Bản sao xung đột (N) | SYNC_BACKUPS |
| sync-data / account | Tiếp tục đồng bộ | SYNC_RESUME_OPEN |
| sync-conflict-delete | Giữ trạng thái xóa trên máy | SYNC_CHOICE |
| sync-conflict-delete | Giữ trạng thái xóa trên Drive | SYNC_CHOICE |
| sync-restore-select | Chọn tất cả Skill | CLOUD_SKILL_SELECT |
| import-source | Kéo thả file/thư mục | IMPORT_PICK |
| editor / điều hướng | Escape / quay lại | EDITOR_BACK |
| Modal | Escape / X | CLOSE |
| Modal progress | Hủy / X nếu cho phép | CANCEL |
| Trang tìm kiếm | Cmd/Ctrl+K | LIB_SEARCH / MP_SEARCH |
| Popup | Tab/Shift+Tab / Enter | 2.2 (focus trap; Enter kích hoạt đúng control focus, không tự xác nhận destructive) |
| Tệp | Tên file động theo manifest | LIB_FILE / MP_FILE |

### B4. Kiểm tra truy vết

- Số màn có ít nhất một mapping: 175.
- Số lượt mapping: 1385.
- Số mã hành vi thực sự được tham chiếu trong 175 màn: 186; các mã còn lại dành cho điều khiển động và toàn cục.
- Không có lượt điều khiển không gán mã; không có mã không tồn tại trong B1. Các rule ID là định danh tài liệu, không phải tên hàm production.
- Việc kiểm kê khớp ID/nhãn là kiểm tra cấu trúc đặc tả; chưa kiểm thử native, mạng hoặc logic backend. Điều khiển động phụ thuộc dữ liệu cần test khi triển khai.

---

<a id="phan-iv"></a>

## Phần IV — Skill Manager V9 — Báo cáo hoàn thiện 2.1 (14/12/2026)

**Phạm vi:** hoàn thiện tài liệu nghiệp vụ và hợp đồng UI. UI Kit V9 gốc không thay đổi. Không phát triển backend, không viết ứng dụng production, không gọi API bằng tài khoản người dùng. Bản 2.1 thay thế đặc tả 2.0 và các bản cũ; không phải UI V10.

### Cách sử dụng

1. `Phần I — Đặc tả chức năng và logic`: đặc tả chuẩn, từ mục tiêu đến validation, data model, các module, bảng quyết định và 120 tiêu chí nghiệm thu. Mục 16–22 cụ thể hóa chính sách và ngưỡng, ưu tiên áp dụng khi phần tổng quát chưa chi tiết.
2. `Phần II — Phụ lục A`: Phụ lục A, kiểm kê 175 màn V9 và 1.385 lượt điều khiển mẫu.
3. `Phần III — Phụ lục B`: Phụ lục B, 195 hợp đồng hành vi (186 được tham chiếu trực tiếp ở 175 màn, còn lại cho điều khiển động/toàn cục); mỗi lượt có mapping tới rule.
4. `Phần IV — Báo cáo hoàn thiện và kiểm tra` (file này): đối chiếu 14 nhóm vấn đề, các quyết định đề xuất, kết quả kiểm tra tài liệu.

Không sử dụng bản cũ để ghi đè quy tắc 2.1. Thiết kế hình ảnh dựa trên SVG V9, hành vi thật dựa trên đặc tả 2.1. Phần fixture không phải nghiệp vụ thật.

### Đối chiếu 14 nhóm vấn đề từ lần rà soát

| # | Vấn đề | Đã bổ sung ở đâu | Điều kiện nghiệm thu liên quan |
|---:|---|---|---|
| 1 | Chưa chi tiết từng nút | Phụ lục B, 195 hợp đồng và mapping 1.385 lượt; 2.2,16.4 | AC14, AC78–80, AC100; kiểm tra từng rule B1 |
| 2 | Agent Registry | 16.2, nguồn 21 | AC69–73 |
| 3 | Nhiều trạng thái/vị trí | 16.3, count và status độc lập | AC02,06,74,75 |
| 4 | Nhiều UUID cùng hash | 16.3,7.2, owner deterministic | AC21–24,75–77 |
| 5 | Quyền Skill bên ngoài | 16.3,6.4,7.5 | AC07,16,17,77 |
| 6 | Marketplace giao nhau | 16.5,8.3, source/risk/cache | AC34–39,81–84 |
| 7 | Hai máy sửa metadata | 17.2, field merge/conflict ID | AC85–90 |
| 8 | Xóa Cloud, máy cũ | 17.3, epoch/reset marker | AC93–95 |
| 9 | Đổi tài khoản | 17.1, namespace/consent/token | AC41,91–92 |
| 10 | Agent custom khi restore | 17.5,10.2 | AC96 |
| 11 | Giới hạn file/gói | 16.1, validation/disk | AC61–68 |
| 12 | Retention, orphan | 17.4, trash/backup/GC | AC97 |
| 13 | Tác vụ đồng thời | 18, lock/plan/revalidation/retry | AC25–28,98–99 |
| 14 | Hiệu năng M1 | 19, fixture/metric/target | AC100 |

### Quyết định thiết kế đề xuất, không phải yêu cầu đã đo

- Gói portable ≤100 MiB, 5.000 tệp, 32 tầng; giới hạn batch, preview, staging và name ở 16.1. Các ngưỡng nhằm giữ app nhẹ, có lý do rõ khi vượt; cần xác nhận thực tế trước release.
- Trash giữ đến xóa hẳn; backup tự động tối thiểu 30 ngày và 3 bản gần nhất, manual backup không tự xóa; tombstone không tự hết hạn khi thiết bị cũ còn có thể kết nối.
- Đồng bộ metadata: merge từng field, cùng field xung đột ưu tiên L tại máy giải quyết và bảo toàn R bằng bản sao phục hồi được; nội dung file xung đột thì dùng popup, không overwrite. Cloud reset giữ marker tối thiểu.
- Standard Tier, không tự bật billing; hạn mức thay đổi theo chính sách. Không thêm backend server hay app bổ sung.
- Custom Agent không tự match theo tên; nếu không có logical mapping đã xác nhận, bỏ qua trong restore và cài thủ công bằng UI hiện có.
- Hiệu năng M1 là mục tiêu định lượng đề xuất, không phải benchmark đã chạy.

### Đối chiếu 8 điểm rà soát bổ sung của bản hợp nhất 2.0

| # | Vấn đề | Quy tắc chuẩn đã sửa trực tiếp | Nghiệm thu |
|---:|---|---|---|
| 1 | UPDATE_CHOICE nhầm library và bản cài | §7.4,22.2; UPDATE_CHOICE, UPDATE_APPLY | AC107–108 |
| 2 | Editor mất khả năng lưu draft khi xung đột | §4.3,16.4,22.1; EDITOR_SAVE, IMPORT_CHOICE/COMMIT, CLOSE/CANCEL/DONE | AC101–105 |
| 3 | Cài đặt trộn với cập nhật | §7.1–7.3,10.2,22.2; INSTALL_APPLY, CLOUD_COMMIT | AC106–107 |
| 4 | Liên kết tự động và quyền mutation | §6.4,16.3,22.2; SCAN_ADOPT/COPY, UNINSTALL_SELECT/COMMIT | AC109–111 |
| 5 | Trash/purge vẫn có bản cài | §5.3,17.4,22.3; PURGE_COMMIT, UNINSTALL_* | AC112–114 |
| 6 | Bản sao local/Cloud không rõ phạm vi | §9.4,17.4,22.4; SYNC_BACKUPS/RESTORE | AC115–117 |
| 7 | Đổi tài khoản nhầm namespace | §9.2,17.1,22.5; SYNC_INIT_*, SYNC_RUN/RETRY/RESUME/REAUTH | AC118–119 |
| 8 | P95 ít mẫu | §19: n tối thiểu, phương pháp percentile và timeout | AC120 |

Quyết định chi tiết bổ sung của 2.1: sử dụng import-conflict ở ngữ cảnh editor (khóa replace); lưu draft recovery local; xác nhận thao tác một lần tại popup hiện có cho vị trí unmanaged đủ điều kiện; không thay file cũ trong luồng cài mới/restore; tách backup account/epoch; first setup lại khi đổi workspace binding; mục tiêu benchmark 30 cold + 30 warm, ≥50 thao tác cần P95. Các quyết định này chưa được kiểm chứng bằng runtime; UI V9 gốc giữ nguyên. Không thêm mã màn hình hoặc nút. Nguồn công nghệ §21 kế thừa lần đối chiếu trước, không tuyên bố đã kiểm tra lại chính sách bên ngoài trong lần sửa tài liệu này.

### Kiểm tra cấu trúc và đối chiếu bản 2.1

| Kiểm tra | Kết quả |
|---|---|
| ZIP UI Kit V9, CRC | Đạt |
| SVG riêng và SVG trong UI Kit | 176/176 nội dung byte khớp |
| Prototype HTML riêng và trong ZIP | Khớp byte |
| ID màn A, B và SVG thực trong ZIP | 175/175, không trùng/thiếu |
| Mapping điều khiển | 1.385/1.385 lượt kiểm kê có mã rule hợp lệ |
| Danh mục hợp đồng | 195 mã duy nhất; 186 mã được dùng trực tiếp trong mẫu, 9 mã cho điều khiển động/toàn cục |
| Tiêu chí nghiệm thu | AC01–AC120, 120 ID không trùng |
| Đối chiếu chính sách bên ngoài | 10 nguồn chính thức, danh sách tại mục 21 |
| UI V9 | Không chỉnh sửa |
| Backend/API/production | Không triển khai, không kiểm thử thực tế |

SHA-256 của UI Kit V9 nguồn: `6c77dcd76c10c0063bdb6a3b043e1776901f7cd33c30334fda3593a4dff00dc7`.

Kiểm tra mapping dùng kiểm kê DOM từ các bản trước và xác minh lại ID/ZIP nguồn trong lần 2.1, không phải chạy lại 1.385 click hoặc 1.225 bố cục trong phiên bản tài liệu này. Số lượt bao gồm điều khiển lặp và 3 input picker nội bộ; không đồng nghĩa 1.385 chức năng độc lập. Mã rule có logic, guard và xử lý lỗi; việc gán rule đã được kiểm tra cấu trúc, không bảo đảm tự động mọi ngữ nghĩa runtime. 16 GAP cũ và 6 GAP bổ sung là yêu cầu tích hợp về sau. Không sửa UI trong lần này.

**Điều kiện chốt:** bản 2.1 giải quyết 8 điểm đã nhận diện trong lần rà soát 2.0. Các chính sách chi tiết tại §22 là quyết định đề xuất nhằm giữ nguyên UI và tránh suy diễn khi phát triển; chưa phải hành vi native đã được nghiệm thu. Không khẳng định tuyệt đối không còn lỗi. Không có điểm số hiệu năng production giả lập.

### Bổ sung nghiệm thu sau kiểm tra Antigravity — 16/12/2026

- Symlink được hiển thị và bảo vệ, kể cả khi đích ngoài root. Phân biệt đường entry, đích và vị trí vật lý. Nội dung chỉ lấy từ nguồn trực tiếp đã quét/xác minh trong root được cấp quyền của cùng run; không inspect gói qua symlink. Ngoài phạm vi/chưa xác minh: metadata-only, không preview nội dung, không nhập/cập nhật/gỡ.
- Cache nguồn quét phiên bản 2 lưu ràng buộc entry/root/Agent. Kiểm tra lại nguồn và quyền trước khi trả DTO. Cache không phiên bản không cấp quyền đọc/tiếp quản; v1 chỉ giữ nguồn trực tiếp còn xác minh được, symlink yêu cầu quét lại. Không tự nâng cấp cache thiếu chứng cứ thành bằng chứng hợp lệ.
- `allow_sensitive` chỉ giữ tương thích cấu trúc request, không cho phép vượt chặn. Giá trị true bị từ chối từng item; hướng dẫn xử lý nguồn rồi quét lại. Không nhập hoặc sync nội dung nhạy cảm.
- Tiếp quản từ scan cũ phải xác minh Skill đích còn active và hash phù hợp ngay trước và trong transaction. Giữ metadata tùy chỉnh; Skill trong Trash/purged không được sửa hoặc tái chèn FTS bởi thao tác này.
- Tên bản nháp do app tạo phải normalize NFC và nằm trong giới hạn 256 ký tự kể cả hậu tố; không cắt tên gốc của người dùng hoặc bỏ draft trước khi commit thành công.
- Thêm root theo capability Agent; Global-only không được chọn Project và backend không tạo project khi request đó bị từ chối. Kết quả rỗng không được báo thêm thành công.
- Xóa Custom Agent chỉ dọn hồ sơ vật lý unmanaged/protected mồ côi thuộc phạm vi bị xóa; giữ vị trí chung, owner thư viện, file Agent và quyền quản lý đã xác lập của vị trí còn dùng.

Bằng chứng và giới hạn thực thi: `docs/review-completion.md`. Công cụ bảo trì offline và điều kiện phục hồi dữ liệu cũ: `docs/data-repair.md`.
