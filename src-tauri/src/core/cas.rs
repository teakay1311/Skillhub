use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use crate::core::error::{AppError, AppResult};
use crate::core::fs_atomic::{atomic_publish_no_replace, check_disk_headroom, copy_dir_safe};
use crate::core::models::{
    FilePreviewDto, FileTreeEntryDto, PackageManifest, PackageManifestEntry, MAX_PACKAGE_BYTES,
    MAX_PACKAGE_DEPTH, MAX_PACKAGE_FILES, MAX_PREVIEW_BYTES,
};
use crate::core::validation::{parse_and_validate_skill_md, redact_secrets, scan_for_secrets, ParsedSkillMd};

#[derive(Debug, Clone)]
pub struct InspectedPackage {
    pub package_hash: String,
    pub total_bytes: u64,
    pub file_count: usize,
    pub manifest: PackageManifest,
    pub skill_md_text: String,
    pub parsed: Option<ParsedSkillMd>,
    pub validation_error: Option<String>,
    pub safety_reasons: Vec<String>,
}

#[cfg(test)]
thread_local! { static INSPECTION_PATHS: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) }; }

#[cfg(test)]
pub(crate) fn take_inspection_paths() -> Vec<std::path::PathBuf> {
    INSPECTION_PATHS.with(|paths| std::mem::take(&mut *paths.borrow_mut()))
}

/// Computes the deterministic §16.1 package SHA-256 over a directory tree:
/// - Versioned length-framed manifest of sorted UTF-8 relative paths, entry type, size, per-file SHA-256, executable bit
/// - Excludes mtime, UUID, display_name; preserves exact line endings
/// - Enforces MAX_PACKAGE_BYTES (100 MiB), MAX_PACKAGE_FILES (5,000), MAX_PACKAGE_DEPTH (32)
/// - Runs local static secret scanner on every file (AC08)
pub fn inspect_package_dir(root_dir: &Path, require_folder_matches_slug: bool) -> AppResult<InspectedPackage> {
    #[cfg(test)]
    INSPECTION_PATHS.with(|paths| paths.borrow_mut().push(root_dir.to_path_buf()));
    if !root_dir.is_dir() {
        return Err(AppError::validation("Đường dẫn gói Skill phải là thư mục hợp lệ."));
    }

    let mut entries: Vec<PackageManifestEntry> = Vec::new();
    let mut total_bytes: u64 = 0;
    let mut safety_reasons: Vec<String> = Vec::new();
    let mut skill_md_bytes: Option<Vec<u8>> = None;

    for item in WalkDir::new(root_dir)
        .follow_links(false)
        .max_depth(MAX_PACKAGE_DEPTH + 1)
    {
        let item = item.map_err(|e| AppError::internal(format!("Lỗi duyệt tệp gói: {}", e)))?;
        if item.depth() > MAX_PACKAGE_DEPTH {
            return Err(AppError::validation("Gói vượt quá giới hạn 32 tầng."));
        }
        let rel = item
            .path()
            .strip_prefix(root_dir)
            .map_err(|_| AppError::internal("Lỗi chuẩn hóa đường dẫn tương đối."))?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        // Skip macOS Finder metadata files
        if rel.file_name().and_then(|n| n.to_str()) == Some(".DS_Store") {
            continue;
        }
        if item.file_type().is_symlink() {
            return Err(AppError::security_blocked(
                "Gói chứa symlink không hợp lệ",
                format!("Phát hiện symlink bên trong gói: {}", rel.display()),
            ));
        }
        if !item.file_type().is_file() {
            continue;
        }

        if entries.len() >= MAX_PACKAGE_FILES {
            return Err(AppError::security_blocked(
                "Vượt giới hạn số tệp",
                format!("Gói Skill vượt quá giới hạn {} tệp.", MAX_PACKAGE_FILES),
            ));
        }

        let rel_str = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");

        let meta = item.metadata()?;
        let size = meta.len();
        total_bytes = total_bytes.saturating_add(size);
        if total_bytes > MAX_PACKAGE_BYTES {
            return Err(AppError::security_blocked(
                "Vượt giới hạn kích thước gói",
                "Gói Skill vượt quá giới hạn 100 MiB giải nén.",
            ));
        }

        let executable = (meta.permissions().mode() & 0o111) != 0;

        let mut file = fs::File::open(item.path())?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 32 * 1024];
        let mut sample = Vec::new();
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            if sample.len() as u64 + n as u64 > size {
                return Err(AppError::validation("Tệp thay đổi trong lúc đọc."));
            }
            sample.extend_from_slice(&buf[..n]);
        }
        if sample.len() as u64 != size {
            return Err(AppError::validation("Tệp thay đổi trong lúc đọc."));
        }
        let file_hash = hex::encode(hasher.finalize());

        safety_reasons.extend(scan_for_secrets(&rel_str, &sample));

        if rel_str == "SKILL.md" {
            skill_md_bytes = Some(sample);
        }

        entries.push(PackageManifestEntry {
            path: rel_str,
            entry_type: "file".into(),
            size,
            sha256: file_hash,
            executable,
        });
    }

    entries.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));

    let package_hash = compute_manifest_hash(&entries);
    let manifest = PackageManifest {
        version: 1,
        entries,
    };

    let (skill_md_text, parsed, validation_error) = match skill_md_bytes {
        None => (
            String::new(),
            None,
            Some("Thiếu tệp SKILL.md ở thư mục gốc của gói.".to_string()),
        ),
        Some(raw) => match String::from_utf8(raw) {
            Err(_) => (
                String::new(),
                None,
                Some("SKILL.md không phải mã hóa UTF-8 hợp lệ.".to_string()),
            ),
            Ok(txt) => match parse_and_validate_skill_md(&txt) {
                Ok(p) => {
                    if require_folder_matches_slug {
                        let folder_name = root_dir
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("");
                        if folder_name != p.name {
                            (
                                txt,
                                Some(p.clone()),
                                Some(format!(
                                    "Tên thư mục gói '{}' không khớp trường name '{}' trong SKILL.md.",
                                    folder_name, p.name
                                )),
                            )
                        } else {
                            (txt, Some(p), None)
                        }
                    } else {
                        (txt, Some(p), None)
                    }
                }
                Err(e) => (txt, None, Some(e.message)),
            },
        },
    };

    Ok(InspectedPackage {
        package_hash,
        total_bytes,
        file_count: manifest.entries.len(),
        manifest,
        skill_md_text,
        parsed,
        validation_error,
        safety_reasons,
    })
}

