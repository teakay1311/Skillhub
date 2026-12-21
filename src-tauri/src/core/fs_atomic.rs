use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use crate::core::error::{AppError, AppResult};
use crate::core::models::DISK_HEADROOM_BYTES;

/// Ask the OS for effective read/traverse access, including owner precedence and ACLs.
/// The directory descriptors prevent following a swapped SKILL.md or package symlink.
pub(crate) fn readable_skill_source(root: &Path, entry: &Path, key: &str) -> bool {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::fs::OpenOptionsExt;
    let check = || -> std::io::Result<bool> {
        if entry.parent() != Some(root) || root.canonicalize()? != root || entry.canonicalize()? != entry {
            return Ok(false);
        }
        let root_fd = fs::OpenOptions::new().read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC).open(root)?;
        let open_at = |dir: &fs::File, name: &std::ffi::OsStr, directory: bool| -> std::io::Result<fs::File> {
            let name = CString::new(name.as_bytes())?;
            let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK
                | if directory { libc::O_DIRECTORY } else { 0 };
            // SAFETY: valid directory fd and NUL-terminated name; ownership is transferred once.
            let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags) };
            if fd < 0 { return Err(std::io::Error::last_os_error()); }
            Ok(unsafe { fs::File::from_raw_fd(fd) })
        };
        let package = open_at(&root_fd, entry.file_name().ok_or(std::io::ErrorKind::InvalidInput)?, true)?;
        let md = open_at(&package, std::ffi::OsStr::new("SKILL.md"), false)?;
        let package_meta = package.metadata()?;
        let md_meta = md.metadata()?;
        let actual_package = fs::symlink_metadata(entry)?;
        let actual_md = fs::symlink_metadata(entry.join("SKILL.md"))?;
        Ok(md_meta.is_file() && actual_md.is_file() && actual_package.is_dir()
            && !actual_package.file_type().is_symlink()
            && (package_meta.dev(),package_meta.ino()) == (actual_package.dev(),actual_package.ino())
            && (md_meta.dev(),md_meta.ino()) == (actual_md.dev(),actual_md.ino())
            && root_fd.metadata()?.dev() == fs::symlink_metadata(root)?.dev()
            && root_fd.metadata()?.ino() == fs::symlink_metadata(root)?.ino()
            && entry.canonicalize()? == entry && physical_key_for(entry) == key)
    };
    check().unwrap_or(false)
}

/// Expands leading `~/` to the user's home directory and rejects NUL / traversal `..`
pub fn expand_user_path(raw: &str) -> AppResult<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("Đường dẫn không được để trống."));
    }
    if trimmed.bytes().any(|b| b < 0x20) {
        return Err(AppError::validation("Đường dẫn chứa ký tự điều khiển không hợp lệ."));
    }
    let normalized = trimmed.replace('\\', "/");
    let path = if normalized == "~" {
        dirs::home_dir().ok_or_else(|| AppError::internal("Không xác định được thư mục người dùng."))?
    } else if let Some(rest) = normalized.strip_prefix("~/") {
        let home = dirs::home_dir()
            .ok_or_else(|| AppError::internal("Không xác định được thư mục người dùng."))?;
        home.join(rest)
    } else if normalized.starts_with('/') {
        PathBuf::from(normalized)
    } else {
        return Err(AppError::validation(
            "Đường dẫn phải là đường dẫn tuyệt đối hoặc bắt đầu bằng ~/.",
        ));
    };

    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(AppError::validation("Đường dẫn không được chứa '..'."));
        }
    }
    Ok(path)
}

/// Canonicalizes an existing path, or canonicalizes the closest existing ancestor + remaining components.
pub fn canonicalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(path) {
        return c;
    }
    let mut cur = path.to_path_buf();
    let mut tail = Vec::new();
    while !cur.exists() {
        // Preserve unresolved ParentDir rather than stopping early or guessing through a future symlink.
        match cur.components().next_back() {
            Some(Component::Normal(name)) => tail.push(name.to_os_string()),
            Some(Component::ParentDir) => tail.push("..".into()),
            Some(Component::CurDir) => tail.push(".".into()),
            _ => break,
        }
        if !cur.pop() { break; }
    }
    let mut base = fs::canonicalize(&cur).unwrap_or(cur);
    for seg in tail.into_iter().rev() {
        base.push(seg);
    }
    base
}

/// Computes stable APFS physical identity `(st_dev, st_ino)` if path exists.
pub fn file_dev_ino(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    Some(format!("{}:{}", meta.dev(), meta.ino()))
}

/// Computes canonical physical_key for an installation path (case-insensitive / alias safe on APFS).
pub fn physical_key_for(path: &Path) -> String {
    let canon = canonicalize_best_effort(path);
    if let Some(di) = file_dev_ino(&canon) {
        format!("devino:{}|{}", di, canon.to_string_lossy())
    } else {
        format!("path:{}", canon.to_string_lossy())
    }
}

