use super::cloud_sync::{CloudManifest, CloudResetMarker, CloudRevisionDoc};
use super::folder_native as native;
use crate::core::{
    db::Database,
    error::{AppError, AppResult},
    models::MAX_PACKAGE_BYTES,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use uuid::Uuid;

pub(super) const MAX_PACKAGE_ARCHIVE_BYTES:u64=1024*1024*1024;

fn copy_package(input:&mut fs::File,output:&mut fs::File,cancel:&AtomicBool)->AppResult<()> {
    let expected=input.metadata()?.len();
    if !input.metadata()?.is_file() || expected>MAX_PACKAGE_ARCHIVE_BYTES {return Err(AppError::validation("ZIP đồng bộ vượt giới hạn truyền tải 1 GiB."));}
    let mut total=0u64;let mut buffer=[0u8;64*1024];
    loop {
        if cancel.load(Ordering::Acquire) {return Err(AppError::cancelled());}
        let n=input.read(&mut buffer)?;if n==0 {break;}
        total=total.checked_add(n as u64).filter(|n|*n<=MAX_PACKAGE_ARCHIVE_BYTES).ok_or_else(||AppError::validation("ZIP vượt giới hạn truyền tải."))?;
        output.write_all(&buffer[..n])?;
    }
    if total!=expected || input.metadata()?.len()!=expected {return Err(AppError::revision_mismatch("ZIP đã đổi trong lúc sao chép."));}
    output.sync_all()?;Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoreDescriptor {
    pub format_version: u32,
    pub store_uuid: String,
    pub initial_epoch_uuid: String,
    pub initial_revision_uuid: String,
}

#[derive(Debug, Clone)]
pub struct RemoteFileItem {
    pub id: String,
    pub name: String,
    pub size: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Epoch {
    pub number: i64,
    pub uuid: String,
    pub initial_revision_uuid: String,
}

#[derive(Clone)]
pub struct FolderClient {
    pub root: PathBuf,
    pub descriptor: StoreDescriptor,
    revisions: Arc<std::sync::Mutex<std::collections::HashMap<String,(String,CloudRevisionDoc)>>>,
    #[cfg(test)] pub(super) read_counts:Arc<std::sync::Mutex<(usize,usize)>>,
}

pub fn empty_manifest() -> CloudManifest {
    CloudManifest {
        groups: Default::default(),
        skills: Default::default(),
        catalog_repos: Default::default(),
        device_profiles: Default::default(),
    }
}

pub fn epoch_genesis(
    store: &str,
    number: i64,
    epoch: &str,
    op: &str,
    device: &str,
) -> AppResult<CloudRevisionDoc> {
    let manifest = empty_manifest();
    Ok(CloudRevisionDoc {
        schema_version: 1,
        dataset_uuid: store.into(),
        dataset_epoch: number,
        epoch_uuid: epoch.into(),
        op_uuid: op.into(),
        device_uuid: device.into(),
        parents: vec![],
        created_at: chrono::Utc::now().to_rfc3339(),
        manifest_hash: super::cloud_sync::manifest_hash(&manifest)?,
        manifest,
    })
}

fn owned_path(root: &Path, relative: &str) -> AppResult<PathBuf> {
    let relative = Path::new(relative);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(AppError::security_blocked(
            "Đường dẫn kho không hợp lệ",
            "Tệp phải nằm trong kho đồng bộ đã chọn.",
        ));
    }
    let mut path = root.to_path_buf();
    if fs::symlink_metadata(&path)?.is_symlink() {
        return Err(AppError::permission(
            "Kho đồng bộ không được là liên kết tượng trưng.",
        ));
    }
    for part in relative.components() {
        path.push(part.as_os_str());
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_symlink() => {
                return Err(AppError::security_blocked(
                    "Tệp không an toàn",
                    "Không đi qua liên kết trong kho đồng bộ.",
                ))
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(path)
}

fn upload_epoch_error(error:AppError)->AppError {if error.code=="REVISION_MISMATCH"{AppError::cancelled()}else{error}}

#[cfg(test)]
pub(super) mod upload_test_hooks {
    use std::{collections::HashMap,path::{Path,PathBuf},sync::{Arc,Mutex,OnceLock}};
    type Hook=Arc<dyn Fn(&str,&Path)+Send+Sync>;
    type FlagHook=Arc<dyn Fn(&Path)->crate::core::error::AppResult<Option<bool>>+Send+Sync>;
    static FLAGS:OnceLock<Mutex<HashMap<PathBuf,FlagHook>>>=OnceLock::new();
    pub struct FlagGuard(PathBuf);
    impl Drop for FlagGuard {fn drop(&mut self){FLAGS.get_or_init(Default::default).lock().unwrap().remove(&self.0);}}
    pub fn flags(root:&Path,hook:impl Fn(&Path)->crate::core::error::AppResult<Option<bool>>+Send+Sync+'static)->FlagGuard {
        FLAGS.get_or_init(Default::default).lock().unwrap().insert(root.to_owned(),Arc::new(hook));FlagGuard(root.to_owned())
    }
    pub fn flag(root:&Path,path:&Path)->Option<crate::core::error::AppResult<Option<bool>>> {
        let hook=FLAGS.get_or_init(Default::default).lock().unwrap().get(root).cloned();hook.map(|hook|hook(path))
    }
    static HOOKS:OnceLock<Mutex<HashMap<PathBuf,Hook>>>=OnceLock::new();
    pub struct Guard(PathBuf);
    impl Drop for Guard {fn drop(&mut self){HOOKS.get_or_init(Default::default).lock().unwrap().remove(&self.0);}}
    pub fn install(root:&Path,hook:impl Fn(&str,&Path)+Send+Sync+'static)->Guard {
        HOOKS.get_or_init(Default::default).lock().unwrap().insert(root.to_owned(),Arc::new(hook));Guard(root.to_owned())
    }
    pub fn run(root:&Path,phase:&str,path:&Path) {let hook=HOOKS.get_or_init(Default::default).lock().unwrap().get(root).cloned();if let Some(hook)=hook{hook(phase,path);}}
}

#[cfg(test)]
pub(super) mod payload_metrics {
    use std::{collections::HashMap,path::{Path,PathBuf},sync::{Mutex,OnceLock}};
    static COUNTS:OnceLock<Mutex<HashMap<PathBuf,(usize,usize,usize)>>>=OnceLock::new();
    pub fn reset(root:&Path) {COUNTS.get_or_init(Default::default).lock().unwrap().insert(root.to_owned(),(0,0,0));}
    pub fn take(root:&Path)->(usize,usize,usize) {COUNTS.get_or_init(Default::default).lock().unwrap().remove(root).unwrap()}
    pub fn add(root:&Path,read:usize,parse:usize,zip:usize) {if let Some(c)=COUNTS.get_or_init(Default::default).lock().unwrap().get_mut(root){c.0+=read;c.1+=parse;c.2+=zip;}}
}

fn read(root: &Path, relative: &str) -> AppResult<Vec<u8>> {
    let path = owned_path(root, relative)?;
    native::coordinated(&path, false, |actual| {
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW_ANY)
            .open(actual)
            .map_err(|e| native::waiting(format!("Chưa đọc được tệp trong kho: {e}")))?;
        if !f.metadata()?.is_file() {
            return Err(AppError::validation("Đối tượng đồng bộ không phải tệp."));
        }
        let mut bytes = Vec::new();
        f.take(MAX_PACKAGE_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_PACKAGE_BYTES {
            return Err(AppError::validation("Tệp đồng bộ vượt giới hạn 100 MiB."));
        }
        #[cfg(test)] if relative.contains("/revisions/rev-") {payload_metrics::add(root,1,0,0);}
        Ok(bytes)
    })
}

fn write(root: &Path, relative: &str, bytes: &[u8], cancel: &AtomicBool) -> AppResult<()> {
    let path = owned_path(root, relative)?;
    let parent = path
        .parent()
        .ok_or_else(|| AppError::validation("Thiếu thư mục chứa tệp."))?;
    fs::create_dir_all(parent)?;
    // Recheck after directory creation; never follow a replaced symlink.
    owned_path(root, relative)?;
    native::coordinated(&path, true, |actual| {
        if cancel.load(Ordering::Acquire) {
            return Err(AppError::cancelled());
        }
        if actual.exists() {
            return Ok(());
        }
        crate::core::fs_atomic::check_disk_headroom(parent, bytes.len() as u64)?;
        let mut tmp = tempfile::Builder::new()
            .prefix(".skillhub-")
            .tempfile_in(parent)?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        if cancel.load(Ordering::Acquire) {
            return Err(AppError::cancelled());
        }
        match tmp.persist_noclobber(actual) {
            Ok(_) => {}
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.error.into()),
        }
        fs::File::open(parent)?.sync_all()?;
        Ok(())
    })
}

fn parse_descriptor(root: &Path) -> AppResult<StoreDescriptor> {
    let d: StoreDescriptor = serde_json::from_slice(&read(root, "store.json")?)?;
    if d.format_version != 1
        || [
            &d.store_uuid,
            &d.initial_epoch_uuid,
            &d.initial_revision_uuid,
        ]
        .iter()
        .any(|s| Uuid::parse_str(s).is_err())
    {
        return Err(AppError::validation(
            "Thư mục không phải kho Skillhub định dạng được hỗ trợ.",
        ));
    }
    Ok(d)
}

impl FolderClient {
    pub fn new(db: &Database, store_uuid: &str) -> AppResult<Self> {
        let (data, path): (Option<Vec<u8>>, String) = db.conn.lock().unwrap().query_row(
            "SELECT folder_bookmark,folder_path FROM sync_stores WHERE store_uuid=?1",
            [store_uuid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let root = if let Some(bookmark) = data {
            native::resolve(&bookmark)?
        } else if cfg!(test) {
            PathBuf::from(path)
        } else {
            return Err(AppError::permission("Hãy chọn lại thư mục đồng bộ."));
        };
        let descriptor = parse_descriptor(&root)?;
        validate_selection(db,&root)?;
        if descriptor.store_uuid != store_uuid {
            return Err(AppError::revision_mismatch(
                "Thư mục đã đổi sang kho khác. Hãy kết nối lại.",
            ));
        }
        if let Some(expected) = db.get_meta(&format!("folder_descriptor_{store_uuid}"))? {
            if expected != serde_json::to_string(&descriptor)? {
                return Err(AppError::revision_mismatch(
                    "Thông tin nhận diện kho đã thay đổi.",
                ));
            }
        }
        Ok(Self { root, descriptor, revisions:Default::default(), #[cfg(test)] read_counts:Default::default() })
    }

    pub fn active_epoch(&self) -> AppResult<Epoch> {
        if parse_descriptor(&self.root)? != self.descriptor {
            return Err(AppError::revision_mismatch("Kho đã bị thay thế."));
        }
        let mut active = Epoch {
            number: 1,
            uuid: self.descriptor.initial_epoch_uuid.clone(),
            initial_revision_uuid: self.descriptor.initial_revision_uuid.clone(),
        };
        let dir = owned_path(&self.root, "resets")?;
        if dir.is_dir() {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let physical = entry.file_name().to_string_lossy().into_owned();
                let name=physical.strip_prefix('.').and_then(|s|s.strip_suffix(".icloud")).unwrap_or(&physical).to_owned();
                let Some(id) = name.strip_suffix(".json") else {
                    continue;
                };
                if Uuid::parse_str(id).is_err() {
                    continue;
                }
                if name!=physical {let logical=owned_path(&self.root,&format!("resets/{name}"))?;if !logical.is_file(){native::request_download(&logical)?;return Err(native::waiting("Đang tải dấu đặt lại kho."));}}
                let marker: CloudResetMarker =
                    serde_json::from_slice(&read(&self.root, &format!("resets/{name}"))?)?;
                if marker.schema_version != 1
                    || marker.dataset_uuid != self.descriptor.store_uuid
                    || marker.epoch_uuid != id
                    || marker.new_epoch < 2
                    || Uuid::parse_str(&marker.initial_revision_uuid).is_err()
                {
                    return Err(AppError::validation("Dấu đặt lại kho không hợp lệ."));
                }
                if (marker.new_epoch, marker.epoch_uuid.as_str())
                    > (active.number, active.uuid.as_str())
                {
                    active = Epoch {
                        number: marker.new_epoch,
                        uuid: marker.epoch_uuid,
                        initial_revision_uuid: marker.initial_revision_uuid,
                    };
                }
            }
        }
        Ok(active)
    }

    async fn io<T: Send + 'static>(
        &self,
        action: impl Fn(Self, &AtomicBool) -> AppResult<T> + Send + Sync + 'static,
    ) -> AppResult<T> {
        let action = Arc::new(action);
        for (attempt, delay) in [0u64, 2, 5, 15].into_iter().enumerate() {
            if delay > 0 && !cfg!(test) {
                tokio::time::sleep(Duration::from_secs(delay)).await;
            }
            let cancel = Arc::new(AtomicBool::new(false));
            struct Guard(Arc<AtomicBool>);
            impl Drop for Guard {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Release);
                }
            }
            let guard = Guard(cancel.clone());
            let client = self.clone();
            let action = action.clone();
            let outcome = tokio::time::timeout(
                Duration::from_secs(30),
                tokio::task::spawn_blocking(move || action(client, &cancel)),
            )
            .await;
            drop(guard);
            let result = match outcome {
                Ok(Ok(result)) => result,
                Ok(Err(e)) => Err(AppError::internal(e.to_string())),
                Err(_) => Err(native::waiting(
                    "Đã hết thời gian chờ tệp. Có thể thử đồng bộ lại.",
                )),
            };
            match result {
                Err(e) if e.code == "ICLOUD_WAITING" && attempt < 3 => continue,
                result => return result,
            }
        }
        Err(native::waiting("iCloud chưa sẵn sàng."))
    }

    fn list_sync(&self) -> AppResult<Vec<RemoteFileItem>> {self.list_sync_mode(true)}
    fn list_sync_mode(&self, verify:bool) -> AppResult<Vec<RemoteFileItem>> {
        let epoch = self.active_epoch()?;
        // Missing initial publication is delayed delivery, never an empty store.
        if verify {
        #[cfg(test)] payload_metrics::add(&self.root,0,1,0);
        let genesis: CloudRevisionDoc = serde_json::from_slice(&read(
            &self.root,
            &format!(
                "epochs/{}/revisions/rev-{}.json",
                epoch.uuid, epoch.initial_revision_uuid
            ),
        )?)?;
        if genesis.schema_version != 1
            || super::cloud_sync::manifest_hash(&genesis.manifest)?
                != super::cloud_sync::manifest_hash(&empty_manifest())?
            || genesis.op_uuid != epoch.initial_revision_uuid
            || genesis.dataset_uuid != self.descriptor.store_uuid
            || genesis.epoch_uuid != epoch.uuid
            || genesis.dataset_epoch != epoch.number
            || !genesis.parents.is_empty()
            || super::cloud_sync::manifest_hash(&genesis.manifest)? != genesis.manifest_hash
        {
            return Err(AppError::validation("Phiên bản khởi tạo kho không hợp lệ."));
        }
        }
        let mut files = Vec::new();
        for (dir, prefix, suffix) in [("packages", "pkg-", ".zip"), ("revisions", "rev-", ".json")]
        {
            let relative = format!("epochs/{}/{dir}", epoch.uuid);
            let path = owned_path(&self.root, &relative)?;
            if !path.is_dir() {
                return Err(native::waiting("Thư mục phiên bản chưa tải đủ."));
            }
            for entry in fs::read_dir(path)? {
                let entry = entry?;
                let physical = entry.file_name().to_string_lossy().into_owned();
                let name=physical.strip_prefix('.').and_then(|s|s.strip_suffix(".icloud")).unwrap_or(&physical).to_owned();
                let Some(id) = name
                    .strip_prefix(prefix)
                    .and_then(|s| s.strip_suffix(suffix))
                else {
                    continue;
                };
                let valid = if dir == "packages" {
                    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
                } else {
                    Uuid::parse_str(id).is_ok()
                };
                if !valid {
                    continue;
                }
                let file_id = format!("{relative}/{name}");
                let path = owned_path(&self.root, &file_id)?;
                if name!=physical && !path.is_file(){native::request_download(&path)?;return Err(native::waiting("Đang tải lịch sử hoặc gói Skill từ iCloud."));}
                if files.iter().any(|f:&RemoteFileItem|f.id==file_id){continue;}
                let m = fs::symlink_metadata(path)?;
                if !m.is_file() {
                    return Err(AppError::validation("Tệp trong kho đã bị thay thế."));
                }
                files.push(RemoteFileItem {
                    id: file_id,
                    name,
                    size: Some(m.len().to_string()),
                });
            }
        }
        let revision_ids: std::collections::HashSet<String> = files
            .iter()
            .filter_map(|f| {
                f.name
                    .strip_prefix("rev-")
                    .and_then(|v| v.strip_suffix(".json"))
                    .map(str::to_owned)
            })
            .collect();
        let package_hashes: std::collections::HashSet<String> = files
            .iter()
            .filter_map(|f| {
                f.name
                    .strip_prefix("pkg-")
                    .and_then(|v| v.strip_suffix(".zip"))
                    .map(str::to_owned)
            })
            .collect();
        if verify {for item in files.iter().filter(|f| f.name.starts_with("rev-")) {
            #[cfg(test)] payload_metrics::add(&self.root,0,1,0);
            let revision: CloudRevisionDoc = serde_json::from_slice(&read(&self.root, &item.id)?)?;
            if revision.dataset_uuid != self.descriptor.store_uuid
                || revision.dataset_epoch != epoch.number
                || revision.epoch_uuid != epoch.uuid
                || item.name != format!("rev-{}.json", revision.op_uuid)
                || super::cloud_sync::manifest_hash(&revision.manifest)? != revision.manifest_hash
            {
                return Err(AppError::validation(
                    "Phiên bản trong thư mục không khớp định danh hoặc hash.",
                ));
            }
            if revision.parents.iter().any(|p| !revision_ids.contains(p)) {
                return Err(native::waiting(
                    "Chưa tải đủ phiên bản cha. Không thay đổi thư viện cục bộ.",
                ));
            }
            if revision.parents.is_empty() && revision.op_uuid != epoch.initial_revision_uuid {
                return Err(AppError::validation(
                    "Phát hiện nhánh không thuộc phiên bản khởi tạo kho.",
                ));
            }
            for skill in revision
                .manifest
                .skills
                .values()
                .filter(|s| s.state != "purged")
            {
                if let Some(h) = &skill.package_hash {
                    if !package_hashes.contains(h) {
                        return Err(native::waiting(
                            "Chưa tải đủ gói Skill. Không coi dữ liệu chưa đến là đã xóa.",
                        ));
                    }
                }
            }
        }
        }
        if epoch.number > 1 {
            files.push(RemoteFileItem {
                id: format!("resets/{}.json", epoch.uuid),
                name: format!("reset-{}.json", epoch.number),
                size: None,
            });
        }
        Ok(files)
    }

    pub async fn list_files(&self) -> AppResult<Vec<RemoteFileItem>> {
        self.io(|c, _| c.list_sync()).await
    }
    /// Metadata only: content validation is performed once per revision by verified_remote.
    pub(super) async fn list_metadata(&self)->AppResult<Vec<RemoteFileItem>> {self.io(|c,_|c.list_sync_mode(false)).await}
    pub(super) async fn revision(&self,id:&str)->AppResult<CloudRevisionDoc> {
        use sha2::{Digest,Sha256};
        let bytes=self.download_bytes(id).await?;
        let hash=hex::encode(Sha256::digest(&bytes));
        #[cfg(test)] {self.read_counts.lock().unwrap().0+=1;}
        if let Some((previous,doc))=self.revisions.lock().unwrap().get(id) {
            if previous!=&hash {return Err(AppError::revision_mismatch("Nội dung revision bất biến đã thay đổi."));}
            return Ok(doc.clone());
        }
        #[cfg(test)] payload_metrics::add(&self.root,0,1,0);
        let doc:CloudRevisionDoc=serde_json::from_slice(&bytes)?;
        #[cfg(test)] {self.read_counts.lock().unwrap().1+=1;}
        self.revisions.lock().unwrap().insert(id.into(),(hash,doc.clone()));
        Ok(doc)
    }
    pub async fn download_bytes(&self, id: &str) -> AppResult<Vec<u8>> {
        if id.ends_with(".zip") {return Err(AppError::validation("ZIP phải được đọc qua tệp tạm có giới hạn."));}
        let id = id.to_string();
        self.io(move |c, _| read(&c.root, &id)).await
    }

    pub async fn download_package(&self,id:&str,staging:&Path)->AppResult<tempfile::NamedTempFile> {
        let id=id.to_string();let staging=staging.to_path_buf();
        self.io(move |c,cancel| {
            if !id.ends_with(".zip") {return Err(AppError::validation("Không phải ZIP package."));}
            let path=owned_path(&c.root,&id)?;
            #[cfg(test)] payload_metrics::add(&c.root,0,0,1);
            native::coordinated(&path,false,|actual| {
                let mut input=OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW_ANY).open(actual)
                    .map_err(|e|native::waiting(format!("Chưa đọc được package: {e}")))?;
                let size=input.metadata()?.len();
                if size>MAX_PACKAGE_ARCHIVE_BYTES {return Err(AppError::validation("ZIP đồng bộ vượt 1 GiB."));}
                crate::core::fs_atomic::check_disk_headroom(&staging,size)?;
                let mut output=tempfile::NamedTempFile::new_in(&staging)?;
                copy_package(&mut input,output.as_file_mut(),cancel)?;
                Ok(output)
            })
        }).await
    }

    pub async fn publish_package(&self,hash:&str,source:Arc<tempfile::NamedTempFile>)->AppResult<String> {
        if hash.len()!=64 || !hash.bytes().all(|b|b.is_ascii_hexdigit()) {return Err(AppError::validation("Hash package không hợp lệ."));}
        let hash=hash.to_string();
        self.io(move |c,cancel| {
            let epoch=c.active_epoch()?;
            let relative=format!("epochs/{}/packages/pkg-{hash}.zip",epoch.uuid);
            let path=owned_path(&c.root,&relative)?;
            let parent=path.parent().unwrap();fs::create_dir_all(parent)?;owned_path(&c.root,&relative)?;
            native::coordinated(&path,true,|actual| {
                if cancel.load(Ordering::Acquire) {return Err(AppError::cancelled());}
                if actual.exists() {return Ok(());}
                let mut input=source.reopen()?;
                crate::core::fs_atomic::check_disk_headroom(parent,input.metadata()?.len())?;
                let mut output=tempfile::NamedTempFile::new_in(parent)?;
                copy_package(&mut input,output.as_file_mut(),cancel)?;
                if cancel.load(Ordering::Acquire) {return Err(AppError::cancelled());}
                match output.persist_noclobber(actual) {Ok(_)=>{},Err(e) if e.error.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.error.into())}
                fs::File::open(parent)?.sync_all()?;Ok(())
            })?;
            Ok(relative)
        }).await
    }

    pub async fn write_immutable(
        &self,
        name: &str,
        _mime: &str,
        content: Vec<u8>,
    ) -> AppResult<String> {
        if content.len() as u64>MAX_PACKAGE_BYTES || !name.starts_with("rev-") || !name.ends_with(".json") {
            return Err(AppError::validation("Chỉ công bố revision JSON có giới hạn; package dùng truyền tệp."));
        }
        let name = name.to_string();
        self.io(move |c, cancel| {
            let epoch = c.active_epoch()?;
            let relative = if name.starts_with("rev-") && name.ends_with(".json") {
                let doc: CloudRevisionDoc = serde_json::from_slice(&content)?;
                if doc.dataset_uuid != c.descriptor.store_uuid
                    || doc.epoch_uuid != epoch.uuid
                    || doc.dataset_epoch != epoch.number
                    || name != format!("rev-{}.json", doc.op_uuid)
                    || Uuid::parse_str(&doc.op_uuid).is_err()
                {
                    return Err(AppError::revision_mismatch(
                        "Phiên bản kho đã đổi trước khi công bố.",
                    ));
                }
                format!("epochs/{}/revisions/{name}", epoch.uuid)
            } else {
                return Err(AppError::validation("Loại tệp công bố không hợp lệ."));
            };
            write(&c.root, &relative, &content, cancel)?;
            let stored = read(&c.root, &relative)?;
            if name.starts_with("rev-") && stored != content {
                return Err(AppError::validation("Trùng mã phiên bản khác nội dung."));
            }
            Ok(relative)
        })
        .await
    }

    // Metadata only. The sync checkpoint supplies history/package prerequisites;
    // the standalone public probe can require only the active genesis/reset marker.
    fn all_uploaded_with(&self, expected:Option<(i64,&str)>, required:&[String], uploaded:impl Fn(&Path)->AppResult<Option<bool>>)->AppResult<bool> {
        let before=self.active_epoch().map_err(upload_epoch_error)?;
        if expected.is_some_and(|e|e!=(before.number,before.uuid.as_str())) {return Err(AppError::cancelled());}
        let mut required:std::collections::HashSet<_>=required.iter().cloned().collect();
        required.insert(format!("epochs/{}/revisions/rev-{}.json",before.uuid,before.initial_revision_uuid));
        if before.number>1 {required.insert(format!("resets/{}.json",before.uuid));}
        let complete_listing=|files:&[RemoteFileItem]|->AppResult<()> {
            let present:std::collections::HashSet<_>=files.iter().map(|f|f.id.as_str()).collect();
            if required.iter().any(|id|!present.contains(id.as_str())) {return Err(native::waiting("Chưa tải đủ tệp của phiên đồng bộ đã xác minh."));}
            Ok(())
        };
        let result=(|| {
            #[cfg(test)] upload_test_hooks::run(&self.root,"before_list",&self.root);
            let files=self.list_sync_mode(false)?;
            complete_listing(&files)?;
            let mut complete=uploaded(&self.root.join("store.json"))?==Some(true);
            for item in files.into_iter().filter(|item|expected.is_none() || required.contains(&item.id)) {
                let path=owned_path(&self.root,&item.id)?;
                if uploaded(&path)?!=Some(true) {complete=false;}
                #[cfg(test)] upload_test_hooks::run(&self.root,"after_flag",&path);
            }
            if complete {complete_listing(&self.list_sync_mode(false)?)?;}
            Ok(complete)
        })();
        let after=self.active_epoch().map_err(upload_epoch_error)?;
        if (before.number,&before.uuid)!=(after.number,&after.uuid) {return Err(AppError::cancelled());}
        result
    }

    fn upload_flag(&self,path:&Path)->AppResult<Option<bool>> {
        #[cfg(test)] if let Some(result)=upload_test_hooks::flag(&self.root,path){return result;}
        native::uploaded(path)
    }

    pub async fn all_uploaded(&self) -> AppResult<bool> {
        self.io(|c,_|c.all_uploaded_with(None,&[],|p|c.upload_flag(p))).await
    }

    pub(super) async fn all_uploaded_in_epoch(&self, epoch:i64, epoch_uuid:&str, required:&[String]) -> AppResult<bool> {
        let epoch_uuid=epoch_uuid.to_owned();let required=required.to_vec();
        self.io(move|c,_|c.all_uploaded_with(Some((epoch,&epoch_uuid)),&required,|p|c.upload_flag(p))).await
    }

    pub async fn publish_reset(&self, marker: CloudResetMarker) -> AppResult<()> {
        self.io(move |c, cancel| {
            if marker.dataset_uuid != c.descriptor.store_uuid
                || marker.new_epoch < 2
                || Uuid::parse_str(&marker.epoch_uuid).is_err()
            {
                return Err(AppError::validation("Dấu đặt lại không hợp lệ."));
            }
            let epoch = c.active_epoch()?;
            if (epoch.number, epoch.uuid.as_str()) > (marker.new_epoch, marker.epoch_uuid.as_str())
            {
                return Err(AppError::revision_mismatch("Có lần đặt lại mới hơn."));
            }
            let genesis = epoch_genesis(
                &marker.dataset_uuid,
                marker.new_epoch,
                &marker.epoch_uuid,
                &marker.initial_revision_uuid,
                &marker.device_uuid,
            )?;
            for dir in ["packages", "revisions"] {
                fs::create_dir_all(owned_path(
                    &c.root,
                    &format!("epochs/{}/{dir}", marker.epoch_uuid),
                )?)?;
            }
            let relative = format!(
                "epochs/{}/revisions/rev-{}.json",
                marker.epoch_uuid, marker.initial_revision_uuid
            );
            write(&c.root, &relative, &serde_json::to_vec(&genesis)?, cancel)?;
            let relative = format!("resets/{}.json", marker.epoch_uuid);
            let bytes = serde_json::to_vec(&marker)?;
            write(&c.root, &relative, &bytes, cancel)?;
            if read(&c.root, &relative)? != bytes {
                return Err(AppError::validation("Dấu đặt lại khác nội dung."));
            }
            Ok(())
        })
        .await
    }

    pub async fn delete_old_epoch_files(&self, current: &str) -> AppResult<()> {
        let current = current.to_string();
        self.io(move |c, cancel| {
            if c.active_epoch()?.uuid != current {
                return Err(AppError::revision_mismatch(
                    "Epoch thay đổi trong khi dọn kho.",
                ));
            }
            // Only epochs whose reset markers are already visible may be reclaimed.
            // An unknown directory may be a newer epoch delivered before its marker.
            let mut older =
                std::collections::HashSet::from([c.descriptor.initial_epoch_uuid.clone()]);
            let active = c.active_epoch()?;
            for entry in fs::read_dir(owned_path(&c.root, "resets")?)? {
                let name = entry?.file_name().to_string_lossy().into_owned();
                let Some(id) = name.strip_suffix(".json") else {
                    continue;
                };
                if Uuid::parse_str(id).is_err() {
                    continue;
                }
                let marker: CloudResetMarker =
                    serde_json::from_slice(&read(&c.root, &format!("resets/{name}"))?)?;
                if (marker.new_epoch, marker.epoch_uuid.as_str())
                    < (active.number, active.uuid.as_str())
                {
                    older.insert(marker.epoch_uuid);
                }
            }
            let base = owned_path(&c.root, "epochs")?;
            for entry in fs::read_dir(base)? {
                let entry = entry?;
                let id = entry.file_name().to_string_lossy().into_owned();
                if id == current || !older.contains(&id) {
                    continue;
                }
                for (dir, prefix, suffix) in
                    [("packages", "pkg-", ".zip"), ("revisions", "rev-", ".json")]
                {
                    let rel = format!("epochs/{id}/{dir}");
                    let path = owned_path(&c.root, &rel)?;
                    if !path.is_dir() {
                        continue;
                    }
                    for f in fs::read_dir(path)? {
                        let f = f?;
                        let name = f.file_name().to_string_lossy().into_owned();
                        let Some(value) = name
                            .strip_prefix(prefix)
                            .and_then(|s| s.strip_suffix(suffix))
                        else {
                            continue;
                        };
                        let valid = if dir == "packages" {
                            value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
                        } else {
                            Uuid::parse_str(value).is_ok()
                        };
                        if !valid {
                            continue;
                        }
                        if cancel.load(Ordering::Acquire) || c.active_epoch()?.uuid != current {
                            return Err(AppError::cancelled());
                        }
                        let path = owned_path(&c.root, &format!("{rel}/{name}"))?;
                        native::coordinated_delete(&path, |actual| {
                            if cancel.load(Ordering::Acquire) {
                                return Err(AppError::cancelled());
                            }
                            fs::remove_file(actual)?;
                            Ok(())
                        })?;
                    }
                }
            }
            Ok(())
        })
        .await
    }
}

pub(super) fn reject_active_overlap(conn:&rusqlite::Connection,candidate:&Path)->AppResult<()> {
    use rusqlite::OptionalExtension;
    let folder:Option<String>=conn.query_row("SELECT folder_path FROM sync_stores WHERE store_uuid=(SELECT value FROM app_meta WHERE key='active_sync_store_uuid')",[],|r|r.get(0)).optional()?;
    if let Some(folder)=folder {
        let store=crate::core::fs_atomic::canonicalize_best_effort(&crate::core::fs_atomic::expand_user_path(&folder)?);
        let candidate=crate::core::fs_atomic::canonicalize_best_effort(candidate);
        use std::os::unix::fs::MetadataExt;
        let contains_identity = |parent: &Path, child: &Path| {
            let Ok(parent) = fs::metadata(parent) else { return false; };
            child.ancestors().filter_map(|p| fs::metadata(p).ok()).any(|m| m.dev()==parent.dev() && m.ino()==parent.ino())
        };
        if candidate.starts_with(&store) || store.starts_with(&candidate) || contains_identity(&store,&candidate) || contains_identity(&candidate,&store) {return Err(AppError::validation("Đường dẫn trùng hoặc bao chứa kho iCloud đang liên kết."));}
    }
    Ok(())
}

fn validate_selection(db: &Database, path: &Path) -> AppResult<PathBuf> {
    let path = path.canonicalize()?;
    if !path.is_dir() || (!cfg!(test) && !native::is_icloud(&path)?) {
        return Err(AppError::validation(
            "Hãy chọn một thư mục hiện có trong iCloud Drive.",
        ));
    }
    let mut forbidden = vec![db.root_path().canonicalize()?];
    let conn = db.conn.lock().unwrap();
    for sql in [
        "SELECT canonical_path FROM scan_roots",
        "SELECT canonical_path FROM projects",
        "SELECT global_root FROM agents",
    ] {
        let mut stmt = conn.prepare(sql)?;
        for value in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let p=crate::core::fs_atomic::expand_user_path(&value?)?;
            forbidden.push(crate::core::fs_atomic::canonicalize_best_effort(&p));
        }
    }
    if forbidden
        .iter()
        .any(|p| path.starts_with(p) || p.starts_with(&path))
    {
        return Err(AppError::validation(
            "Thư mục đồng bộ trùng hoặc bao chứa thư viện, Project hay vị trí Agent đang quản lý.",
        ));
    }
    Ok(path)
}