/// Versioned length-framed SHA-256 hash (§16.1) — immune to delimiter ambiguity.
pub fn compute_manifest_hash(entries: &[PackageManifestEntry]) -> String {
    let mut h = Sha256::new();
    h.update(b"skill-manager-pkg-v1\0");
    h.update((entries.len() as u64).to_be_bytes());
    for e in entries {
        h.update((e.path.len() as u64).to_be_bytes());
        h.update(e.path.as_bytes());
        h.update((e.entry_type.len() as u64).to_be_bytes());
        h.update(e.entry_type.as_bytes());
        h.update(e.size.to_be_bytes());
        h.update((e.sha256.len() as u64).to_be_bytes());
        h.update(e.sha256.as_bytes());
        h.update([if e.executable { 1u8 } else { 0u8 }]);
    }
    hex::encode(h.finalize())
}

#[derive(Debug, Clone)]
pub struct CasStore {
    root: PathBuf,
}

impl CasStore {
    pub fn new(library_root: &Path) -> AppResult<Self> {
        let root = library_root.join("packages");
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn package_dir(&self, hash: &str) -> PathBuf {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return self.root.join(".invalid-hash").join("unavailable");
        }
        let prefix = &hash[..2];
        self.root.join(prefix).join(hash)
    }

    pub fn staging_dir(&self) -> PathBuf {
        self.root.parent().unwrap_or(&self.root).join("staging")
    }

    /// Stores a verified package directory into the immutable CAS store without overwriting existing identical hash.
    pub fn store_package(&self, source_dir: &Path, require_folder_matches_slug: bool) -> AppResult<InspectedPackage> {
        self.store_package_checked(source_dir, require_folder_matches_slug, false)
    }