/// Returns true if `target` is strictly a symlink or resolves outside `authorized_root`.
pub fn is_symlink_or_escapes_root(target: &Path, authorized_root: &Path) -> bool {
    if let Ok(meta) = fs::symlink_metadata(target) {
        if meta.file_type().is_symlink() {
            return true;
        }
    }
    let canon_root = canonicalize_best_effort(authorized_root);
    let canon_target = canonicalize_best_effort(target);
    canon_target.components().any(|c| matches!(c, Component::ParentDir))
        || !canon_target.starts_with(&canon_root)
}

#[cfg(test)]
mod repair_path_tests {
    use super::*;
    #[test]
    fn repair_ag05_unresolved_parent_is_denied_without_changing_existing_symlink_semantics() {
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path().canonicalize().unwrap().join("authorized");fs::create_dir(&root).unwrap();
        let outside=dir.path().join("outside");fs::create_dir(&outside).unwrap();
        let unresolved=root.join("missing/../../outside/file");
        assert!(is_symlink_or_escapes_root(&unresolved,&root));
        assert!(canonicalize_best_effort(&unresolved).components().any(|c|matches!(c,Component::ParentDir)));
        let db=crate::core::db::Database::open(&dir.path().join("library")).unwrap();
        let conn=db.conn.lock().unwrap();
        let context=crate::services::source_registry::projection_context(&conn,&[]).unwrap();
        assert!(context.protects(&unresolved));
        assert!(crate::services::source_registry::protection_reason_with_context(&conn,&unresolved,&context.namespace).unwrap().is_some());
        assert!(!is_symlink_or_escapes_root(&root.join("new/file"),&root));
        std::os::unix::fs::symlink(&outside,root.join("alias")).unwrap();
        let path=root.join("alias/..");
        assert_eq!(canonicalize_best_effort(&path),fs::canonicalize(path).unwrap());
        assert!(is_symlink_or_escapes_root(&root.join("alias"),&root));
    }
}

/// Ensures at least `required_bytes + DISK_HEADROOM_BYTES` (256 MiB) are available on target volume (§16.1).
pub fn check_disk_headroom(target_dir: &Path, required_bytes: u64) -> AppResult<()> {
    let check_path = find_existing_ancestor(target_dir);
    let avail = fs2::available_space(&check_path).map_err(|e| {
        AppError::internal(format!("Không thể kiểm tra dung lượng ổ đĩa: {}", e))
    })?;
    let needed = required_bytes.saturating_add(DISK_HEADROOM_BYTES);
    if avail < needed {
        return Err(AppError::internal(format!(
            "Không đủ dung lượng trống (cần tối thiểu {} MiB bao gồm 256 MiB dự phòng, hiện còn {} MiB).",
            needed / (1024 * 1024),
            avail / (1024 * 1024)
        )));
    }
    Ok(())
}

fn find_existing_ancestor(path: &Path) -> PathBuf {
    let mut cur = path.to_path_buf();
    while !cur.exists() {
        if !cur.pop() {
            return PathBuf::from("/");
        }
    }
    cur
}

#[cfg(target_os = "macos")]
pub(crate) fn rename_exclusive(staging_dir: &Path, dest_dir: &Path) -> std::io::Result<()> {
    rename_exclusive_at(libc::AT_FDCWD, staging_dir, dest_dir)
}