pub fn create(db: &Database, parent: &str) -> AppResult<String> {
    let parent = Path::new(parent).canonicalize()?;
    if !parent.is_dir() || (!cfg!(test) && !native::is_icloud(&parent)?) {
        return Err(AppError::validation(
            "Hãy chọn thư mục cha trong iCloud Drive.",
        ));
    }
    let store = Uuid::new_v4().to_string();
    let epoch = Uuid::new_v4().to_string();
    let revision = Uuid::new_v4().to_string();
    let root = parent.join(format!("Skillhub-{store}"));
    fs::create_dir(&root)?;
    if let Err(e) = validate_selection(db, &root) {
        let _ = fs::remove_dir(&root);
        return Err(e);
    }
    for dir in [
        format!("epochs/{epoch}/packages"),
        format!("epochs/{epoch}/revisions"),
        "resets".into(),
    ] {
        fs::create_dir_all(root.join(dir))?;
    }
    let device = db
        .get_meta("local_device_uuid")?
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    db.set_meta("local_device_uuid", &device)?;
    let genesis = epoch_genesis(&store, 1, &epoch, &revision, &device)?;
    let cancel = AtomicBool::new(false);
    write(
        &root,
        &format!("epochs/{epoch}/revisions/rev-{revision}.json"),
        &serde_json::to_vec(&genesis)?,
        &cancel,
    )?;
    let descriptor = StoreDescriptor {
        format_version: 1,
        store_uuid: store,
        initial_epoch_uuid: epoch,
        initial_revision_uuid: revision,
    };
    write(
        &root,
        "store.json",
        &serde_json::to_vec(&descriptor)?,
        &cancel,
    )?;
    connect(db, &root.to_string_lossy())
}