    /// Adoption must reject a newly sensitive/invalid source before CAS publication.
    pub fn store_safe_package(&self, source_dir: &Path, require_folder_matches_slug: bool) -> AppResult<InspectedPackage> {
        self.store_package_checked(source_dir, require_folder_matches_slug, true)
    }

    fn store_package_checked(&self, source_dir: &Path, require_folder_matches_slug: bool, require_safe: bool) -> AppResult<InspectedPackage> {
        let inspected = inspect_package_dir(source_dir, require_folder_matches_slug)?;
        if require_safe && (!inspected.safety_reasons.is_empty() || inspected.validation_error.is_some()) {
            return Err(AppError::validation("Gói không hợp lệ hoặc có nội dung nhạy cảm. Hãy xử lý nguồn và quét lại."));
        }
        let dest = self.package_dir(&inspected.package_hash);
        if dest.exists() {
            // Content-addressed: verify existing copy still matches hash
            if let Ok(existing) = inspect_package_dir(&dest, false) {
                if existing.package_hash == inspected.package_hash {
                    return Ok(inspected);
                }
            }
        }

        check_disk_headroom(&self.root, inspected.total_bytes)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }

        let stage_parent = dest.parent().unwrap_or(&self.root);
        let stage = stage_parent.join(format!(".stage-{}", uuid::Uuid::new_v4()));
        let copy_res = copy_dir_safe(
            source_dir,
            &stage,
            MAX_PACKAGE_BYTES,
            MAX_PACKAGE_FILES,
            MAX_PACKAGE_DEPTH,
        );
        if let Err(e) = copy_res {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }

        if !matches!(inspect_package_dir(&stage,false), Ok(ref pkg) if pkg.package_hash==inspected.package_hash)
        {
            let _ = fs::remove_dir_all(&stage);
            return Err(AppError::validation("Gói thay đổi khi sao chép."));
        }
        match atomic_publish_no_replace(&stage, &dest) {
            Ok(()) => Ok(inspected),
            Err(e) if e.code == "DESTINATION_EXISTS" => {
                if !matches!(inspect_package_dir(&dest,false), Ok(ref pkg) if pkg.package_hash==inspected.package_hash)
                {
                    if let Err(err) = crate::core::fs_atomic::atomic_swap_directories(&stage, &dest)
                    {
                        let _ = fs::remove_dir_all(&stage);
                        return Err(err);
                    }
                }
                let _ = fs::remove_dir_all(&stage);
                Ok(inspected)
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&stage);
                Err(e)
            }
        }
    }

    /// Creates a new package revision in CAS by combining all resources of `base_hash` with a new `SKILL.md` text (§22.1).
    pub fn store_updated_skill_md(&self, base_hash: &str, new_skill_md: &str) -> AppResult<InspectedPackage> {
        let parsed = parse_and_validate_skill_md(new_skill_md)?;
        let base_dir = self.package_dir(base_hash);
        if !base_dir.is_dir() {
            return Err(AppError::not_found(
                "Không tìm thấy gói tài nguyên gốc để lưu thay đổi SKILL.md.",
            ));
        }

        fs::create_dir_all(self.staging_dir())?;
        let tmp_parent = self.staging_dir().join(format!("edit-{}", uuid::Uuid::new_v4()));
        let pkg_stage = tmp_parent.join(&parsed.name);
        fs::create_dir_all(&pkg_stage)?;

        let result = (|| {
            copy_dir_safe(
                &base_dir,
                &pkg_stage,
                MAX_PACKAGE_BYTES,
                MAX_PACKAGE_FILES,
                MAX_PACKAGE_DEPTH,
            )?;
            fs::write(pkg_stage.join("SKILL.md"), new_skill_md.as_bytes())?;
            let checked = inspect_package_dir(&pkg_stage, true)?;
            if !checked.safety_reasons.is_empty() {
                return Err(AppError::validation(
                    "Nội dung có dữ liệu nhạy cảm. Hãy sửa trước khi lưu.",
                ));
            }
            self.store_package(&pkg_stage, true)
        })();

        let _ = fs::remove_dir_all(&tmp_parent);
        result
    }

    /// Lists real files inside a stored package (GAP-07: never fabricates references/scripts).
    pub fn list_files(&self, hash: &str, subdir: Option<&str>) -> AppResult<Vec<FileTreeEntryDto>> {
        let base = self.package_dir(hash);
        if !base.is_dir() {
            return Err(AppError::not_found("Không tìm thấy gói Skill trên đĩa."));
        }
        let target = match subdir {
            Some(sub) if !sub.trim().is_empty() => {
                let clean = sanitize_relative_path(sub)?;
                base.join(clean)
            }
            _ => base.clone(),
        };
        if !target.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in WalkDir::new(&target)
            .follow_links(false)
            .max_depth(MAX_PACKAGE_DEPTH)
        {
            let entry = entry.map_err(|e| AppError::internal(format!("Lỗi đọc cây tệp: {}", e)))?;
            let rel = entry
                .path()
                .strip_prefix(&base)
                .map_err(|_| AppError::internal("Đường dẫn vượt ngoài gói."))?;
            if rel.as_os_str().is_empty() {
                continue;
            }
            if rel.file_name().and_then(|n| n.to_str()) == Some(".DS_Store") {
                continue;
            }
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push(FileTreeEntryDto {
                rel_path: rel_str,
                is_dir: entry.file_type().is_dir(),
                size: entry.metadata().map(|m| m.len()).unwrap_or(0),
            });
        }
        out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        Ok(out)
    }

    /// Reads a package file safely in read-only mode (<=1 MiB preview, binary safe, secret redacted, never executes).
    pub fn read_file_preview(&self, hash: &str, rel_path: &str) -> AppResult<FilePreviewDto> {
        let clean = sanitize_relative_path(rel_path)?;
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::fs::{MetadataExt,OpenOptionsExt};
        if hash.len()!=64 || !hash.bytes().all(|b|b.is_ascii_hexdigit()) {return Err(AppError::validation("Hash package không hợp lệ."));}
        let identity=fs::symlink_metadata(&self.root)?;
        if !identity.is_dir() {return Err(AppError::validation("CAS root phải là thư mục, không phải liên kết."));}
        let mut file=fs::OpenOptions::new().read(true)
            .custom_flags(libc::O_DIRECTORY|libc::O_NOFOLLOW_ANY|libc::O_CLOEXEC)
            .open(self.root.canonicalize()?)?;
        let opened=file.metadata()?;
        if (identity.dev(),identity.ino())!=(opened.dev(),opened.ino()) {return Err(AppError::revision_mismatch("CAS root đổi trong lúc mở preview."));}
        let relative=format!("{}/{}/{}",&hash[..2],hash,clean);
        let components=relative.split('/').collect::<Vec<_>>();
        for (index,part) in components.iter().enumerate() {
            let name=std::ffi::CString::new(*part).map_err(|_|AppError::validation("Tên tệp không hợp lệ."))?;
            let flags=libc::O_RDONLY|libc::O_NOFOLLOW|libc::O_CLOEXEC|libc::O_NONBLOCK
                |if index+1<components.len(){libc::O_DIRECTORY}else{0};
            // SAFETY: the parent FD is live, name is NUL-terminated, and File owns each new FD once.
            let fd=unsafe {libc::openat(file.as_raw_fd(),name.as_ptr(),flags)};
            if fd<0 {return Err(std::io::Error::last_os_error().into());}
            file=unsafe {fs::File::from_raw_fd(fd)};
        }
        let meta=file.metadata()?;
        if !meta.is_file(){return Err(AppError::validation("Preview chỉ đọc tệp thường trong CAS."));}
        let size = meta.len();
        let read_limit = (MAX_PREVIEW_BYTES as usize).min(size as usize);
        let mut buf = vec![0u8; read_limit];
        file.read_exact(&mut buf)?;

        if size > MAX_PREVIEW_BYTES {
            if let Err(err) = std::str::from_utf8(&buf) {
                if err.error_len().is_none() {
                    buf.truncate(err.valid_up_to());
                }
            }
        }
        // Check binary (NUL byte or invalid UTF-8)
        let is_binary = buf.contains(&0) || std::str::from_utf8(&buf).is_err();
        if is_binary {
            return Ok(FilePreviewDto {
                rel_path: clean,
                is_binary: true,
                truncated: size > MAX_PREVIEW_BYTES,
                size,
                content: format!(
                    "Tệp nhị phân ({} B). Không hiển thị nội dung dạng văn bản.",
                    size
                ),
                redacted: false,
            });
        }

        let raw_text = String::from_utf8_lossy(&buf).into_owned();
        let (safe_text, redacted) = redact_secrets(&raw_text);
        Ok(FilePreviewDto {
            rel_path: clean,
            is_binary: false,
            truncated: size > MAX_PREVIEW_BYTES,
            size,
            content: safe_text,
            redacted,
        })
    }

    pub fn remove_package_dir(&self, hash: &str) -> AppResult<()> {
        let dir = self.package_dir(hash);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }
}