#[cfg(target_os = "macos")]
pub(crate) fn rename_exclusive_at(
    dir: std::os::fd::RawFd,
    staging_dir: &Path,
    dest_dir: &Path,
) -> std::io::Result<()> {
    let src_c = CString::new(staging_dir.as_os_str().as_bytes())?;
    let dst_c = CString::new(dest_dir.as_os_str().as_bytes())?;
    let rc = unsafe {
        libc::renameatx_np(
            dir,
            src_c.as_ptr(),
            dir,
            dst_c.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    Err(std::io::Error::last_os_error())
}

/// Atomic no-replace publication on macOS APFS using `renameatx_np(..., RENAME_EXCL)` (AC25, AC26).
/// Fails atomically with Conflict if destination already exists — zero TOCTOU overwrite window!
#[cfg(target_os = "macos")]
pub fn atomic_publish_no_replace(staging_dir: &Path, dest_dir: &Path) -> AppResult<()> {
    let err = match rename_exclusive(staging_dir, dest_dir) {
        Ok(()) => return Ok(()),
        Err(err) => err,
    };
    if err.raw_os_error() == Some(libc::EEXIST) || err.kind() == std::io::ErrorKind::AlreadyExists {
        return Err(AppError::conflict(
            "DESTINATION_EXISTS",
            "Vị trí đã thay đổi / xung đột",
            "Vị trí đích vừa xuất hiện tệp/thư mục khác trước khi hoàn tất cài đặt. Không ghi đè.",
            None,
        ));
    }
    Err(err.into())
}

#[cfg(not(target_os = "macos"))]
pub fn atomic_publish_no_replace(staging_dir: &Path, dest_dir: &Path) -> AppResult<()> {
    if dest_dir.exists() {
        return Err(AppError::conflict(
            "DESTINATION_EXISTS",
            "Vị trí đã thay đổi / xung đột",
            "Vị trí đích đã tồn tại.",
            None,
        ));
    }
    fs::rename(staging_dir, dest_dir)?;
    Ok(())
}

/// Atomic directory swap on macOS APFS using `renameatx_np(..., RENAME_SWAP)` for verified `UPDATE_APPLY` (AC27, AC107).
/// Caller retains the old directory until the database commit succeeds.
#[cfg(target_os = "macos")]
pub fn atomic_swap_directories(staging_dir: &Path, dest_dir: &Path) -> AppResult<()> {
    let src_c = CString::new(staging_dir.as_os_str().as_bytes())
        .map_err(|_| AppError::validation("Đường dẫn staging chứa byte NUL."))?;
    let dst_c = CString::new(dest_dir.as_os_str().as_bytes())
        .map_err(|_| AppError::validation("Đường dẫn đích chứa byte NUL."))?;

    let rc = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            src_c.as_ptr(),
            libc::AT_FDCWD,
            dst_c.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    Err(std::io::Error::last_os_error().into())
}

#[cfg(not(target_os = "macos"))]
pub fn atomic_swap_directories(staging_dir: &Path, dest_dir: &Path) -> AppResult<()> {
    let tmp_old = dest_dir.with_extension("old-swap");
    fs::rename(dest_dir, &tmp_old)?;
    if let Err(e) = fs::rename(staging_dir, dest_dir) {
        let _ = fs::rename(&tmp_old, dest_dir);
        return Err(e.into());
    }
    fs::rename(&tmp_old, staging_dir)?;
    Ok(())
}

/// Copies a directory tree safely without following symlinks and enforcing depth/file/byte limits.
pub fn copy_dir_safe(
    src_root: &Path,
    dst_root: &Path,
    max_bytes: u64,
    max_files: usize,
    max_depth: usize,
) -> AppResult<(u64, usize)> {
    fs::create_dir_all(dst_root)?;
    let mut total_bytes: u64 = 0;
    let mut file_count: usize = 0;

    for entry in walkdir::WalkDir::new(src_root)
        .follow_links(false)
        .max_depth(max_depth + 1)
    {
        let entry = entry.map_err(|e| AppError::internal(format!("Lỗi đọc thư mục: {}", e)))?;
        if entry.depth() > max_depth {
            return Err(AppError::validation("Vượt giới hạn độ sâu thư mục."));
        }
        let rel = entry
            .path()
            .strip_prefix(src_root)
            .map_err(|_| AppError::internal("Lỗi tính đường dẫn tương đối."))?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        if entry.file_type().is_symlink() {
            return Err(AppError::security_blocked(
                "Gói chứa liên kết không được phép",
                format!("Không cho phép symlink bên trong gói: {}", rel.display()),
            ));
        }
        let target = dst_root.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            file_count += 1;
            if file_count > max_files {
                return Err(AppError::security_blocked(
                    "Vượt giới hạn số tệp",
                    format!("Gói vượt quá giới hạn {} tệp.", max_files),
                ));
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            total_bytes = total_bytes.saturating_add(size);
            if total_bytes > max_bytes {
                return Err(AppError::security_blocked(
                    "Vượt giới hạn kích thước gói",
                    format!(
                        "Gói vượt quá giới hạn {} MiB.",
                        max_bytes / (1024 * 1024)
                    ),
                ));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok((total_bytes, file_count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_atomic_publish_no_replace_and_swap_ac25_ac107() {
        let tmp = TempDir::new().unwrap();
        let stage1 = tmp.path().join("stage1");
        let dest = tmp.path().join("dest-skill");
        fs::create_dir_all(&stage1).unwrap();
        fs::write(stage1.join("SKILL.md"), "v1").unwrap();

        atomic_publish_no_replace(&stage1, &dest).expect("first publish succeeds");
        assert_eq!(fs::read_to_string(dest.join("SKILL.md")).unwrap(), "v1");

        // Second no-replace to occupied dest MUST fail atomically without overwriting
        let stage2 = tmp.path().join("stage2");
        fs::create_dir_all(&stage2).unwrap();
        fs::write(stage2.join("SKILL.md"), "v2").unwrap();
        let err = atomic_publish_no_replace(&stage2, &dest).unwrap_err();
        assert_eq!(err.code, "DESTINATION_EXISTS");
        assert_eq!(fs::read_to_string(dest.join("SKILL.md")).unwrap(), "v1");

        // Atomic swap replaces cleanly
        atomic_swap_directories(&stage2, &dest).expect("atomic swap succeeds");
        assert_eq!(fs::read_to_string(dest.join("SKILL.md")).unwrap(), "v2");
        assert_eq!(fs::read_to_string(stage2.join("SKILL.md")).unwrap(), "v1");
    }
}