pub fn connect(db: &Database, folder: &str) -> AppResult<String> {
    let root = validate_selection(db, Path::new(folder))?;
    let descriptor = parse_descriptor(&root)?;
    if let Some(expected) = db.get_meta(&format!("folder_descriptor_{}", descriptor.store_uuid))? {
        if expected != serde_json::to_string(&descriptor)? {
            return Err(AppError::revision_mismatch(
                "Kho đã đổi định danh khởi tạo. Không kết nối thay thế cùng UUID.",
            ));
        }
    }
    let client = FolderClient {
        root: root.clone(),
        descriptor: descriptor.clone(),
        revisions:Default::default(), #[cfg(test)] read_counts:Default::default(),
    };
    client.list_sync()?;
    let epoch = client.active_epoch()?;
    let bookmark = native::bookmark(&root)?;
    let device = db
        .get_meta("local_device_uuid")?
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let old = db.get_meta("active_sync_store_uuid")?.unwrap_or_default();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    tx.execute("INSERT INTO sync_stores(store_uuid,folder_path,folder_bookmark,epoch_uuid,display_name,dataset_uuid,dataset_epoch,enabled,paused,auto_sync,device_uuid,device_name,state)
        VALUES(?1,?2,?3,?4,?5,?1,?6,0,1,1,?7,?8,'needs_setup') ON CONFLICT(store_uuid) DO UPDATE SET folder_path=excluded.folder_path,folder_bookmark=excluded.folder_bookmark,state='needs_setup',enabled=0,paused=1,workspace_binding_uuid=NULL",
        params![descriptor.store_uuid,root.to_string_lossy(),bookmark,epoch.uuid,root.file_name().unwrap_or_default().to_string_lossy(),epoch.number,device,native::hostname_fallback()])?;
    tx.execute("INSERT OR REPLACE INTO app_meta(key,value) VALUES('active_sync_store_uuid',?1),('local_device_uuid',?2),('workspace_switched_store',?3),(?4,?5)",params![descriptor.store_uuid,device,if !old.is_empty()&&old!=descriptor.store_uuid{"1"}else{"0"},format!("folder_descriptor_{}",descriptor.store_uuid),serde_json::to_string(&descriptor)?])?;
    tx.commit()?;
    Ok(descriptor.store_uuid)
}