pub fn sanitize_relative_path(raw: &str) -> AppResult<String> {
    let cleaned = raw.trim().replace('\\', "/");
    if cleaned.is_empty() || cleaned.starts_with('/') {
        return Err(AppError::security_blocked(
            "Đường dẫn không hợp lệ",
            "Không cho phép đường dẫn tuyệt đối bên trong gói Skill.",
        ));
    }
    let parts: Vec<&str> = cleaned.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() || parts.iter().any(|p| *p == "." || *p == "..") {
        return Err(AppError::security_blocked(
            "Đường dẫn vượt phạm vi gói",
            "Phát hiện thành phần '..' hoặc '.' không hợp lệ.",
        ));
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_package_hash_detects_byte_change_same_size_ac67() {
        let tmp = TempDir::new().unwrap();
        let d1 = tmp.path().join("my-skill");
        fs::create_dir_all(&d1).unwrap();
        fs::write(
            d1.join("SKILL.md"),
            "---\nname: my-skill\ndescription: Test skill\n---\n# Body A\n",
        )
        .unwrap();
        let i1 = inspect_package_dir(&d1, true).unwrap();
        assert!(i1.validation_error.is_none());

        fs::write(
            d1.join("SKILL.md"),
            "---\nname: my-skill\ndescription: Test skill\n---\n# Body B\n",
        )
        .unwrap();
        let i2 = inspect_package_dir(&d1, true).unwrap();
        assert_ne!(i1.package_hash, i2.package_hash);
    }

    #[test]
    fn test_folder_slug_mismatch_rejected_ac63() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path().join("wrong-folder");
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("SKILL.md"),
            "---\nname: real-slug\ndescription: Valid desc\n---\n# Hi",
        )
        .unwrap();
        let inspected = inspect_package_dir(&d, true).unwrap();
        assert!(inspected
            .validation_error
            .as_deref()
            .unwrap_or("")
            .contains("không khớp"));
    }
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    const MD: &str = "---\nname: sample\ndescription: 'Valid !! text'\n---\nQA";
    #[test]
    fn full_scan_depth_and_repair() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("sample");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), MD).unwrap();
        let cas = CasStore::new(tmp.path()).unwrap();
        let clean = cas.store_package(&dir, true).unwrap();
        assert!(clean.validation_error.is_none());
        assert!(!cas.package_dir("").exists());
        let target = cas.package_dir(&clean.package_hash);
        fs::write(target.join("SKILL.md"), "broken").unwrap();
        cas.store_package(&dir, true).unwrap();
        assert_eq!(fs::read_to_string(target.join("SKILL.md")).unwrap(), MD);
        let late = format!("{}é ghp_abcdefghijklmnop", "x".repeat(131071));
        fs::write(dir.join("data.txt"), &late).unwrap();
        assert!(!inspect_package_dir(&dir, true)
            .unwrap()
            .safety_reasons
            .is_empty());
        assert!(cas
            .store_updated_skill_md(&clean.package_hash, &format!("{MD}\n{late}"))
            .is_err());
        let deep = dir.join("d/".repeat(MAX_PACKAGE_DEPTH));
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("extra"), "QA").unwrap();
        assert!(inspect_package_dir(&dir, true).is_err());
    }
}