pub fn disconnect(db: &Database) -> AppResult<()> {
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    tx.execute("UPDATE sync_stores SET enabled=0,paused=1,state='disconnected' WHERE store_uuid=(SELECT value FROM app_meta WHERE key='active_sync_store_uuid')",[])?;
    tx.execute(
        "DELETE FROM app_meta WHERE key='active_sync_store_uuid'",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
pub(super) fn test_cancel_write(root: &Path, cancel: &AtomicBool) -> AppResult<()> {
    write(root, "cancel-test", b"never", cancel)
}

#[cfg(test)]
mod two_fix_upload_tests {
    use super::*;
    #[tokio::test]
    async fn two_fix_11_test_build_must_not_skip_upload_validation() {
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let parent=t.path().join("cloud");fs::create_dir(&parent).unwrap();let id=create(&db,parent.to_str().unwrap()).unwrap();let client=FolderClient::new(&db,&id).unwrap();let epoch=client.active_epoch().unwrap();
        fs::remove_dir_all(client.root.join(format!("epochs/{}/revisions",epoch.uuid))).unwrap();
        assert!(client.all_uploaded().await.is_err(),"test build must execute metadata validation, not return true early");
    }
}

#[cfg(test)]
mod two_fix_upload_flags {
    use super::*;
    #[test]
    fn two_fix_11_upload_true_false_error_never_reads_revision_payloads() {
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let parent=t.path().join("cloud");fs::create_dir(&parent).unwrap();let id=create(&db,parent.to_str().unwrap()).unwrap();let client=FolderClient::new(&db,&id).unwrap();
        // A malformed payload proves upload metadata checks do not parse history.
        let epoch=client.active_epoch().unwrap();fs::write(client.root.join(format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,epoch.initial_revision_uuid)),b"not JSON").unwrap();
        for mode in ["true","false","error"] {
            payload_metrics::reset(&client.root);
            let result=client.all_uploaded_with(None,&[],|_|match mode {"true"=>Ok(Some(true)),"false"=>Ok(Some(false)),_=>Err(native::waiting("QA upload flag unavailable"))});
            match mode {"true"=>assert_eq!(result.unwrap(),true),"false"=>assert_eq!(result.unwrap(),false),_=>assert!(result.is_err())}
            assert_eq!(payload_metrics::take(&client.root),(0,0,0),"{mode}");
        }
        let result=client.all_uploaded_with(None,&[],|_| {db.set_meta("qa-hook","called")?;Ok(Some(true))});assert!(result.unwrap());
        assert!(client.all_uploaded_with(Some((epoch.number+1,&epoch.uuid)),&[],|_|Ok(Some(true))).is_err());
        let result=client.all_uploaded_with(None,&[],|_| {
            let mut descriptor=client.descriptor.clone();descriptor.store_uuid=Uuid::new_v4().to_string();
            fs::write(client.root.join("store.json"),serde_json::to_vec(&descriptor)?)?;
            Err(native::waiting("QA flag read failed during replacement"))
        });assert_eq!(result.unwrap_err().code,"CANCELLED");
    }
}

#[cfg(test)]
mod r1r2_readiness_regression {
    use super::*;
    #[tokio::test]
    async fn r1r2_missing_genesis_never_reports_uploaded() {
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let parent=t.path().join("cloud");fs::create_dir(&parent).unwrap();let id=create(&db,parent.to_str().unwrap()).unwrap();let client=FolderClient::new(&db,&id).unwrap();let epoch=client.active_epoch().unwrap();
        fs::remove_file(client.root.join(format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,epoch.initial_revision_uuid))).unwrap();
        assert!(!matches!(client.all_uploaded().await,Ok(true)),"missing genesis must stay waiting");
    }
}

#[cfg(test)]
mod r1r2_metadata_contract {
    use super::*;
    #[tokio::test]
    async fn r1r2_required_subset_flags_and_active_epoch_genesis() {
        let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let parent=t.path().join("cloud");fs::create_dir(&parent).unwrap();let id=create(&db,parent.to_str().unwrap()).unwrap();let client=FolderClient::new(&db,&id).unwrap();let epoch=client.active_epoch().unwrap();
        let required=vec![format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,epoch.initial_revision_uuid)];
        let orphan=client.root.join(format!("epochs/{}/packages/pkg-{}.zip",epoch.uuid,"e".repeat(64)));fs::write(&orphan,b"unreferenced").unwrap();
        for mode in ["true","false","none","error"] {
            payload_metrics::reset(&client.root);
            let result=client.all_uploaded_with(Some((epoch.number,&epoch.uuid)),&required,|_|match mode{"true"=>Ok(Some(true)),"false"=>Ok(Some(false)),"none"=>Ok(None),_=>Err(native::waiting("QA flag error"))});
            match mode{"true"=>assert!(result.unwrap()),"false"|"none"=>assert!(!result.unwrap()),_=>assert!(result.is_err())};assert_eq!(payload_metrics::take(&client.root),(0,0,0));
        }
        fs::remove_file(orphan).unwrap();assert!(client.all_uploaded_with(Some((epoch.number,&epoch.uuid)),&required,|_|Ok(Some(true))).unwrap());
        // Additional files are allowed, but cannot substitute for a missing required ID.
        let extra=client.root.join(format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,Uuid::new_v4()));fs::write(&extra,b"not parsed during transport confirmation").unwrap();
        assert!(client.all_uploaded_with(Some((epoch.number,&epoch.uuid)),&required,|_|Ok(Some(true))).unwrap());
        fs::remove_file(client.root.join(&required[0])).unwrap();assert!(client.all_uploaded_with(Some((epoch.number,&epoch.uuid)),&required,|_|Ok(Some(true))).is_err());fs::remove_file(extra).unwrap();
        // Reset uses the new epoch's genesis, not the descriptor's original genesis.
        let marker=CloudResetMarker{schema_version:1,dataset_uuid:id,new_epoch:2,epoch_uuid:Uuid::new_v4().to_string(),initial_revision_uuid:Uuid::new_v4().to_string(),reset_at:chrono::Utc::now().to_rfc3339(),device_uuid:Uuid::new_v4().to_string()};
        // Restore old genesis before publishing reset.
        let genesis=epoch_genesis(&client.descriptor.store_uuid,1,&epoch.uuid,&epoch.initial_revision_uuid,&marker.device_uuid).unwrap();fs::write(client.root.join(&required[0]),serde_json::to_vec(&genesis).unwrap()).unwrap();
        client.publish_reset(marker.clone()).await.unwrap();assert!(client.all_uploaded().await.unwrap());
        fs::remove_file(client.root.join(format!("epochs/{}/revisions/rev-{}.json",marker.epoch_uuid,marker.initial_revision_uuid))).unwrap();assert!(client.all_uploaded().await.is_err());
    }
}
#[cfg(test)]
mod residual_upload_probes {
 use super::*;
 #[test]
 fn residual_orphan_package_does_not_become_upload_prerequisite() {
  let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let parent=t.path().join("cloud");fs::create_dir(&parent).unwrap();let id=create(&db,parent.to_str().unwrap()).unwrap();let c=FolderClient::new(&db,&id).unwrap();let epoch=c.active_epoch().unwrap();
  let required=vec![format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,epoch.initial_revision_uuid)];let orphan=c.root.join(format!("epochs/{}/packages/pkg-{}.zip",epoch.uuid,"a".repeat(64)));fs::write(&orphan,b"unreferenced immutable publication from interrupted operation").unwrap();
  let result=c.all_uploaded_with(Some((epoch.number,&epoch.uuid)),&required,|path|Ok(Some(path!=orphan))).unwrap();
  eprintln!("REVIEW_ORPHAN required_flags_all_true=true orphan_flag=false result={result}");assert!(result,"unreferenced package is not a prerequisite of the verified checkpoint");
 }
}
