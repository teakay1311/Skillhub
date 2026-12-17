pub mod agents;
pub mod cloud_restore;
pub mod cloud_sync;
pub mod installer;
pub mod library;
pub mod marketplace;
pub mod oauth;
pub mod scanner;
pub(crate) mod scan_cache;
pub(crate) mod source_policy;
pub(crate) mod source_registry;
pub mod token_store;
pub mod transfer;
pub mod watcher;

#[cfg(test)]
mod completion_tests;

#[cfg(test)]
mod tests_gate_b {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use tempfile::tempdir;

    use crate::core::db::Database;
    use crate::core::models::UNGROUPED_UUID;
    use crate::core::ops::OperationManager;
    use crate::services::agents::{agent_save, installations_list, scan_root_add, AgentSaveInput};
    use crate::services::installer::{
        install_apply, install_plan, uninstall_apply, update_conflict_apply, InstallApplyRequest,
        InstallPlanRequest, InstallTargetSpec, UninstallTargetInput, UpdateConflictApplyRequest,
        UpdateConflictTargetInput,
    };
    use crate::services::library::{
        delete_group, delete_skills_to_trash, editor_commit, fetch_skills_by_state,
        purge_from_trash, save_group, EditorCommitResult,
    };
    use crate::services::scanner::{
        scan_adopt, scan_start, ScanAdoptItemInput, ScanAdoptRequest, ScanStartOptions,
    };
    use crate::services::transfer::{
        create_local_backup, export_skills, import_commit, import_inspect, restore_local_backup,
        ImportDecisionInput,
    };

    fn write_skill_dir(parent: &Path, slug: &str, desc: &str, body: &str) {
        let dir = parent.join(slug);
        fs::create_dir_all(&dir).unwrap();
        let md = format!("---\nname: {}\ndescription: {}\n---\n\n{}\n", slug, desc, body);
        fs::write(dir.join("SKILL.md"), md).unwrap();
    }

    fn install_reviewer_fixture(
        tmp: &tempfile::TempDir, db: &Database, ops: &OperationManager,
    ) -> (crate::core::models::SkillDto, InstallPlanRequest) {

        // 1. Create custom agent pointing to sandbox root
        let agent_root = tmp.path().join("custom-agent-skills");
        fs::create_dir_all(&agent_root).unwrap();
        let agent = agent_save(
            db,
            AgentSaveInput {
                agent_uuid: None,
                display_name: "Sandbox Agent".into(),
                global_root: agent_root.to_string_lossy().to_string(),
                supports_project: true,
                project_subdir: Some(".sandbox/skills".into()),
            },
        )
        .unwrap();

        // 2. Import a real skill directory
        let src_dir = tmp.path().join("import-src");
        write_skill_dir(&src_dir, "code-reviewer", "Reviews PRs cleanly", "Initial body v1");
        let inspect =
            import_inspect(db, &[src_dir.join("code-reviewer").to_string_lossy().to_string()])
                .unwrap();
        assert_eq!(inspect.valid_count, 1);
        let group = save_group(db, None, "Phát triển", None, None).unwrap();
        let summary = import_commit(
            db,
            &inspect.staging_id,
            &group.group_uuid,
            &inspect.candidates,
            &[ImportDecisionInput {
                candidate_id: inspect.candidates[0].candidate_id.clone(),
                action: "import".into(),
            }],
        )
        .unwrap();
        assert_eq!(summary.ok_count, 1);

        let skills = fetch_skills_by_state(db, "active").unwrap();
        assert_eq!(skills.len(), 1);
        let sk = skills.into_iter().next().unwrap();
        assert_eq!(sk.slug, "code-reviewer");

        // 3. Install atomically to Sandbox Agent
        let plan_req = InstallPlanRequest {
            skill_uuids: vec![sk.skill_uuid.clone()],
            targets: vec![InstallTargetSpec {
                agent_uuid: agent.agent_uuid.clone(),
                scope: "Global".into(),
                project_path: None,
            }],
        };
        let plan = install_plan(db, &plan_req).unwrap();
        assert_eq!(plan.ready_count, 1);
        assert!(plan.can_commit);

        let inst_sum = install_apply(
            db,
            ops,
            InstallApplyRequest {
                skill_uuids: vec![sk.skill_uuid.clone()],
                targets: plan_req.targets.clone(),
                plan_id: Some(plan.plan_id),
            },
            None,
        )
        .unwrap();
        assert_eq!(inst_sum.ok_count, 1);
        assert!(agent_root.join("code-reviewer/SKILL.md").exists());

        (sk, plan_req)
    }

    #[test]
    fn hreview_live_session() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("db");
        let db = Database::open(&root).unwrap();
        write_skill_dir(tmp.path(), "example", "QA", "original");
        let p = import_inspect(&db, &[tmp.path().join("example").to_string_lossy().to_string()]).unwrap();
        let staged = Path::new(&p.candidates[0].staging_dir).join("SKILL.md");
        assert!(staged.exists());
        let second = Database::open(&root).unwrap();
        assert!(super::transfer::import_cancel(&second, &p.staging_id).is_err());
        assert!(staged.exists());
        assert_eq!(second.recover_interrupted_journal().unwrap(), 0);
        println!("staged after open BEFORE commit = {}", staged.exists());
        let r = import_commit(&db, &p.staging_id, UNGROUPED_UUID, &p.candidates, &[]);
        println!(
            "owner still open, staged_after_second_open={} commit={:?}",
            staged.exists(),
            r.as_ref().map(|v| v.ok_count)
        );
        assert_eq!(r.unwrap().ok_count, 1);
    }

    #[test]
    fn hreview_preexisting_file() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("db")).unwrap();
        let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let p = preview_replace(&db, tmp.path(), &["code-reviewer"]);
        let dir = db.backups_dir().join("pre-import-replace");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!(".backup-{}.tmp", p.staging_id));
        fs::write(&file, "QA sentinel").unwrap();
        let res = replace_batch(&db, &p).unwrap();
        assert_eq!(
            fetch_skills_by_state(&db, "active").unwrap()[0].package_hash,
            sk.package_hash
        );
        println!(
            "summary={:?} preexisting_file_survived={}",
            res.lines,
            file.exists()
        );
        assert_eq!(fs::read(&file).unwrap(), b"QA sentinel");
        assert!(archives(&db).is_empty());
    }

    #[test]
    fn hreview_move_storage() {
        use super::transfer::{migrate_storage_root, repair_from_backup, Repair};
        let tmp = tempdir().unwrap();
        let old = tmp.path().join("db");
        let db = Database::open(&old).unwrap();
        let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let p = preview_replace(&db, tmp.path(), &["code-reviewer"]);
        assert_eq!(replace_batch(&db, &p).unwrap().ok_count, 1);
        let file = Path::new(&archives(&db)[0]).to_owned();
        let new = tmp.path().join("new");
        migrate_storage_root(&db, new.to_str().unwrap()).unwrap();
        let relocated = new.join(file.strip_prefix(&old).unwrap());
        let path = archives(&db)[0].clone();
        fs::rename(&old, tmp.path().join("unmounted")).unwrap();
        let found = matches!(
            repair_from_backup(&db, &sk.package_hash).unwrap(),
            Repair::Restored
        );
        println!(
            "registered={} exists={} copied={} exists={} repair_found={}",
            path,
            Path::new(&path).exists(),
            relocated.display(),
            relocated.exists(),
            found
        );
        let restore = Database::open(&tmp.path().join("restore")).unwrap();
        restore_local_backup(&restore, relocated.to_str().unwrap(), "replace").unwrap();
        assert_eq!(
            fetch_skills_by_state(&restore, "active").unwrap()[0].package_hash,
            sk.package_hash
        );
        println!("manual restore from copied ZIP verified original hash");
        assert!(found);
    }

    #[test]
    fn hreview_process_exit() {
        use super::transfer::migrate_storage_root;
        use std::io::{BufRead, Write};
        use std::process::{Command, Stdio};
        const CHILD: &str = "SKILL_HUB_QA_IMPORT_CHILD";
        if let Some(path) = std::env::var_os(CHILD) {
            let root = Path::new(&path);
            let db = Database::open(&root.join("db")).unwrap();
            let p = preview_replace(&db, root, &["example"]);
            println!("READY={}", p.staging_id);
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_line(&mut String::new()).unwrap();
            return;
        }
        let tmp = tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "services::tests_gate_b::hreview_process_exit",
                "--nocapture",
            ])
            .env(CHILD, tmp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let id = std::io::BufReader::new(child.stdout.take().unwrap())
            .lines()
            .find_map(|line| line.unwrap().split_once("READY=").map(|(_, s)| s.to_owned()))
            .unwrap();
        let root = tmp.path().join("db");
        let db = Database::open(&root).unwrap();
        let staging = root.join("staging").join(format!("import-{id}"));
        assert!(staging.join("preview.json").is_file());
        assert!(super::transfer::import_cancel(&db, &id).is_err());
        let dest = tmp.path().join("new");
        assert!(migrate_storage_root(&db, dest.to_str().unwrap()).is_err());
        assert!(!dest.exists());
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(db.recover_interrupted_journal().unwrap(), 1);
        assert!(!staging.exists());
        assert_eq!(db.recover_interrupted_journal().unwrap(), 0);
        assert!(fetch_skills_by_state(&db, "active").unwrap().is_empty());
        let p = preview_replace(&db, tmp.path(), &["again"]);
        assert!(migrate_storage_root(&db, dest.to_str().unwrap()).is_err());
        super::transfer::import_cancel(&db, &p.staging_id).unwrap();
        migrate_storage_root(&db, dest.to_str().unwrap()).unwrap();
    }

    #[test]
    fn hreview_backup_registration_failure() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("db")).unwrap();
        let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let p = preview_replace(&db, tmp.path(), &["code-reviewer"]);
        db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER deny_temp BEFORE UPDATE OF payload_json ON op_journal
            WHEN json_extract(NEW.payload_json,'$.backup_temp') IS NOT NULL BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
        assert_eq!(replace_batch(&db, &p).unwrap().ok_count, 0);
        assert_eq!(
            fetch_skills_by_state(&db, "active").unwrap()[0].package_hash,
            sk.package_hash
        );
        assert!(archives(&db).is_empty());
        assert_eq!(
            fs::read_dir(db.backups_dir().join("pre-import-replace"))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn hreview_untrusted_temp() {
        use std::os::unix::fs::MetadataExt;
        for case in ["legacy", "replaced", "symlink"] {
            let tmp = tempdir().unwrap();
            let db = Database::open(tmp.path()).unwrap();
            let p = preview_replace(&db, tmp.path(), &["example"]);
            let id = p.staging_id;
            let dir = db.backups_dir().join("pre-import-replace");
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!(".backup-{id}.tmp"));
            fs::write(&path, "old").unwrap();
            let meta = path.metadata().unwrap();
            fs::rename(&path, dir.join("old")).unwrap();
            if case == "symlink" {
                std::os::unix::fs::symlink(dir.join("old"), &path).unwrap();
            } else {
                fs::write(&path, "new").unwrap();
            }
            db.conn.lock().unwrap().execute("UPDATE op_journal SET op_type='import_commit', payload_json=json_set(payload_json,'$.backup_temp',?2,'$.temp_dev',?3,'$.temp_ino',?4) WHERE operation_uuid=?1",
            rusqlite::params![id,path.to_str(),(case!="legacy").then_some(meta.dev()),(case!="legacy").then_some(meta.ino())]).unwrap();
            drop(db);
            let reopened = Database::open(tmp.path()).unwrap();
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                if case == "symlink" { "old" } else { "new" }
            );
            assert_eq!(
                reopened
                    .conn
                    .lock()
                    .unwrap()
                    .query_row(
                        "SELECT status FROM op_journal WHERE operation_uuid=?1",
                        [id],
                        |row| row.get::<_, String>(0)
                    )
                    .unwrap(),
                "needs_review"
            );
        }
    }

    #[test]
    fn hreview_migration_rollback_and_history() {
        use super::transfer::migrate_storage_with;
        use crate::core::db::{persist_root, read_root};
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("db");
        let b = tmp.path().join("b");
        let c = tmp.path().join("c");
        let db = Database::open(&a).unwrap();
        let (file, _) = create_local_backup(&db, db.backups_dir().to_str().unwrap(), "conflicts").unwrap();
        db.set_meta("conflict_archive_qa", file.to_str().unwrap())
            .unwrap();
        let original = fs::read(&file).unwrap();
        let paths = [
            ("manual", "manual", file.clone()),
            ("external", "pre-restore", tmp.path().join("outside.zip")),
            ("missing", "pre-restore", db.backups_dir().join("missing.zip")),
            (
                "historical",
                "conflicts",
                tmp.path().join("former/backups/old.zip"),
            ),
        ];
        fs::write(&paths[1].2, "external").unwrap();
        for (id, kind, path) in &paths {
            db.conn.lock().unwrap().execute("INSERT INTO local_backups(backup_id,kind,file_path,manifest_hash,created_at) VALUES (?1,?2,?3,'history','qa')",rusqlite::params![id,kind,path.to_str()]).unwrap();
        }
        let migrate = |dest: &Path| {
            migrate_storage_with(&db, dest.to_str().unwrap(), || Ok(()), || {
                persist_root(a.clone(), &db.root_path(), &a)
            })
        };
        fs::write(&file, "corrupted").unwrap();
        assert!(migrate(&b).is_err());
        fs::write(&file, &original).unwrap();
        assert!(migrate_storage_with(&db, b.to_str().unwrap(), || Ok(()), || persist_root(
            file.clone(),
            &db.root_path(),
            &a
        ))
        .is_err());
        assert_eq!(fs::read_dir(&b).unwrap().count(), 0);
        assert_eq!(db.root_path(), a);
        assert_eq!(read_root(a.clone()).unwrap(), a);
        migrate(&b).unwrap();
        migrate(&c).unwrap();
        drop(db);
        let root = read_root(a.clone()).unwrap();
        assert_eq!(root, c.canonicalize().unwrap());
        let reopened = Database::open(&root).unwrap();
        let expected = root.join("backups").join(file.file_name().unwrap());
        assert_eq!(
            reopened.get_meta("conflict_archive_qa").unwrap().unwrap(),
            expected.to_str().unwrap()
        );
        assert_eq!(fs::read(expected).unwrap(), original);
        for (id, _, path) in paths {
            assert_eq!(
                reopened
                    .conn
                    .lock()
                    .unwrap()
                    .query_row(
                        "SELECT file_path FROM local_backups WHERE backup_id=?1",
                        [id],
                        |row| row.get::<_, String>(0)
                    )
                    .unwrap(),
                path.to_str().unwrap()
            );
        }
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(
            Database::open(&a)
                .unwrap()
                .get_meta("conflict_archive_qa")
                .unwrap()
                .unwrap(),
            file.to_str().unwrap()
        );
    }

    #[test]
    fn hreview_managed_archives() {
        use sha2::{Digest, Sha256};
        use std::io::Write;
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        for kind in [
            "pre-restore",
            "pre-cloud-download",
            "pre_upstream_update",
            "conflict-metadata",
        ] {
            let mut dir = db.backups_dir();
            if kind == "pre_upstream_update" {
                dir.push("pre-upstream-update");
            }
            create_local_backup(&db, dir.to_str().unwrap(), kind).unwrap();
        }
        let dir = db.backups_dir().join("pre-update");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("installed.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&file).unwrap());
        zip.start_file("SKILL.md", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"original").unwrap();
        zip.finish().unwrap();
        let hash = hex::encode(Sha256::digest(b"SKILL.mdoriginal"));
        db.conn.lock().unwrap().execute("INSERT INTO local_backups(backup_id,kind,file_path,manifest_hash,created_at,related_entity,pinned_by_journal) VALUES ('installed','pre_update',?1,?2,'qa','example',1)",rusqlite::params![file.to_str(),hash]).unwrap();
        let rows = || {
            db.conn.lock().unwrap().prepare("SELECT backup_id,kind,file_path,manifest_hash,created_at,related_entity,pinned_by_journal FROM local_backups ORDER BY backup_id").unwrap()
            .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,i64>(6)?))).unwrap().collect::<Result<Vec<_>,_>>().unwrap()
        };
        let mut expected = rows();
        assert_eq!(expected.len(), 5);
        super::transfer::migrate_storage_root(&db, b.to_str().unwrap()).unwrap();
        for row in &mut expected {
            let dest = db.root_path().join(Path::new(&row.2).strip_prefix(&a).unwrap());
            assert_eq!(fs::read(&dest).unwrap(), fs::read(&row.2).unwrap());
            row.2 = dest.to_str().unwrap().to_string();
        }
        assert_eq!(rows(), expected);
    }

    #[test]
    fn qa_j_rollback_foreign() {
        use super::transfer::migrate_storage_with;
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let external = b.join("backups/user-created.txt");
        let err = migrate_storage_with(&db, b.to_str().unwrap(), || Ok(()), || {
            // An independent writer adds a file after publication, before pointer activation.
            fs::write(&external, b"independent").unwrap();
            assert!(external.exists());
            println!("external_before=true");
            let blocked = tmp.path().join("not-a-dir");
            fs::write(&blocked, "block pointer write").unwrap();
            crate::core::db::persist_root(blocked, &db.root_path(), &a)
        })
        .unwrap_err();
        println!(
            "activate_error={err} original_active={} external_after={} dest_empty={}",
            db.root_path() == a,
            external.exists(),
            fs::read_dir(&b).unwrap().next().is_none()
        );
        assert_eq!(db.root_path(), a);
        assert_eq!(fs::read(&external).unwrap(), b"independent");
    }

    #[test]
    fn qa_j_missing_preview() {
        use super::transfer::{import_cancel, migrate_storage_root};
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let p = preview_replace(&db, tmp.path(), &["example"]);
        let path = a.join("staging").join(format!("import-{}", p.staging_id));
        fs::remove_dir_all(&path).unwrap();
        let cancel = import_cancel(&db, &p.staging_id);
        let commit = import_commit(&db, &p.staging_id, UNGROUPED_UUID, &p.candidates, &[]);
        let recovery = db.recover_interrupted_journal().unwrap();
        let status: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT status FROM op_journal WHERE operation_uuid=?1",
                [p.staging_id],
                |r| r.get(0),
            )
            .unwrap();
        let result = migrate_storage_root(&db, b.to_str().unwrap());
        println!(
            "cancel={cancel:?} commit_ok={} recovered={recovery} journal={status} migration={result:?}",
            commit.is_ok()
        );
        assert!(cancel.is_ok() && commit.is_err());
        assert_eq!(status, "completed");
        assert!(result.is_ok(), "owner stuck after staging removed");
    }

    #[test]
    fn qa_j_zip_payload() {
        use super::transfer::migrate_storage_root;
        use std::io::{Read, Write};
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let p = preview_replace(&db, tmp.path(), &["code-reviewer"]);
        assert_eq!(replace_batch(&db, &p).unwrap().ok_count, 1);
        let file = Path::new(&archives(&db)[0]).to_owned();
        let original = fs::read(&file).unwrap();
        let (other, _) = create_local_backup(&db, db.backups_dir().to_str().unwrap(), "pre-restore").unwrap();
        let good = fs::read(&other).unwrap();
        for issue in ["changed", "missing"] {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&original)).unwrap();
            let mut zip = zip::ZipWriter::new(fs::File::create(&file).unwrap());
            let mut changed = false;
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i).unwrap();
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).unwrap();
                if entry.name().ends_with("/SKILL.md") {
                    changed = true;
                    if issue == "missing" {
                        continue;
                    }
                    bytes.extend(b"changed");
                }
                zip.start_file(
                    entry.name(),
                    zip::write::SimpleFileOptions::default()
                        .unix_permissions(entry.unix_mode().unwrap_or(0o644)),
                )
                .unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap();
            assert!(changed);
            let error = migrate_storage_root(&db, b.to_str().unwrap()).unwrap_err();
            println!("{issue}: {error}");
            assert!(error
                .message
                .contains(file.file_name().unwrap().to_str().unwrap()));
            if issue == "changed" {
                assert!(error.message.contains("Checksum"));
            }
            assert_eq!(db.root_path(), a);
            assert_eq!(fs::read(&other).unwrap(), good);
            assert_eq!(archives(&db), [file.to_str().unwrap()]);
            assert_eq!(fs::read_dir(&b).unwrap().count(), 0);
        }
        fs::write(file, original).unwrap();
        migrate_storage_root(&db, b.to_str().unwrap()).unwrap();
    }

    #[test]
    fn k1_rollback_preserves_changed_entries() {
        use super::transfer::migrate_storage_with;
        use crate::core::error::AppError;
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let db = Database::open(&a).unwrap();
        let source = db.backups_dir().join("nested/deep");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("old"), "original").unwrap();
        fs::write(source.join("owned"), "owned").unwrap();
        for mode in ["edited", "replaced", "link", "added", "clean", "uncertain"] {
            let b = tmp.path().join(mode);
            let dir = b.join("backups/nested/deep");
            let file = dir.join("old");
            let result = migrate_storage_with(&db, b.to_str().unwrap(), || Ok(()), || {
                match mode {
                    "edited" => fs::write(&file, "modified")?,
                    "replaced" => {
                        fs::rename(&file, tmp.path().join("saved"))?;
                        fs::write(&file, "original")?;
                    }
                    "link" => {
                        fs::rename(&dir, tmp.path().join("moved"))?;
                        std::os::unix::fs::symlink(&source, &dir)?;
                    }
                    "added" => fs::write(dir.join("new"), "independent")?,
                    "uncertain" => return Err(AppError::conflict("ROOT_UNCERTAIN", "QA", "QA", None)),
                    _ => {}
                }
                Err(AppError::validation("QA watcher activation failure"))
            });
            assert!(result.is_err());
            assert_eq!(db.root_path(), a);
            assert_eq!(fs::read(source.join("old")).unwrap(), b"original");
            match mode {
                "edited" => assert_eq!(fs::read(&file).unwrap(), b"modified"),
                "replaced" => assert_eq!(fs::read(&file).unwrap(), b"original"),
                "link" => assert!(dir.is_symlink() && source.join("owned").is_file()),
                "added" => assert_eq!(fs::read(dir.join("new")).unwrap(), b"independent"),
                "uncertain" => assert!(b.join("skill_manager.db").is_file() && file.is_file()),
                _ => assert_eq!(fs::read_dir(b).unwrap().count(), 0),
            }
        }
    }

    #[test]
    fn k2_lost_or_replaced_preview_and_sql_retry() {
        use super::transfer::{import_cancel, migrate_storage_root};
        for mode in ["missing", "replaced", "symlink", "denied", "commit"] {
            let tmp = tempdir().unwrap();
            let a = tmp.path().join("a");
            let db = Database::open(&a).unwrap();
            let p = preview_replace(&db, tmp.path(), &["example"]);
            let id = &p.staging_id;
            let path = a.join("staging").join(format!("import-{id}"));
            let status = || {
                db.conn
                    .lock()
                    .unwrap()
                    .query_row(
                        "SELECT status FROM op_journal WHERE operation_uuid=?1",
                        [id],
                        |r| r.get::<_, String>(0),
                    )
                    .unwrap()
            };
            fs::rename(&path, tmp.path().join("old")).unwrap();
            if mode == "replaced" || mode == "symlink" {
                if mode == "replaced" {
                    fs::create_dir(&path).unwrap();
                } else {
                    std::os::unix::fs::symlink(tmp.path().join("old"), &path).unwrap();
                }
                fs::write(path.join("sentinel"), "keep").unwrap();
            }
            if mode == "denied" {
                db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER deny_end BEFORE UPDATE ON op_journal BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
                assert!(import_cancel(&db, id).is_err());
                assert_eq!(status(), "running");
                assert!(migrate_storage_root(&db, tmp.path().join("blocked").to_str().unwrap()).is_err());
                db.conn
                    .lock()
                    .unwrap()
                    .execute_batch("DROP TRIGGER deny_end")
                    .unwrap();
            }
            if mode == "commit" {
                assert!(import_commit(&db, id, UNGROUPED_UUID, &p.candidates, &[]).is_err());
                assert!(fetch_skills_by_state(&db, "active").unwrap().is_empty());
                assert_eq!(status(), "recovered_interrupted");
            } else {
                import_cancel(&db, id).unwrap();
                import_cancel(&db, id).unwrap();
                if mode == "replaced" || mode == "symlink" {
                    assert_eq!(status(), "needs_review");
                    assert_eq!(fs::read(path.join("sentinel")).unwrap(), b"keep");
                } else {
                    assert_eq!(status(), "completed");
                }
            }
            migrate_storage_root(&db, tmp.path().join("b").to_str().unwrap()).unwrap();
        }
    }

    #[test]
    fn k2_cancel_commit_race() {
        use super::transfer::import_cancel;
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("db")).unwrap();
        let p = preview_replace(&db, tmp.path(), &["example"]);
        let barrier = std::sync::Barrier::new(2);
        let committed = std::thread::scope(|scope| {
            let cancel = scope.spawn(|| {
                barrier.wait();
                import_cancel(&db, &p.staging_id)
            });
            barrier.wait();
            let commit = import_commit(&db, &p.staging_id, UNGROUPED_UUID, &p.candidates, &[]);
            let cancelled = cancel.join().unwrap();
            assert!(cancelled.is_ok() || commit.is_ok());
            commit.is_ok()
        });
        assert_eq!(
            fetch_skills_by_state(&db, "active").unwrap().len(),
            usize::from(committed)
        );
        let row = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT op_type,status FROM op_journal WHERE operation_uuid=?1",
                [p.staging_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .unwrap();
        assert_eq!(
            row.0,
            if committed {
                "import_commit"
            } else {
                "import_cancel"
            }
        );
        assert_eq!(row.1, "completed");
    }

    #[test]
    fn l1_lost_owner_after_cleanup_failure() {
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let p = preview_replace(&db, tmp.path(), &["example"]);
        let id = &p.staging_id;
        fs::remove_file(a.join("staging").join(format!("import-{id}/preview.json"))).unwrap();
        db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER deny_cleanup BEFORE UPDATE ON op_journal WHEN NEW.status='cleanup' BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
        assert!(import_commit(&db, id, UNGROUPED_UUID, &p.candidates, &[]).is_err());
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER deny_cleanup")
            .unwrap();
        let status: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT op_type||'/'||status FROM op_journal WHERE operation_uuid=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        let retry1 = super::transfer::import_cancel(&db, id);
        let retry2 = super::transfer::import_cancel(&db, id);
        let p2 = preview_replace(&db, tmp.path(), &["next"]);
        super::transfer::import_cancel(&db, &p2.staging_id).unwrap();
        let migration = super::transfer::migrate_storage_root(&db, b.to_str().unwrap());
        assert_eq!(status, "import_commit/running");
        assert_eq!(retry1.unwrap_err().code, "IMPORT_NOT_OWNED");
        assert_eq!(retry2.unwrap_err().code, "IMPORT_NOT_OWNED");
        assert!(migration.is_ok());
        drop(db);
        for _ in 0..2 {
            let reopened = Database::open(&b).unwrap();
            let status: String = reopened.conn.lock().unwrap().query_row(
                "SELECT status FROM op_journal WHERE operation_uuid=?1", [id], |r| r.get(0),
            ).unwrap();
            assert_eq!(status, "recovered_interrupted");
            assert!(!a.join("staging").join(format!("import-{id}")).exists());
        }
    }

    #[test]
    fn l2_missing_backups_without_managed_zip() {
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let p = preview_replace(&db, tmp.path(), &["example"]);
        assert_eq!(
            import_commit(&db, &p.staging_id, UNGROUPED_UUID, &p.candidates, &[])
                .unwrap()
                .ok_count,
            1
        );
        let skill = fetch_skills_by_state(&db, "active").unwrap().remove(0);
        let workspace = db.get_meta("workspace_uuid").unwrap().unwrap();
        fs::remove_dir(db.backups_dir()).unwrap();
        super::transfer::migrate_storage_root(&db, b.to_str().unwrap()).unwrap();
        assert!(b.join("backups").is_dir());
        assert_eq!(db.get_meta("workspace_uuid").unwrap().unwrap(), workspace);
        drop(db);
        let reopened = Database::open(&b).unwrap();
        let moved = fetch_skills_by_state(&reopened, "active")
            .unwrap()
            .remove(0);
        assert_eq!(moved.skill_uuid, skill.skill_uuid);
        assert_eq!(moved.package_hash, skill.package_hash);
        assert!(!a.join("backups").exists());
    }

    #[test]
    fn l2_missing_referenced_backups_and_invalid_sources_are_blocked() {
        for mode in ["missing", "symlink", "file", "packages", "denied"] {
            let tmp = tempdir().unwrap();
            let a = tmp.path().join("a");
            let b = tmp.path().join("b");
            let db = Database::open(&a).unwrap();
            let dir = db.backups_dir();
            let (file, _) = create_local_backup(&db, dir.to_str().unwrap(), "pre-restore").unwrap();
            let saved = tmp.path().join("safe");
            fs::rename(&dir, &saved).unwrap();
            match mode {
                "symlink" => std::os::unix::fs::symlink(&saved, &dir).unwrap(),
                "file" => fs::write(&dir, "keep").unwrap(),
                "packages" => {
                    fs::rename(&saved, &dir).unwrap();
                    fs::rename(a.join("packages"), tmp.path().join("packages")).unwrap();
                }
                "denied" => {
                    fs::rename(&saved, &dir).unwrap();
                    fs::set_permissions(&dir, fs::Permissions::from_mode(0)).unwrap();
                    // Privileged test runners may still read a mode-000 directory.
                    if fs::read_dir(&dir).is_ok() {
                        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
                        continue;
                    }
                }
                _ => {}
            }
            let result = super::transfer::migrate_storage_root(&db, b.to_str().unwrap());
            if mode == "denied" {
                fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
            }
            assert!(result.is_err(), "{mode}");
            assert_eq!(db.root_path(), a);
            assert!(!b.join("skill_manager.db").exists());
            let registered: String = db
                .conn
                .lock()
                .unwrap()
                .query_row("SELECT file_path FROM local_backups", [], |r| r.get(0))
                .unwrap();
            assert_eq!(registered, file.to_str().unwrap());
        }
    }

    #[test]
    fn l3_recheck_before_persist_preserves_source_and_external_writes() {
        for mode in ["edit", "replace", "remove", "parent"] {
            let tmp = tempdir().unwrap();
            let a = tmp.path().join("a");
            let b = tmp.path().join("b");
            let db = Database::open(&a).unwrap();
            let (file, _) =
                create_local_backup(&db, db.backups_dir().to_str().unwrap(), "pre-restore").unwrap();
            let target = b.join("backups").join(file.file_name().unwrap());
            let original = fs::read(&file).unwrap();
            let mut edited = original.clone();
            edited[0] ^= 1;
            let result = super::transfer::migrate_storage_with(
                &db,
                b.to_str().unwrap(),
                || {
                    match mode {
                        "edit" => fs::write(&target, &edited)?,
                        "replace" => {
                            fs::rename(&target, tmp.path().join("original"))?;
                            fs::write(&target, &original)?;
                        }
                        "remove" => fs::remove_file(&target)?,
                        _ => {
                            fs::rename(b.join("backups"), tmp.path().join("saved"))?;
                            std::os::unix::fs::symlink(tmp.path().join("saved"), b.join("backups"))?;
                        }
                    }
                    Ok(())
                },
                || panic!("unexpected pointer write for {mode}"),
            );
            assert!(result
                .unwrap_err()
                .message
                .contains("Bản sao lưu đã thay đổi"));
            assert_eq!(db.root_path(), a);
            assert_eq!(crate::core::db::read_root(a.clone()).unwrap(), a);
            let registered: String = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT file_path FROM local_backups WHERE kind='pre-restore'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(registered, file.to_str().unwrap());
            assert_eq!(fs::read(&file).unwrap(), original);
            match mode {
                "edit" => assert_eq!(fs::read(&target).unwrap(), edited),
                "remove" => assert!(!target.exists()),
                _ => assert_eq!(fs::read(&target).unwrap(), original),
            }
            let other = Database::open(&tmp.path().join("restore")).unwrap();
            restore_local_backup(&other, &registered, "replace").unwrap();
        }
    }

    #[test]
    fn m2_loss_survives_restart_new_archives_and_failed_activation() {
        use super::transfer::{migrate_storage_root, migrate_storage_with};
        use crate::core::db::MISSING_BACKUPS;
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let dir = db.backups_dir();
        let archive = |db: &Database, kind| {
            create_local_backup(db, dir.to_str().unwrap(), kind)
                .unwrap()
                .0
        };
        let first = archive(&db, "pre-restore");
        let second = archive(&db, "pre-cloud-download");
        let saved = tmp.path().join("offline");
        fs::rename(&dir, &saved).unwrap();
        drop(db);
        let db = Database::open(&a).unwrap();
        let guard = db.get_meta(MISSING_BACKUPS).unwrap().unwrap();
        let new_zip = archive(&db, "pre-restore");
        assert_ne!(first, new_zip);
        drop(db);
        let db = Database::open(&a).unwrap();
        let records = |db: &Database| {
            let conn = db.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT backup_id,kind,manifest_hash,file_path FROM local_backups ORDER BY backup_id",
            ).unwrap();
            let rows = stmt.query_map([], |row| Ok((
                row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?,
                std::path::PathBuf::from(row.get::<_, String>(3)?),
            ))).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        let original = records(&db);
        assert_eq!(original.len(), 3);
        let migrate = || migrate_storage_root(&db, b.to_str().unwrap());
        assert!(migrate().is_err());
        fs::copy(saved.join(first.file_name().unwrap()), &first).unwrap();
        assert!(migrate().is_err());
        fs::write(&second, "invalid ZIP").unwrap();
        assert!(migrate().is_err());
        fs::copy(saved.join(second.file_name().unwrap()), &second).unwrap();
        assert!(migrate_storage_with(
            &db,
            b.to_str().unwrap(),
            || Ok(()),
            || Err(crate::core::error::AppError::validation("QA activation"))
        )
        .is_err());
        assert_eq!(db.root_path(), a);
        assert_eq!(db.get_meta(MISSING_BACKUPS).unwrap().unwrap(), guard);
        migrate().unwrap();
        drop(db);
        fs::rename(a, tmp.path().join("old")).unwrap();
        let db = Database::open(&b).unwrap();
        assert!(db.get_meta(MISSING_BACKUPS).unwrap().is_none());
        let restored = Database::open(&tmp.path().join("restore")).unwrap();
        let moved = records(&db);
        assert_eq!(moved.len(), original.len());
        for ((id, kind, hash, zip), (next_id, next_kind, next_hash, path)) in
            original.into_iter().zip(moved)
        {
            assert_eq!((id, kind, hash), (next_id, next_kind, next_hash));
            assert_eq!(path, db.backups_dir().canonicalize().unwrap().join(zip.file_name().unwrap()));
            restore_local_backup(&restored, path.to_str().unwrap(), "replace").unwrap();
        }
    }

    #[test]
    fn m2_no_retroactive_guard_for_legacy_empty_folder() {
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let db = Database::open(&a).unwrap();
        let dir = db.backups_dir();
        let (file, _) = create_local_backup(&db, dir.to_str().unwrap(), "pre-restore").unwrap();
        drop(db);
        fs::remove_file(&file).unwrap();
        let db = Database::open(&a).unwrap();
        assert!(db
            .get_meta(crate::core::db::MISSING_BACKUPS)
            .unwrap()
            .is_none());
        super::transfer::migrate_storage_root(&db, tmp.path().join("b").to_str().unwrap()).unwrap();
        let saved: String = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT file_path FROM local_backups", [], |r| r.get(0))
            .unwrap();
        assert_eq!(Path::new(&saved), file);
    }

    #[test]
    fn m2_guard_write_failure_and_live_recreation() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("a")).unwrap();
        let dir = db.backups_dir();
        create_local_backup(&db, dir.to_str().unwrap(), "pre-restore").unwrap();
        fs::rename(&dir, tmp.path().join("lost")).unwrap();
        db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER deny_guard BEFORE INSERT ON app_meta WHEN NEW.key='missing_managed_backups' BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
        let backup = || create_local_backup(&db, dir.to_str().unwrap(), "pre-cloud-download");
        assert!(backup().is_err());
        assert!(!dir.exists());
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER deny_guard")
            .unwrap();
        backup().unwrap();
        assert!(
            super::transfer::migrate_storage_root(&db, tmp.path().join("b").to_str().unwrap()).is_err()
        );
    }

    #[test]
    fn m3_final_sql_failure_then_activation_failure_keeps_recovery() {
        use super::transfer::{migrate_storage_root, migrate_storage_with};
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let p = preview_replace(&db, tmp.path(), &["example"]);
        let id = &p.staging_id;
        db.conn.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER deny_cleanup BEFORE UPDATE ON op_journal
             WHEN NEW.status='cleanup' BEGIN SELECT RAISE(ABORT,'qa'); END;"
        ).unwrap();
        fs::remove_file(a.join("staging").join(format!("import-{id}/preview.json"))).unwrap();
        assert!(import_commit(&db, id, UNGROUPED_UUID, &p.candidates, &[]).is_err());
        db.conn.lock().unwrap().execute_batch(
            "DROP TRIGGER deny_cleanup;
             CREATE TEMP TRIGGER deny_final BEFORE UPDATE ON op_journal
             WHEN NEW.status='recovered_interrupted' BEGIN SELECT RAISE(ABORT,'qa'); END;"
        ).unwrap();
        let status = || db.conn.lock().unwrap().query_row(
            "SELECT status FROM op_journal WHERE operation_uuid=?1", [id], |r| r.get::<_,String>(0),
        ).unwrap();
        assert!(migrate_storage_root(&db, b.to_str().unwrap()).is_err());
        assert_eq!(status(), "cleanup");
        assert!(!b.join("skill_manager.db").exists());
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER deny_final").unwrap();
        let failed = migrate_storage_with(&db, b.to_str().unwrap(), || Ok(()), || {
            Err(crate::core::error::AppError::validation("QA activation"))
        });
        assert_eq!(failed.unwrap_err().message, "QA activation");
        assert_eq!(status(), "recovered_interrupted");
        assert_eq!(db.root_path(), a);
        migrate_storage_root(&db, b.to_str().unwrap()).unwrap();
        assert_eq!(status(), "recovered_interrupted");
    }

    #[test]
    fn m3_unverified_staging_blocks_repeated_moves_and_preserves_other_journals() {
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let p = preview_replace(&db, tmp.path(), &["example"]);
        let id = &p.staging_id;
        let path = a.join("staging").join(format!("import-{id}"));
        let saved = tmp.path().join("saved");
        fs::rename(&path, &saved).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("foreign"), "keep").unwrap();
        drop(db);
        let db = Database::open(&a).unwrap();
        let unrelated = a.join("staging/other");
        fs::create_dir(&unrelated).unwrap();
        db.conn.lock().unwrap().execute("INSERT INTO op_journal(operation_uuid,op_type,status,staging_path,payload_json,started_at) VALUES ('qa','other','running',?1,'{}','qa')",[unrelated.to_str()]).unwrap();
        let migrate = || super::transfer::migrate_storage_root(&db, b.to_str().unwrap());
        for _ in 0..2 {
            assert!(migrate().is_err());
            assert_eq!(fs::read(path.join("foreign")).unwrap(), b"keep");
            assert!(!b.join("skill_manager.db").exists());
        }
        fs::rename(&path, tmp.path().join("foreign")).unwrap();
        fs::rename(&saved, &path).unwrap();
        let lock = crate::core::db::storage_gate(&path, true).unwrap();
        assert!(migrate().is_err());
        drop(lock);
        migrate().unwrap();
        assert!(unrelated.exists());
        assert!(!path.exists());
        let status: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT status FROM op_journal WHERE operation_uuid='qa'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "running");
    }

    #[test]
    fn n2_only_previously_observed_absences_are_exempt() {
        use super::transfer::migrate_storage_root;
        use crate::core::db::{MISSING_BACKUPS, PRIOR_ABSENCES};
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let db = Database::open(&a).unwrap();
        let dir = db.backups_dir();
        let backup = |d: &Database| {
            create_local_backup(d, dir.to_str().unwrap(), "pre-restore")
                .unwrap()
                .0
        };
        let old = backup(&db);
        fs::remove_file(&old).unwrap();
        drop(db);
        let db = Database::open(&a).unwrap();
        let current = backup(&db);
        assert_ne!(current, old);
        let saved = tmp.path().join("saved");
        fs::rename(&dir, &saved).unwrap();
        drop(db);
        let db = Database::open(&a).unwrap();
        let required = db.get_meta(MISSING_BACKUPS).unwrap().unwrap();
        assert!(required.contains(current.to_str().unwrap()));
        assert!(!required.contains(old.to_str().unwrap()));
        assert!(migrate_storage_root(&db, b.to_str().unwrap()).is_err());
        fs::copy(saved.join(current.file_name().unwrap()), &current).unwrap();
        migrate_storage_root(&db, b.to_str().unwrap()).unwrap();
        for key in [PRIOR_ABSENCES, MISSING_BACKUPS] {
            assert!(db.get_meta(key).unwrap().is_none());
        }
        let moved = b.canonicalize().unwrap().join("backups").join(current.file_name().unwrap());
        assert_eq!(fs::read(&current).unwrap(), fs::read(&moved).unwrap());
        for file in [old, moved] {
            assert!(db
                .conn
                .lock()
                .unwrap()
                .prepare("SELECT 1 FROM local_backups WHERE file_path=?1")
                .unwrap()
                .exists([file.to_str().unwrap()])
                .unwrap());
        }
    }

    #[test]
    fn n2_returned_file_is_protected_again() {
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let db = Database::open(&a).unwrap();
        let dir = db.backups_dir();
        let (path, _) = create_local_backup(&db, dir.to_str().unwrap(), "pre-restore").unwrap();
        let saved = tmp.path().join("saved");
        fs::rename(&path, &saved).unwrap();
        db.ensure_backups_dir().unwrap();
        fs::rename(saved, path).unwrap();
        db.ensure_backups_dir().unwrap();
        fs::rename(dir, tmp.path().join("lost")).unwrap();
        assert!(
            super::transfer::migrate_storage_root(&db, tmp.path().join("b").to_str().unwrap()).is_err()
        );
    }

    #[test]
    fn n3_missing_preview_requires_matching_workspace_and_no_temp() {
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let db = Database::open(&a).unwrap();
        let id = preview_replace(&db, tmp.path(), &["demo"]).staging_id;
        let path = a.join(format!("staging/import-{id}"));
        fs::remove_dir_all(&path).unwrap();
        let b = tmp.path().join("b");
        let migrate = |db: &Database| super::transfer::migrate_storage_root(db, b.to_str().unwrap());
        assert!(migrate(&db).is_err());
        drop(db);
        let db = Database::open(&a).unwrap();
        let work = db.get_meta("workspace_uuid").unwrap().unwrap();
        let set = |w: &str| {
            db.conn.lock().unwrap().execute("UPDATE op_journal SET payload_json=json_set(payload_json,'$.workspace',?1) WHERE operation_uuid=?2",[w,&id]).unwrap()
        };
        set("wrong");
        assert!(migrate(&db).is_err());
        set(&work);
        let temp = db
            .backups_dir()
            .join("pre-import-replace")
            .join(format!(".backup-{id}.tmp"));
        fs::create_dir_all(temp.parent().unwrap()).unwrap();
        fs::write(&temp, b"foreign").unwrap();
        assert!(migrate(&db).is_err());
        assert_eq!(fs::read(&temp).unwrap(), b"foreign");
        fs::remove_file(temp).unwrap();
        migrate(&db).unwrap();
        assert!(db.conn.lock().unwrap().prepare("SELECT 1 FROM op_journal WHERE operation_uuid=?1 AND staging_path=?2 AND status='needs_review' AND ended_at IS NOT NULL").unwrap().exists([id.as_str(),path.to_str().unwrap()]).unwrap());
    }

    #[test]
    fn n3_foreign_commit_requires_move_evidence_and_leaves_source_alone() {
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().canonicalize().unwrap().join("b");
        let db = Database::open(&b).unwrap();
        let id = preview_replace(&db, tmp.path(), &["demo"]).staging_id;
        let local = b.join(format!("staging/import-{id}"));
        let old = a.join(format!("staging/import-{id}"));
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::rename(local, &old).unwrap();
        let original = fs::read(old.join("preview.json")).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE op_journal SET op_type='import_commit',staging_path=?1 WHERE operation_uuid=?2",
                [old.to_str().unwrap(), &id],
            )
            .unwrap();
        drop(db);
        let db = Database::open(&b).unwrap();
        let migrate =
            || super::transfer::migrate_storage_root(&db, tmp.path().join("c").to_str().unwrap());
        assert!(migrate().is_err());
        db.append_log("storage", "Đổi thư mục lưu trữ",
            &format!("Đã chuyển thư mục thư viện sang {}", b.display())).unwrap();
        migrate().unwrap();
        assert_eq!(fs::read(old.join("preview.json")).unwrap(), original);
        assert!(db.conn.lock().unwrap().prepare("SELECT 1 FROM op_journal WHERE operation_uuid=?1 AND status='needs_review' AND ended_at IS NOT NULL").unwrap().exists([id]).unwrap());
    }

    #[test]
    fn n_linked_backups_allow_library_but_block_io() {
        use super::transfer::{migrate_storage_root, repair_from_backup, Repair};
        use std::os::unix::fs::symlink;
        let tmp = tempdir().unwrap();
        let a = tmp.path().join("a");
        let db = Database::open(&a).unwrap();
        let p = preview_replace(&db, tmp.path(), &["demo"]);
        replace_batch(&db, &p).unwrap();
        let dir = db.backups_dir();
        let (file, _) = create_local_backup(&db, dir.to_str().unwrap(), "pre-restore").unwrap();
        let bytes = fs::read(&file).unwrap();
        drop(db);
        let saved = tmp.path().join("saved");
        fs::rename(&dir, &saved).unwrap();
        symlink(&saved, &dir).unwrap();
        let db = Database::open(&a).unwrap();
        let skills = fetch_skills_by_state(&db, "active").unwrap();
        assert_eq!(skills.len(), 1);
        assert!(restore_local_backup(&db, file.to_str().unwrap(), "merge").is_err());
        assert!(matches!(
            repair_from_backup(&db, &skills[0].package_hash).unwrap(),
            Repair::Unverified(_)
        ));
        assert!(create_local_backup(&db, dir.to_str().unwrap(), "pre-restore").is_err());
        assert!(import_inspect(&db, &[file.to_str().unwrap().into()]).is_err());
        assert!(migrate_storage_root(&db, tmp.path().join("b").to_str().unwrap()).is_err());
        assert_eq!(fs::read_dir(&saved).unwrap().count(), 1);
        assert_eq!(
            fs::read(saved.join(file.file_name().unwrap())).unwrap(),
            bytes
        );
        create_local_backup(&db, tmp.path().join("external").to_str().unwrap(), "manual").unwrap();
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        let child = dir.join("pre-upstream-update");
        symlink(&saved, &child).unwrap();
        assert!(create_local_backup(&db, child.to_str().unwrap(), "pre_upstream_update").is_err());
        assert_eq!(fs::read_dir(&saved).unwrap().count(), 1);
        drop(db);
        fs::remove_file(child).unwrap();
        fs::remove_dir(&dir).unwrap();
        symlink(tmp.path().join("absent"), &dir).unwrap();
        let db = Database::open(&a).unwrap();
        assert!(db.ensure_backups_dir().is_err());
        assert!(!tmp.path().join("absent").exists());
    }

    #[test]
    fn o1_restore_required_before_accepting_separate_absence() {
        use super::transfer::{migrate_storage_root, migrate_storage_with};
        use crate::core::db::{MISSING_BACKUPS, PRIOR_ABSENCES};
        for second_loss in [false, true] {
            let tmp = tempdir().unwrap();
            let a = tmp.path().join("a");
            let b = tmp.path().join("b");
            let db = Database::open(&a).unwrap();
            let dir = db.backups_dir();
            let (x, _) = create_local_backup(&db, dir.to_str().unwrap(), "pre-restore").unwrap();
            let saved = tmp.path().join("saved");
            fs::rename(&dir, &saved).unwrap();
            drop(db);
            let db = Database::open(&a).unwrap();
            let (y, _) = create_local_backup(&db, dir.to_str().unwrap(), "pre-cloud-download").unwrap();
            let original = fs::read(saved.join(x.file_name().unwrap())).unwrap();
            fs::write(&x, &original).unwrap();
            drop(db);
            let db = Database::open(&a).unwrap();
            let guard = db.get_meta(MISSING_BACKUPS).unwrap();
            assert!(guard.is_some());
            let y_copy = tmp.path().join("y.zip");
            fs::rename(&y, &y_copy).unwrap();
            drop(db);
            let db = Database::open(&a).unwrap();
            let migrate = || migrate_storage_root(&db, b.to_str().unwrap());
            fs::write(&x, "broken").unwrap();
            assert!(migrate().is_err());
            fs::write(&x, &original).unwrap();
            let mut attempted = false;
            assert!(migrate_storage_with(
                &db,
                b.to_str().unwrap(),
                || Ok(()),
                || {
                    attempted = true;
                    Err(crate::core::error::AppError::validation("QA"))
                }
            )
            .is_err());
            assert!(attempted);
            assert_eq!(db.root_path(), a);
            assert_eq!(db.get_meta(MISSING_BACKUPS).unwrap(), guard);
            assert_eq!(db.get_meta(PRIOR_ABSENCES).unwrap(), None);
            if second_loss {
                fs::rename(&dir, tmp.path().join("lost-again")).unwrap();
                assert!(migrate().is_err());
                db.ensure_backups_dir().unwrap();
                fs::write(&x, &original).unwrap();
                assert!(migrate().is_err());
                fs::rename(y_copy, &y).unwrap();
            }
            migrate().unwrap();
            assert_eq!(db.get_meta(MISSING_BACKUPS).unwrap(), None);
            let moved_x = db.backups_dir().join(x.file_name().unwrap());
            assert_eq!(fs::read(&moved_x).unwrap(), original);
            let expected_y = if second_loss {
                db.backups_dir().join(y.file_name().unwrap())
            } else {
                y
            };
            assert_eq!(expected_y.exists(), second_loss);
            let conn = db.conn.lock().unwrap();
            for file in [moved_x, expected_y] {
                assert!(conn
                    .prepare("SELECT 1 FROM local_backups WHERE file_path=?1")
                    .unwrap()
                    .exists([file.to_str().unwrap()])
                    .unwrap());
            }
        }
    }

    #[test]
    fn o2_aliases_preserve_external_destination_and_repair_fallback() {
        use super::transfer::{repair_from_backup, Repair};
        use std::os::unix::fs::symlink;
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let preview = preview_replace(&db, tmp.path(), &["demo"]);
        replace_batch(&db, &preview).unwrap();
        let skill = fetch_skills_by_state(&db, "active").unwrap().remove(0);
        let dir = db.backups_dir();
        let external = tmp.path().join("external");
        let (zip, hash) = create_local_backup(&db, external.to_str().unwrap(), "manual").unwrap();
        let content = fs::read(&zip).unwrap();
        let child = dir.join("pre-update");
        symlink(&external, &child).unwrap();
        let alias = tmp.path().join("alias");
        symlink("lib/backups", &alias).unwrap();
        let multi = tmp.path().join("multi");
        symlink("alias/pre-update", &multi).unwrap();
        let cycle = dir.join("cycle");
        symlink(&cycle, &cycle).unwrap();
        symlink("absent", dir.join("broken")).unwrap();
        for dest in [
            child,
            alias.join("pre-update"),
            multi.clone(),
            alias.join("broken"),
            alias.join("cycle"),
        ] {
            let name = dest.to_str().unwrap();
            let input = dest.join(zip.file_name().unwrap());
            assert!(create_local_backup(&db, name, "manual").is_err());
            assert!(export_skills(&db, std::slice::from_ref(&skill.skill_uuid), "zip", name).is_err());
            assert!(restore_local_backup(&db, input.to_str().unwrap(), "merge").is_err());
            assert!(import_inspect(&db, &[input.to_string_lossy().into_owned()]).is_err());
        }
        assert_eq!(fs::read_dir(&external).unwrap().count(), 1);
        assert_eq!(fs::read(&zip).unwrap(), content);
        let bad = multi.join(zip.file_name().unwrap());
        let conn = db.conn.lock().unwrap();
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM local_backups", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        conn.execute("INSERT INTO local_backups(backup_id,kind,file_path,manifest_hash,created_at) VALUES ('bad','manual',?1,?2,'9999')",[bad.to_str().unwrap(),&hash]).unwrap();
        drop(conn);
        assert!(matches!(
            repair_from_backup(&db, &skill.package_hash).unwrap(),
            Repair::Restored
        ));
        let restored = Database::open(&tmp.path().join("other")).unwrap();
        restore_local_backup(&restored, zip.to_str().unwrap(), "merge").unwrap();
        assert_eq!(
            fetch_skills_by_state(&restored, "active").unwrap()[0].package_hash,
            skill.package_hash
        );
        let dangling = external.join("dangling");
        let untouched = external.join("untouched");
        symlink(&untouched, &dangling).unwrap();
        assert!(db.archive_file(&dangling, true).is_err());
        assert!(!untouched.exists());
        let stage = dir.join("stage");
        let file = db.archive_file(&stage, true).unwrap();
        fs::rename(&stage, dir.join("saved")).unwrap();
        fs::write(&stage, "foreign").unwrap();
        assert!(db
            .check_archive_file(&stage, &file.metadata().unwrap())
            .is_err());
        assert_eq!(fs::read(&stage).unwrap(), b"foreign");
    }

    #[test]
    fn o3_retention_proof_is_atomic_bound_and_consumed() {
        for size_limit in [false, true] {
            let tmp = tempdir().unwrap();
            let b = tmp.path().canonicalize().unwrap().join("b");
            let db = Database::open(&b).unwrap();
            let id = preview_replace(&db, tmp.path(), &["demo"]).staging_id;
            let key = format!("import_move_proof_{id}");
            let local = b.join(format!("staging/import-{id}"));
            let old = tmp.path().join(format!("a/staging/import-{id}"));
            fs::create_dir_all(old.parent().unwrap()).unwrap();
            fs::rename(&local, &old).unwrap();
            let bytes = fs::read(old.join("preview.json")).unwrap();
            let time = chrono::Utc::now() - chrono::Duration::days(if size_limit { 0 } else { 31 });
            let conn = db.conn.lock().unwrap();
            conn.execute("UPDATE op_journal SET started_at=?1, op_type='import_commit', staging_path=?2 WHERE operation_uuid=?3",
                [&(time-chrono::Duration::seconds(1)).to_rfc3339(),old.to_str().unwrap(),&id]).unwrap();
            conn.execute(
                "INSERT INTO logs(timestamp,op_type,title,message) VALUES (?1,'storage','QA',?2)",
                [
                    time.to_rfc3339(),
                    format!("Đã chuyển thư mục thư viện sang {}", b.display()),
                ],
            )
            .unwrap();
            if size_limit {
                conn.execute(
                    "INSERT INTO logs(timestamp,op_type,title,message) VALUES (?1,'qa','QA',?2)",
                    rusqlite::params![
                        time.to_rfc3339(),
                        "x".repeat(crate::core::models::MAX_LOG_BYTES as usize)
                    ],
                )
                .unwrap();
            }
            conn.execute_batch("CREATE TRIGGER fail_proof BEFORE INSERT ON app_meta WHEN NEW.key GLOB 'import_move_proof_*' BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
            drop(conn);
            drop(db);
            let db = Database::open(&b).unwrap();
            assert!(db.prune_old_logs().is_err());
            assert!(db.get_meta(&key).unwrap().is_none());
            let count = |d: &Database| {
                d.conn
                    .lock()
                    .unwrap()
                    .query_row(
                        "SELECT COUNT(*) FROM logs WHERE op_type='storage'",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap()
            };
            assert_eq!(count(&db), 1);
            db.conn
                .lock()
                .unwrap()
                .execute_batch("DROP TRIGGER fail_proof")
                .unwrap();
            drop(db);
            let db = Database::open(&b).unwrap();
            let proof = db.get_meta(&key).unwrap().unwrap();
            assert_eq!(count(&db), 0);
            drop(db);
            let db = Database::open(&b).unwrap();
            assert_eq!(db.get_meta(&key).unwrap().as_deref(), Some(proof.as_str()));
            let migrate =
                || super::transfer::migrate_storage_root(&db, tmp.path().join("c").to_str().unwrap());
            db.set_meta(&key, "invalid").unwrap();
            assert!(migrate().is_err());
            db.set_meta(&key, &proof).unwrap();
            let workspace = db.get_meta("workspace_uuid").unwrap().unwrap();
            db.set_meta("workspace_uuid", &uuid::Uuid::new_v4().to_string())
                .unwrap();
            assert!(migrate().is_err());
            db.set_meta("workspace_uuid", &workspace).unwrap();
            let payload: String = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT payload_json FROM op_journal WHERE operation_uuid=?1",
                    [&id],
                    |r| r.get(0),
                )
                .unwrap();
            let set = |s: &str| {
                db.conn
                    .lock()
                    .unwrap()
                    .execute(
                        "UPDATE op_journal SET payload_json=?1 WHERE operation_uuid=?2",
                        [s, &id],
                    )
                    .unwrap()
            };
            set(&format!("{payload} "));
            assert!(migrate().is_err());
            set(&payload);
            let temp = db
                .backups_dir()
                .join("pre-import-replace")
                .join(format!(".backup-{id}.tmp"));
            fs::create_dir_all(temp.parent().unwrap()).unwrap();
            fs::write(&temp, "keep").unwrap();
            assert!(migrate().is_err());
            assert_eq!(fs::read(&temp).unwrap(), b"keep");
            fs::remove_file(temp).unwrap();
            migrate().unwrap();
            assert_eq!(db.get_meta(&key).unwrap(), None);
            assert!(db.conn.lock().unwrap().prepare("SELECT 1 FROM op_journal WHERE operation_uuid=?1 AND status='needs_review' AND ended_at IS NOT NULL").unwrap().exists([&id]).unwrap());
            assert_eq!(fs::read(old.join("preview.json")).unwrap(), bytes);
        }
    }
    #[test]
    fn ag_agent_delete_is_scoped_atomic_and_keeps_disk() {
        use super::agents::agent_delete;
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let make = |name: &str| {
            agent_save(
                &db,
                AgentSaveInput {
                    agent_uuid: None,
                    display_name: name.into(),
                    global_root: t.path().join(name).to_string_lossy().into_owned(),
                    supports_project: false,
                    project_subdir: None,
                },
            )
            .unwrap()
        };
        let one = make("One");
        let two = make("Two");
        let disk = t.path().join("owned");
        fs::write(&disk, "keep").unwrap();
        let conn = db.conn.lock().unwrap();
        for key in ["orphan", "shared", "unrelated"] {
            conn.execute("INSERT INTO physical_installations(physical_key,canonical_path,ownership,presence,integrity,safety,verified_at) VALUES (?1,?2,'unmanaged','present','unknown','safe','qa')",
                    rusqlite::params![key,t.path().join(key).to_str().unwrap()]).unwrap();
        }
        for (key, agent) in [
            ("orphan", &one.agent_uuid),
            ("shared", &one.agent_uuid),
            ("shared", &two.agent_uuid),
        ] {
            conn.execute(
                "INSERT INTO agent_consumers(physical_key,agent_uuid,scope) VALUES (?1,?2,'Global')",
                rusqlite::params![key, agent],
            )
            .unwrap();
        }
        conn.execute_batch(
            "CREATE TEMP TRIGGER ag_fail BEFORE DELETE ON agents BEGIN SELECT RAISE(ABORT,'qa'); END;",
        )
        .unwrap();
        drop(conn);
        assert!(agent_delete(&db, &OperationManager::new(), &one.agent_uuid).is_err());
        assert_eq!(installations_list(&db).unwrap().len(), 3);
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER ag_fail;
                UPDATE physical_installations SET ownership='managed',presence='missing' WHERE physical_key='orphan';").unwrap();
        assert!(agent_delete(&db, &OperationManager::new(), &one.agent_uuid).is_err());
        db.conn
            .lock()
            .unwrap()
            .execute_batch(
                "UPDATE physical_installations SET ownership='unmanaged' WHERE physical_key='orphan';",
            )
            .unwrap();
        agent_delete(&db, &OperationManager::new(), &one.agent_uuid).unwrap();
        let conn = db.conn.lock().unwrap();
        for (key, expected) in [("orphan", false), ("shared", true), ("unrelated", true)] {
            assert_eq!(
                conn.prepare("SELECT 1 FROM physical_installations WHERE physical_key=?1")
                    .unwrap()
                    .exists([key])
                    .unwrap(),
                expected
            );
        }
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM agent_consumers WHERE agent_uuid=?1",
                [two.agent_uuid],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert!(!conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap());
        assert_eq!(fs::read(disk).unwrap(), b"keep");
    }

    #[test]
    fn ag_scanner_keeps_root_boundary_and_sensitive_guard() {
        use std::os::unix::fs::symlink;
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let root = t.path().join("root");
        write_skill_dir(&root, "inside", "Inside", "safe body");
        let outside = t.path().join("outside");
        write_skill_dir(&outside, "secret", "Outside", "safe body");
        symlink(outside.join("secret"), root.join("outside-link")).unwrap();
        symlink("inside", root.join("inside-link")).unwrap();
        symlink(&root, root.join("cycle")).unwrap();
        write_skill_dir(&root, "sensitive", "Sensitive", "safe body");
        fs::write(root.join("sensitive/.env"), "PASSWORD=private-qa").unwrap();
        let a = agent_save(
            &db,
            AgentSaveInput {
                agent_uuid: None,
                display_name: "Boundary".into(),
                global_root: root.to_string_lossy().into_owned(),
                supports_project: false,
                project_subdir: None,
            },
        )
        .unwrap();
        let scan = scan_start(
            &db,
            &OperationManager::new(),
            ScanStartOptions {
                agent_uuids: Some(vec![a.agent_uuid]),
                include_projects: false,
                codex_config_override: None,
            },
            None,
        )
        .unwrap();
        let external = scan.observations.iter().find(|o| o.locations.iter()
            .any(|l| l.source_paths.iter().any(|p| p.ends_with("outside-link")))).unwrap();
        assert_eq!(external.state_code, "readonly");
        assert!(!external.content_readable && external.skill_md.is_empty() && external.content_hash.is_none());
        assert!(scan.observations.iter().any(|o| o.state_code == "invalid" && o.locations.iter().any(|l| l.path.ends_with("cycle"))));
        assert!(scan.observations.iter().any(|o| o
            .locations
            .iter()
            .any(|l| l.path.ends_with("/inside") && l.ownership == "protected")));
        let sensitive = scan
            .observations
            .iter()
            .find(|o| o.slug == "sensitive")
            .unwrap();
        assert!(!sensitive.skill_md.contains("private-qa"));
        for allow in [false, true] {
            let res = scan_adopt(
                &db,
                &OperationManager::new(),
                ScanAdoptRequest {
                    run_uuid: scan.run_uuid.clone(),
                    group_uuid: None,
                    items: vec![ScanAdoptItemInput {
                        candidate_id: sensitive.candidate_id.clone(),
                        action: "import".into(),
                        allow_sensitive: allow,
                    }],
                },
            )
            .unwrap();
            assert_eq!(res.ok_count, 0);
        }
        assert!(fetch_skills_by_state(&db, "active").unwrap().is_empty());
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT count(*) FROM packages", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    fn a1_agent(db: &Database, root: &Path, name: &str) -> crate::core::models::AgentDto {
        agent_save(
            db,
            AgentSaveInput {
                agent_uuid: None,
                display_name: name.into(),
                global_root: root.to_string_lossy().into_owned(),
                supports_project: false,
                project_subdir: None,
            },
        )
        .unwrap()
    }
    fn a1_scan(
        db: &Database,
        ops: &OperationManager,
        ids: Vec<String>,
    ) -> crate::core::models::ScanRunResultDto {
        scan_start(
            db,
            ops,
            ScanStartOptions {
                agent_uuids: Some(ids),
                include_projects: false,
                codex_config_override: None,
            },
            None,
        )
        .unwrap()
    }
    #[test]
    fn a1_real_scan_delete_reopen_rejects_candidate_and_name_reuse() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        for legacy in [false, true] {
            let t = tempdir().unwrap();
            let root = t.path().join("agent");
            let lib = t.path().join("lib");
            write_skill_dir(&root, "demo", "Demo", "body");
            let bytes = fs::read(root.join("demo/SKILL.md")).unwrap();
            let db = Database::open(&lib).unwrap();
            let ops = OperationManager::new();
            let a = a1_agent(&db, &root, "One");
            let scan = a1_scan(&db, &ops, vec![a.agent_uuid.clone()]);
            let candidate = scan.observations[0].candidate_id.clone();
            if legacy {
                db.conn.lock().unwrap().execute("UPDATE scan_runs SET scope_json=json_object('agents',json_array('One'),'include_projects',0)",[]).unwrap();
            }
            agent_delete(&db, &ops, &a.agent_uuid).unwrap();
            {
                let conn = db.conn.lock().unwrap();
                for table in ["observations", "agent_consumers", "physical_installations"] {
                    assert_eq!(
                        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                            .get::<_, i64>(0))
                            .unwrap(),
                        0,
                        "{table}"
                    );
                }
            }
            assert!(scan_last_result(&db)
                .unwrap()
                .unwrap()
                .observations
                .is_empty());
            let new = a1_agent(&db, &root, "One");
            assert_ne!(new.agent_uuid, a.agent_uuid);
            drop(db);
            let db = Database::open(&lib).unwrap();
            assert!(scan_last_result(&db)
                .unwrap()
                .unwrap()
                .observations
                .is_empty());
            let result = scan_adopt(
                &db,
                &ops,
                ScanAdoptRequest {
                    run_uuid: scan.run_uuid,
                    group_uuid: None,
                    items: vec![ScanAdoptItemInput {
                        candidate_id: candidate,
                        action: "import".into(),
                        allow_sensitive: false,
                    }],
                },
            )
            .unwrap();
            assert_eq!(
                (result.ok_count, result.linked_count, result.error_count),
                (0, 0, 1)
            );
            assert!(fetch_skills_by_state(&db, "active").unwrap().is_empty());
            assert_eq!(fs::read(root.join("demo/SKILL.md")).unwrap(), bytes);
            let fresh = a1_scan(&db, &ops, vec![new.agent_uuid]);
            let result = scan_adopt(
                &db,
                &ops,
                ScanAdoptRequest {
                    run_uuid: fresh.run_uuid,
                    group_uuid: None,
                    items: vec![ScanAdoptItemInput {
                        candidate_id: fresh.observations[0].candidate_id.clone(),
                        action: "import".into(),
                        allow_sensitive: false,
                    }],
                },
            )
            .unwrap();
            assert_eq!(result.ok_count, 1);
        }
    }

    #[test]
    fn a1_shared_locations_rename_and_mixed_batch() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        for legacy in [false, true] {
            let t = tempdir().unwrap();
            let db = Database::open(&t.path().join("lib")).unwrap();
            let ops = OperationManager::new();
            let r1 = t.path().join("a");
            let r2 = t.path().join("b");
            write_skill_dir(&r1, "shared", "Shared", "same");
            write_skill_dir(&r2, "shared", "Shared", "same");
            write_skill_dir(&r1, "private", "Private", "private");
            let one = a1_agent(&db, &r1, "One");
            let two = a1_agent(&db, &r2, "Two");
            let scan = a1_scan(
                &db,
                &ops,
                vec![one.agent_uuid.clone(), two.agent_uuid.clone()],
            );
            let private = scan
                .observations
                .iter()
                .find(|o| o.slug == "private")
                .unwrap()
                .candidate_id
                .clone();
            let shared = scan
                .observations
                .iter()
                .find(|o| o.slug == "shared")
                .unwrap()
                .candidate_id
                .clone();
            assert_eq!(
                scan.observations
                    .iter()
                    .find(|o| o.slug == "shared")
                    .unwrap()
                    .locations
                    .len(),
                2
            );
            if legacy {
                db.conn.lock().unwrap().execute("UPDATE scan_runs SET scope_json=json_object('agents',json_array('One','Two'),'include_projects',0)",[]).unwrap();
            } else {
                agent_save(
                    &db,
                    AgentSaveInput {
                        agent_uuid: Some(two.agent_uuid.clone()),
                        display_name: "Renamed".into(),
                        global_root: r2.to_string_lossy().into_owned(),
                        supports_project: false,
                        project_subdir: None,
                    },
                )
                .unwrap();
                assert!(scan_last_result(&db)
                    .unwrap()
                    .unwrap()
                    .scanned_agents
                    .contains(&"Renamed".into()));
            }
            let original: String = db
                .conn
                .lock()
                .unwrap()
                .query_row("SELECT counts_json FROM scan_runs", [], |r| r.get(0))
                .unwrap();
            agent_delete(&db, &ops, &one.agent_uuid).unwrap();
            assert_eq!(
                db.conn
                    .lock()
                    .unwrap()
                    .query_row("SELECT counts_json FROM scan_runs", [], |r| r
                        .get::<_, String>(0))
                    .unwrap(),
                original
            );
            let last = scan_last_result(&db).unwrap().unwrap();
            assert_eq!((last.total_skills, last.total_locations), (1, 1));
            assert_eq!(last.observations[0].candidate_id, shared);
            assert!(!last.scanned_agents.contains(&"One".into()));
            let result = scan_adopt(
                &db,
                &ops,
                ScanAdoptRequest {
                    run_uuid: scan.run_uuid,
                    group_uuid: None,
                    items: vec![
                        ScanAdoptItemInput {
                            candidate_id: private,
                            action: "import".into(),
                            allow_sensitive: false,
                        },
                        ScanAdoptItemInput {
                            candidate_id: shared,
                            action: "import".into(),
                            allow_sensitive: false,
                        },
                    ],
                },
            )
            .unwrap();
            assert_eq!(
                (result.ok_count, result.error_count, result.linked_count),
                if legacy { (0, 2, 0) } else { (1, 1, 1) }
            );
            assert!(r1.join("private/SKILL.md").is_file());
            assert!(!db
                .conn
                .lock()
                .unwrap()
                .prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap());
        }
    }

    #[test]
    fn a1_invalidation_rollback_and_busy_publication() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let root = t.path().join("agent");
        write_skill_dir(&root, "demo", "Demo", "body");
        let a = a1_agent(&db, &root, "One");
        let scan = a1_scan(&db, &ops, vec![a.agent_uuid.clone()]);
        let meta: String = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT scope_json FROM scan_runs", [], |r| r.get(0))
            .unwrap();
        db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER a1fail BEFORE DELETE ON agents BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
        assert!(agent_delete(&db, &ops, &a.agent_uuid).is_err());
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT scope_json FROM scan_runs", [], |r| r
                    .get::<_, String>(0))
                .unwrap(),
            meta
        );
        assert_eq!(
            scan_last_result(&db).unwrap().unwrap().observations.len(),
            1
        );
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER a1fail")
            .unwrap();
        let guard = ops.dataset_lock_sync.lock().unwrap();
        assert!(agent_delete(&db, &ops, &a.agent_uuid).is_err());
        assert!(scan_start(
            &db,
            &ops,
            ScanStartOptions {
                agent_uuids: Some(vec![a.agent_uuid.clone()]),
                include_projects: false,
                codex_config_override: None
            },
            None
        )
        .is_err());
        drop(guard);
        assert_eq!(
            scan_last_result(&db).unwrap().unwrap().run_uuid,
            scan.run_uuid
        );
        agent_delete(&db, &ops, &a.agent_uuid).unwrap();
        assert!(scan_last_result(&db)
            .unwrap()
            .unwrap()
            .observations
            .is_empty());
    }
    #[test]
    fn a1_shared_physical_and_unrelated_legacy_cache_survive() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        for legacy in [false, true] {
            let t = tempdir().unwrap();
            let db = Database::open(&t.path().join("lib")).unwrap();
            let ops = OperationManager::new();
            let root = t.path().join("shared");
            write_skill_dir(&root, "demo", "Demo", "body");
            let a = a1_agent(&db, &root, "One");
            let b = a1_agent(&db, &root, "Two");
            let scan = a1_scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
            let pkey = scan.observations[0].locations[0].physical_key.clone();
            if legacy {
                db.conn.lock().unwrap().execute("UPDATE scan_runs SET scope_json=json_object('agents',json_array('One','Two'),'include_projects',0)",[]).unwrap();
            }
            let unrelated = t.path().join("other");
            fs::create_dir_all(&unrelated).unwrap();
            let other = a1_agent(&db, &unrelated, "Unrelated");
            agent_delete(&db, &ops, &other.agent_uuid).unwrap();
            assert_eq!(scan_last_result(&db).unwrap().unwrap().total_skills, 1);
            agent_delete(&db, &ops, &a.agent_uuid).unwrap();
            let scan = if legacy {
                // A shared legacy position cannot prove its original UUIDs after deletion.
                assert_eq!(scan_last_result(&db).unwrap().unwrap().total_locations, 0);
                a1_scan(&db, &ops, vec![b.agent_uuid.clone()])
            } else {
                scan
            };
            let last = scan_last_result(&db).unwrap().unwrap();
            assert_eq!((last.total_skills, last.total_locations), (1, 1));
            assert_eq!(
                last.observations[0].locations[0].agents,
                vec!["Two".to_owned()]
            );
            assert!(db
                .conn
                .lock()
                .unwrap()
                .prepare("SELECT 1 FROM physical_installations WHERE physical_key=?1")
                .unwrap()
                .exists([&pkey])
                .unwrap());
            let result = scan_adopt(
                &db,
                &ops,
                ScanAdoptRequest {
                    run_uuid: scan.run_uuid,
                    group_uuid: None,
                    items: vec![ScanAdoptItemInput {
                        candidate_id: scan.observations[0].candidate_id.clone(),
                        action: "import".into(),
                        allow_sensitive: false,
                    }],
                },
            )
            .unwrap();
            assert_eq!((result.ok_count, result.linked_count), (1, 1));
            assert!(agent_delete(&db, &ops, &b.agent_uuid).is_err());
        }
    }
    #[test]
    fn a1_scan_publication_and_delete_are_serialized() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        use std::sync::Arc;
        let t = tempdir().unwrap();
        let root = t.path().join("agent");
        write_skill_dir(&root, "demo", "Demo", "body");
        let db = Arc::new(Database::open(&t.path().join("lib")).unwrap());
        let ops = Arc::new(OperationManager::new());
        let agent = a1_agent(&db, &root, "One");
        let path = root.join("demo").canonicalize().unwrap();
        let physical = ops.lock_for_physical_key_sync(&crate::core::validation::normalize_key(
            path.to_str().unwrap(),
        ));
        let hold = physical.lock().unwrap();
        let worker_db = db.clone();
        let worker_ops = ops.clone();
        let id = agent.agent_uuid.clone();
        let worker = std::thread::spawn(move || a1_scan(&worker_db, &worker_ops, vec![id]));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if ops.dataset_lock_sync.try_lock().is_err() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "scan did not reach publication gate"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(agent_delete(&db, &ops, &agent.agent_uuid).is_err());
        drop(hold);
        let scan = worker.join().unwrap();
        assert_eq!(scan.observations.len(), 1);
        agent_delete(&db, &ops, &agent.agent_uuid).unwrap();
        assert!(scan_last_result(&db)
            .unwrap()
            .unwrap()
            .observations
            .is_empty());
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT count(*) FROM agent_consumers", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn a1_root_removal_is_visible_but_not_adoptable_and_publish_is_atomic() {
        use super::scanner::scan_last_result;
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let root = t.path().join("primary");
        fs::create_dir_all(&root).unwrap();
        let agent = a1_agent(&db, &root, "One");
        let extra = t.path().join("registered");
        write_skill_dir(&extra, "demo", "Demo", "body");
        let added = scan_root_add(
            &db,
            extra.to_str().unwrap(),
            "Global",
            Some(&agent.agent_uuid),
        )
        .unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_publish BEFORE UPDATE ON scan_runs
                WHEN NEW.status='completed' BEGIN SELECT RAISE(ABORT,'qa'); END;",
            )
            .unwrap();
        assert!(scan_start(
            &db,
            &ops,
            ScanStartOptions {
                agent_uuids: Some(vec![agent.agent_uuid.clone()]),
                include_projects: false,
                codex_config_override: None
            },
            None
        )
        .is_err());
        for table in ["observations", "physical_installations", "agent_consumers"] {
            assert_eq!(
                db.conn
                    .lock()
                    .unwrap()
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        assert!(scan_last_result(&db).unwrap().is_none());
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_publish")
            .unwrap();
        let scan = a1_scan(&db, &ops, vec![agent.agent_uuid.clone()]);
        super::agents::scan_root_remove(&db, &added[0].root_uuid).unwrap();
        let last = scan_last_result(&db).unwrap().unwrap();
        assert_eq!(last.observations.len(), 1);
        assert!(!last.observations[0].locations[0].tracked);
        let result = scan_adopt(
            &db,
            &ops,
            ScanAdoptRequest {
                run_uuid: scan.run_uuid,
                group_uuid: None,
                items: vec![ScanAdoptItemInput {
                    candidate_id: scan.observations[0].candidate_id.clone(),
                    action: "import".into(),
                    allow_sensitive: false,
                }],
            },
        )
        .unwrap();
        assert_eq!(
            (result.ok_count, result.linked_count, result.error_count),
            (0, 0, 1)
        );
        assert!(fetch_skills_by_state(&db, "active").unwrap().is_empty());
    }

    fn b_rows(db: &Database, sql: &str) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(sql).unwrap();
        let columns = stmt.column_count();
        stmt.query_map([], |r| {
            (0..columns)
                .map(|i| r.get_ref(i).map(|v| format!("{v:?}")))
                .collect::<Result<Vec<_>, _>>()
                .map(|v| v.join("|"))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
    }

    #[test]
    fn b1_renamed_legacy_shared_source_cannot_revive_after_reopen_and_link() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        for (legacy, recreate_after_reopen) in [(true, false), (true, true), (false, false)] {
            let t = tempdir().unwrap();
            let lib = t.path().join("lib");
            let root = t.path().join("shared");
            write_skill_dir(&root, "demo", "Demo", "body");
            let bytes = fs::read(root.join("demo/SKILL.md")).unwrap();
            let db = Database::open(&lib).unwrap();
            let ops = OperationManager::new();
            let preview =
                import_inspect(&db, &[root.join("demo").to_string_lossy().into_owned()]).unwrap();
            assert_eq!(replace_batch(&db, &preview).unwrap().ok_count, 1);
            let skill = fetch_skills_by_state(&db, "active").unwrap().remove(0);
            let one = a1_agent(&db, &root, "One");
            let two = a1_agent(&db, &root, "Two");
            let scan = a1_scan(
                &db,
                &ops,
                vec![one.agent_uuid.clone(), two.agent_uuid.clone()],
            );
            if legacy {
                db.conn.lock().unwrap().execute("UPDATE scan_runs SET scope_json=json_object('agents',json_array('One','Two'),'include_projects',0)", []).unwrap();
            }
            for name in ["Intermediate", "Renamed"] {
                agent_save(
                    &db,
                    AgentSaveInput {
                        agent_uuid: Some(one.agent_uuid.clone()),
                        display_name: name.into(),
                        global_root: root.to_string_lossy().into_owned(),
                        supports_project: false,
                        project_subdir: None,
                    },
                )
                .unwrap();
            }
            let physical = b_rows(
                &db,
                "SELECT * FROM physical_installations ORDER BY physical_key",
            );
            let other = b_rows(
                &db,
                &format!(
                    "SELECT * FROM agent_consumers WHERE agent_uuid='{}'",
                    two.agent_uuid
                ),
            );
            let skills = b_rows(&db, "SELECT * FROM skills ORDER BY skill_uuid");
            let snapshot = b_rows(&db, "SELECT counts_json FROM scan_runs ORDER BY run_uuid");
            // Failure after invalidation must roll metadata and all relationships back.
            let before: Vec<_> = [
                "agents",
                "scan_roots",
                "agent_consumers",
                "observations",
                "scan_runs",
                "logs",
            ]
            .map(|table| b_rows(&db, &format!("SELECT * FROM {table} ORDER BY rowid")))
            .into();
            db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER b1fail BEFORE DELETE ON agents BEGIN SELECT RAISE(ABORT,'qa rollback'); END;").unwrap();
            assert!(agent_delete(&db, &ops, &one.agent_uuid).is_err());
            for (i, table) in [
                "agents",
                "scan_roots",
                "agent_consumers",
                "observations",
                "scan_runs",
                "logs",
            ]
            .iter()
            .enumerate()
            {
                assert_eq!(
                    b_rows(&db, &format!("SELECT * FROM {table} ORDER BY rowid")),
                    before[i]
                );
            }
            db.conn
                .lock()
                .unwrap()
                .execute_batch("DROP TRIGGER b1fail")
                .unwrap();
            agent_delete(&db, &ops, &one.agent_uuid).unwrap();
            assert_eq!(
                b_rows(
                    &db,
                    "SELECT * FROM physical_installations ORDER BY physical_key"
                ),
                physical
            );
            assert_eq!(
                b_rows(
                    &db,
                    &format!(
                        "SELECT * FROM agent_consumers WHERE agent_uuid='{}'",
                        two.agent_uuid
                    )
                ),
                other
            );
            assert_eq!(
                b_rows(&db, "SELECT * FROM skills ORDER BY skill_uuid"),
                skills
            );
            assert_eq!(
                b_rows(&db, "SELECT counts_json FROM scan_runs ORDER BY run_uuid"),
                snapshot
            );
            let metadata = b_rows(&db, "SELECT scope_json FROM scan_runs ORDER BY run_uuid");
            let db = if recreate_after_reopen {
                drop(db);
                Database::open(&lib).unwrap()
            } else {
                db
            };
            let new = a1_agent(&db, &root, "One");
            assert_ne!(new.agent_uuid, one.agent_uuid);
            let linked = install_apply(
                &db,
                &ops,
                InstallApplyRequest {
                    skill_uuids: vec![skill.skill_uuid],
                    targets: vec![InstallTargetSpec {
                        agent_uuid: new.agent_uuid.clone(),
                        scope: "Global".into(),
                        project_path: None,
                    }],
                    plan_id: None,
                },
                None,
            )
            .unwrap();
            assert_eq!(
                (linked.ok_count, linked.linked_count, linked.error_count),
                (0, 1, 0)
            );
            drop(db);
            let db = Database::open(&lib).unwrap();
            let last = scan_last_result(&db).unwrap().unwrap();
            assert_eq!(
                b_rows(&db, "SELECT scope_json FROM scan_runs ORDER BY run_uuid"),
                metadata,
                "name reuse, linking and reopening must not clear invalidation"
            );
            let old = scan_adopt(
                &db,
                &ops,
                ScanAdoptRequest {
                    run_uuid: scan.run_uuid.clone(),
                    group_uuid: None,
                    items: vec![ScanAdoptItemInput {
                        candidate_id: scan.observations[0].candidate_id.clone(),
                        action: "replace".into(),
                        allow_sensitive: false,
                    }],
                },
            )
            .unwrap();
            if legacy {
                assert_eq!(
                    last.total_locations, 0,
                    "legacy physical identity must stay invalidated after name reuse and linking"
                );
                assert_eq!((old.ok_count, old.linked_count, old.error_count), (0, 0, 1));
                // Also cannot return through the informational untracked branch.
                db.conn
                    .lock()
                    .unwrap()
                    .execute(
                        "UPDATE agents SET global_root=?1 WHERE agent_uuid IN (?2,?3)",
                        rusqlite::params![
                            t.path().join("absent").to_str(),
                            two.agent_uuid,
                            new.agent_uuid
                        ],
                    )
                    .unwrap();
                assert_eq!(scan_last_result(&db).unwrap().unwrap().total_locations, 0);
                db.conn
                    .lock()
                    .unwrap()
                    .execute(
                        "UPDATE agents SET global_root=?1 WHERE agent_uuid IN (?2,?3)",
                        rusqlite::params![root.to_str(), two.agent_uuid, new.agent_uuid],
                    )
                    .unwrap();
            } else {
                assert_eq!(last.observations[0].locations[0].agents, vec!["Two"]);
                assert_eq!((old.ok_count, old.linked_count), (1, 1));
            }
            let fresh = a1_scan(&db, &ops, vec![new.agent_uuid, two.agent_uuid]);
            let adopted = scan_adopt(
                &db,
                &ops,
                ScanAdoptRequest {
                    run_uuid: fresh.run_uuid,
                    group_uuid: None,
                    items: vec![ScanAdoptItemInput {
                        candidate_id: fresh.observations[0].candidate_id.clone(),
                        action: "replace".into(),
                        allow_sensitive: false,
                    }],
                },
            )
            .unwrap();
            assert_eq!(
                (adopted.ok_count, adopted.linked_count, adopted.error_count),
                (1, 1, 0)
            );
            assert_eq!(fs::read(root.join("demo/SKILL.md")).unwrap(), bytes);
            assert_eq!(
                b_rows(&db, "PRAGMA integrity_check"),
                vec!["Text([111, 107])"]
            );
            assert!(b_rows(&db, "PRAGMA foreign_key_check").is_empty());
            println!("B1 legacy={legacy}, recreate_after_reopen={recreate_after_reopen}: rollback and survivor rows preserved; reopen/link checked; fresh scan adopt=1, linked=1; source bytes and integrity OK");
        }
    }

    #[test]
    fn b1_legacy_invalidation_preserves_other_locations_and_nested_roots() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let root = t.path().join("a");
        let other = t.path().join("a-2");
        write_skill_dir(&root, "demo", "Demo", "body");
        write_skill_dir(&other, "demo", "Demo", "body");
        let one = a1_agent(&db, &root, "One");
        let two = a1_agent(&db, &other, "Two");
        // A registered nested root belongs only to Two, even though under One's root.
        let nested = root.join("nested");
        write_skill_dir(&nested, "private", "Private", "private");
        scan_root_add(
            &db,
            nested.to_str().unwrap(),
            "Global",
            Some(&two.agent_uuid),
        )
        .unwrap();
        let scan = a1_scan(&db, &ops, vec![one.agent_uuid.clone(), two.agent_uuid]);
        db.conn.lock().unwrap().execute("UPDATE scan_runs SET scope_json=json_object('agents',json_array('One','Two'),'include_projects',0)", []).unwrap();
        agent_delete(&db, &ops, &one.agent_uuid).unwrap();
        let last = scan_last_result(&db).unwrap().unwrap();
        assert_eq!((last.total_skills, last.total_locations), (2, 2));
        for obs in &last.observations {
            assert_eq!(obs.locations[0].agents, vec!["Two"]);
            assert_eq!(
                obs.candidate_id,
                scan.observations
                    .iter()
                    .find(|o| o.slug == obs.slug)
                    .unwrap()
                    .candidate_id
            );
        }
    }

    #[test]
    fn b2_bad_cache_is_unavailable_without_fallback_and_does_not_block_delete() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let root = t.path().join("a");
        write_skill_dir(&root, "demo", "Demo", "body");
        let one = a1_agent(&db, &root, "One");
        let older = a1_scan(&db, &ops, vec![one.agent_uuid.clone()]);
        let scan = a1_scan(&db, &ops, vec![one.agent_uuid.clone()]);
        let (raw, scope): (String, String) = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT counts_json,scope_json FROM scan_runs WHERE run_uuid=?1",
                [&scan.run_uuid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let mut bad: Vec<(String, String)> = ["not-json", "{}", "null", "[]", "\"text\""]
            .iter()
            .map(|v| (v.to_string(), scope.clone()))
            .collect();
        for meta in [
            "not-json",
            "{}",
            "null",
            "[]",
            "\"text\"",
            r#"{"agents":[],"include_projects":false,"source_bindings_version":2}"#,
            r#"{"agents":[],"include_projects":false,"source_bindings":[],"agent_ids":[]}"#,
            r#"{"agents":[],"include_projects":false,"source_bindings_version":1}"#,
            r#"{"agents":[],"include_projects":false,"source_bindings_version":null}"#,
            r#"{"agents":[],"include_projects":false,"invalidated_sources":null}"#,
            r#"{"agents":[],"include_projects":false,"legacy_invalidated_physical_keys":42}"#,
        ] {
            bad.push((raw.clone(), meta.into()));
        }
        for field in ["source_bindings", "agent_ids", "agents", "include_projects"] {
            let mut meta: serde_json::Value = serde_json::from_str(&scope).unwrap();
            meta[field] = serde_json::json!({"wrong":"type"});
            bad.push((raw.clone(), meta.to_string()));
        }
        for (i, (counts, meta)) in bad.into_iter().enumerate() {
            db.conn
                .lock()
                .unwrap()
                .execute(
                    "UPDATE scan_runs SET counts_json=?1,scope_json=?2 WHERE run_uuid=?3",
                    rusqlite::params![counts, meta, scan.run_uuid],
                )
                .unwrap();
            let before = b_rows(&db, "SELECT * FROM skills ORDER BY skill_uuid");
            let physical = b_rows(
                &db,
                "SELECT * FROM physical_installations ORDER BY physical_key",
            );
            assert!(
                scan_last_result(&db).unwrap().is_none(),
                "case {i} must not fall back to {}",
                older.run_uuid
            );
            let err = scan_adopt(
                &db,
                &ops,
                ScanAdoptRequest {
                    run_uuid: scan.run_uuid.clone(),
                    group_uuid: None,
                    items: vec![ScanAdoptItemInput {
                        candidate_id: scan.observations[0].candidate_id.clone(),
                        action: "import".into(),
                        allow_sensitive: false,
                    }],
                },
            )
            .unwrap_err();
            assert_eq!(err.kind, crate::core::error::ErrorKind::Validation);
            let unrelated = t.path().join(format!("other{i}"));
            fs::create_dir_all(&unrelated).unwrap();
            let other = a1_agent(&db, &unrelated, "Other");
            agent_delete(&db, &ops, &other.agent_uuid).unwrap();
            assert_eq!(
                b_rows(&db, "SELECT * FROM skills ORDER BY skill_uuid"),
                before
            );
            assert_eq!(
                b_rows(
                    &db,
                    "SELECT * FROM physical_installations ORDER BY physical_key"
                ),
                physical
            );
            let kept: (String, String) = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT counts_json,scope_json FROM scan_runs WHERE run_uuid=?1",
                    [&scan.run_uuid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(kept, (counts, meta));
        }
        // One valid related cache and one corrupt cache must not prevent atomic deletion.
        agent_delete(&db, &ops, &one.agent_uuid).unwrap();
        let meta: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT scope_json FROM scan_runs WHERE run_uuid=?1",
                [&older.run_uuid],
                |r| r.get(0),
            )
            .unwrap();
        let meta: serde_json::Value = serde_json::from_str(&meta).unwrap();
        assert_eq!(meta["source_bindings"], serde_json::json!([]));
        assert_eq!(meta["agent_ids"], serde_json::json!([]));
        assert!(scan_last_result(&db).unwrap().is_none());
        println!("B2: malformed snapshot/metadata matrix rejected without fallback or writes; unrelated deletion succeeds; valid related cache invalidated");
    }

    #[test]
    fn b2_sql_read_and_write_errors_propagate_and_rollback() {
        use super::agents::agent_delete;
        use super::scanner::scan_last_result;
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let root = t.path().join("a");
        write_skill_dir(&root, "demo", "Demo", "body");
        let one = a1_agent(&db, &root, "One");
        a1_scan(&db, &ops, vec![one.agent_uuid.clone()]);
        let tables = [
            "agents",
            "scan_roots",
            "agent_consumers",
            "observations",
            "physical_installations",
            "scan_runs",
            "logs",
        ];
        let before: Vec<_> = tables
            .iter()
            .map(|table| b_rows(&db, &format!("SELECT * FROM {table} ORDER BY rowid")))
            .collect();
        db.conn
            .lock()
            .unwrap()
            .execute_batch("CREATE TEMP VIEW scan_runs AS SELECT * FROM missing_qa_table;")
            .unwrap();
        assert!(scan_last_result(&db).is_err());
        assert!(agent_delete(&db, &ops, &one.agent_uuid).is_err());
        db.conn.lock().unwrap().execute_batch("DROP VIEW temp.scan_runs; CREATE TEMP TRIGGER b2fail BEFORE UPDATE ON scan_runs BEGIN SELECT RAISE(ABORT,'qa write'); END;").unwrap();
        assert!(agent_delete(&db, &ops, &one.agent_uuid).is_err());
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER b2fail")
            .unwrap();
        for (i, table) in tables.iter().enumerate() {
            assert_eq!(
                b_rows(&db, &format!("SELECT * FROM {table} ORDER BY rowid")),
                before[i],
                "{table}"
            );
        }
        assert_eq!(scan_last_result(&db).unwrap().unwrap().total_skills, 1);
    }

    fn preview_replace(db: &Database, dir: &Path, slugs: &[&str]) -> crate::core::models::ImportInspectDto {
        let paths: Vec<_> = slugs
            .iter()
            .map(|slug| {
                write_skill_dir(dir, slug, "Incoming", "incomingbody");
                dir.join(slug).to_string_lossy().into_owned()
            })
            .collect();
        import_inspect(db, &paths).unwrap()
    }

    fn replace_batch(
        db: &Database,
        p: &crate::core::models::ImportInspectDto,
    ) -> crate::core::error::AppResult<crate::core::models::OperationSummaryDto> {
        let actions: Vec<_> = p
            .candidates
            .iter()
            .filter(|c| c.status == "conflict")
            .map(|c| ImportDecisionInput {
                candidate_id: c.candidate_id.clone(),
                action: "replace".into(),
            })
            .collect();
        import_commit(db, &p.staging_id, UNGROUPED_UUID, &p.candidates, &actions)
    }

    fn archives(db: &Database) -> Vec<String> {
        db.conn
            .lock()
            .unwrap()
            .prepare("SELECT file_path FROM local_backups WHERE kind='pre_import_replace'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn import_rejects_edited_deleted_duplicate_and_replayed_targets() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let inspect = || preview_replace(&db, tmp.path(), &["code-reviewer"]);
        let duplicate = preview_replace(&db, tmp.path(), &["code-reviewer", "code-reviewer"]);
        assert_eq!(replace_batch(&db, &duplicate).unwrap().error_count, 2);
        let mut forged = inspect();
        forged.candidates[0].conflict_skill_uuid = Some("another".into());
        assert!(replace_batch(&db, &forged).is_err());
        let damaged = inspect();
        let record = db
            .root_path()
            .join("staging")
            .join(format!("import-{}", damaged.staging_id))
            .join("preview.json");
        fs::write(&record, "{}").unwrap();
        assert!(replace_batch(&db, &damaged).is_err());
        assert!(!record.exists());
        let edited = inspect();
        editor_commit(
            &db,
            &sk.skill_uuid,
            "---\nname: code-reviewer\ndescription: edited\n---\nNew edit\n",
            &sk.package_hash,
            false,
        )
        .unwrap();
        let before = fetch_skills_by_state(&db, "active").unwrap().remove(0);
        assert_ne!(before.package_hash, sk.package_hash);
        let res = replace_batch(&db, &edited).unwrap();
        assert_eq!((res.ok_count, res.error_count), (0, 1));
        assert!(res.lines[0].contains("đã thay đổi"));
        assert!(replace_batch(&db, &edited).is_err());
        assert_eq!(
            fetch_skills_by_state(&db, "active").unwrap()[0].package_hash,
            before.package_hash
        );
        let trash = inspect();
        let purge = inspect();
        delete_skills_to_trash(&db, &[sk.skill_uuid.clone()]).unwrap();
        assert_eq!(replace_batch(&db, &trash).unwrap().error_count, 1);
        purge_from_trash(&db, &sk.skill_uuid).unwrap();
        assert_eq!(replace_batch(&db, &purge).unwrap().error_count, 1);
        assert!(archives(&db).is_empty());
    }

    #[test]
    fn import_one_verified_archive_restores_batch_and_preserves_links() {
        use super::library::{editor_open, editor_save_draft, update_skill_metadata};
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let installed = installations_list(&db).unwrap().remove(0);
        let agent = tmp.path().join("custom-agent-skills/code-reviewer/SKILL.md");
        let disk = fs::read(&agent).unwrap();
        let old = tmp.path().join("old");
        for slug in ["other", "trashed"] {
            write_skill_dir(&old, slug, "Original", "oldbody");
            fs::write(old.join(slug).join("notes.txt"), "resource").unwrap();
        }
        let initial = import_inspect(&db, &[old.to_string_lossy().into_owned()]).unwrap();
        assert_eq!(replace_batch(&db, &initial).unwrap().ok_count, 2);
        let trashed = fetch_skills_by_state(&db, "active")
            .unwrap()
            .into_iter()
            .find(|s| s.slug == "trashed")
            .unwrap();
        delete_skills_to_trash(&db, &[trashed.skill_uuid.clone()]).unwrap();
        let p = preview_replace(&db, tmp.path(), &["code-reviewer", "other", "new-skill"]);
        let late = preview_replace(&db, tmp.path(), &["code-reviewer"]);
        let group = save_group(&db, None, "Design", None, None).unwrap();
        update_skill_metadata(
            &db,
            &sk.skill_uuid,
            "Custom",
            "Override",
            &group.group_uuid,
            Some(sk.revision),
        )
        .unwrap();
        let source = serde_json::json!({"provider":"GitHub","repo":"org/repo","path":"demo","commit_sha":"abc","rev":"1","key":"test","upstream_base_hash":sk.package_hash});
        db.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE skills SET source_json=?1 WHERE skill_uuid=?2",
                rusqlite::params![source.to_string(), sk.skill_uuid],
            )
            .unwrap();
        editor_open(&db, &sk.skill_uuid).unwrap();
        editor_save_draft(&db, &sk.skill_uuid, "dirty", true).unwrap();
        let before = fetch_skills_by_state(&db, "active").unwrap();
        let res = replace_batch(&db, &p).unwrap();
        assert_eq!((res.ok_count, res.error_count), (3, 0), "{:?}", res.lines);
        assert_eq!(replace_batch(&db, &late).unwrap().error_count, 1);
        let files = archives(&db);
        assert_eq!(files.len(), 1);
        let after = fetch_skills_by_state(&db, "active")
            .unwrap()
            .into_iter()
            .find(|s| s.skill_uuid == sk.skill_uuid)
            .unwrap();
        assert_eq!(after.package_hash, p.candidates[0].package_hash.clone().unwrap());
        assert_eq!(after.group_uuid, group.group_uuid);
        assert_eq!(after.display_name, "Custom");
        assert_eq!(after.description_override.as_deref(), Some("Override"));
        assert_eq!(after.source.unwrap().upstream_base_hash, sk.package_hash);
        let link = installations_list(&db).unwrap().remove(0);
        assert_eq!(link.physical_key, installed.physical_key);
        assert_eq!(link.owner_skill_uuid, installed.owner_skill_uuid);
        assert_eq!(link.integrity, "old");
        assert_eq!(fs::read(&agent).unwrap(), disk);
        let conn = db.conn.lock().unwrap();
        let checks:(i64,i64) = conn.query_row("SELECT (SELECT count(*) FROM skills_fts WHERE skill_uuid=?1 AND skills_fts MATCH 'incomingbody'),(SELECT count(*) FROM editor_drafts WHERE skill_uuid=?1 AND dirty=1 AND draft_text='dirty')",[&sk.skill_uuid], |r| Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!(checks, (1, 1));
        drop(conn);
        assert!(matches!(
            editor_commit(&db, &sk.skill_uuid, &sk.skill_md, &sk.package_hash, false).unwrap(),
            EditorCommitResult::Conflict { .. }
        ));
        // Compare actual linked records, not just counts, across migration and reopen.
        let snapshot = |db: &Database| {
            let conn = db.conn.lock().unwrap();
            let mut rows = Vec::new();
            for table in [
                "skills",
                "groups",
                "packages",
                "editor_drafts",
                "skills_fts",
                "physical_installations",
                "agent_consumers",
                "catalog_repos",
                "sync_accounts",
            ] {
                let mut stmt = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
                let columns = stmt.column_count();
                let mut records = stmt
                    .query_map([], |row| {
                        (0..columns)
                            .map(|i| row.get::<_, rusqlite::types::Value>(i))
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })
                    .unwrap()
                    .map(|row| format!("{table} {:?}", row.unwrap()))
                    .collect::<Vec<_>>();
                records.sort();
                rows.extend(records);
            }
            rows
        };
        let records = snapshot(&db);
        let destination = tmp.path().join("moved");
        super::transfer::migrate_storage_root(&db, destination.to_str().unwrap()).unwrap();
        {
            let conn = db.conn.lock().unwrap();
            assert_eq!(
                conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
                    .unwrap(),
                "wal"
            );
            assert!(conn
                .query_row("PRAGMA foreign_keys", [], |r| r.get::<_, bool>(0))
                .unwrap());
            assert!(!conn
                .prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap());
        }
        drop(db);
        fs::rename(tmp.path().join("lib"), tmp.path().join("offline")).unwrap();
        let db = Database::open(&destination).unwrap();
        assert_eq!(records, snapshot(&db));
        assert_eq!(fs::read(&agent).unwrap(), disk);
        let hits: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM skills_fts WHERE skill_uuid=?1 AND skills_fts MATCH 'incomingbody'",
                [&sk.skill_uuid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
        let moved = archives(&db);
        assert_eq!(moved.len(), 1);
        assert!(Path::new(&moved[0]).is_file());
        assert!(!Path::new(&files[0]).exists());
        let restored = Database::open(&tmp.path().join("restored")).unwrap();
        restore_local_backup(&restored, &moved[0], "replace").unwrap();
        let active = fetch_skills_by_state(&restored, "active").unwrap();
        assert_eq!(active.len(), before.len());
        for prior in before {
            let item = active.iter().find(|s| s.skill_uuid == prior.skill_uuid).unwrap();
            assert_eq!(item.package_hash, prior.package_hash);
            assert_eq!(item.group_uuid, prior.group_uuid);
            assert_eq!(item.display_name, prior.display_name);
            assert_eq!(item.description_override, prior.description_override);
            assert_eq!(item.skill_md, prior.skill_md);
            assert_eq!(
                serde_json::to_value(&item.source).unwrap(),
                serde_json::to_value(&prior.source).unwrap()
            );
            if item.slug == "other" {
                assert_eq!(
                    fs::read_to_string(
                        restored
                            .cas()
                            .unwrap()
                            .package_dir(&item.package_hash)
                            .join("notes.txt")
                    )
                    .unwrap(),
                    "resource"
                );
            }
        }
        assert_eq!(
            fetch_skills_by_state(&restored, "trash").unwrap()[0].skill_uuid,
            trashed.skill_uuid
        );
    }

    #[test]
    fn import_backup_failure_isolated_and_sql_races_guarded() {
        for mode in ["disk", "corrupt", "registration", "race", "rollback"] {
            let tmp = tempdir().unwrap();
            let db = Database::open(&tmp.path().join("lib")).unwrap();
            let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
            let p = preview_replace(&db, tmp.path(), &["new-skill", "code-reviewer"]);
            let dir = db.backups_dir().join("pre-import-replace");
            match mode {
                "disk" => fs::write(&dir, "not a directory").unwrap(),
                "corrupt" => {
                    let file = db.cas().unwrap().package_dir(&sk.package_hash).join("SKILL.md");
                    let mut perm = fs::metadata(&file).unwrap().permissions();
                    perm.set_mode(0o600);
                    fs::set_permissions(&file,perm).unwrap();
                    fs::write(file,"broken").unwrap();
                }
                "registration" => db.conn.lock().unwrap().execute_batch(
                    "CREATE TEMP TRIGGER stop_backup BEFORE INSERT ON local_backups
                     BEGIN SELECT RAISE(ABORT,'QA'); END;"
                ).unwrap(),
                "race" => db.conn.lock().unwrap().execute_batch(
                    "CREATE TEMP TRIGGER change_after_backup AFTER INSERT ON skills WHEN NEW.slug='new-skill'
                     BEGIN UPDATE skills SET package_hash=NEW.package_hash, revision=revision+1 WHERE slug='code-reviewer'; END;"
                ).unwrap(),
                "rollback" => db.conn.lock().unwrap().execute_batch(
                    "CREATE TEMP TRIGGER stop_installation_update BEFORE UPDATE OF integrity ON physical_installations
                     BEGIN SELECT RAISE(ABORT,'QA'); END;"
                ).unwrap(),
                _ => unreachable!(),
            }
            let result = replace_batch(&db, &p).unwrap();
            assert_eq!(
                (result.ok_count, result.error_count),
                (1, 1),
                "{mode} {:?}",
                result.lines
            );
            let backup_ok = matches!(mode, "race" | "rollback");
            assert_eq!(archives(&db).len(), usize::from(backup_ok), "{mode}");
            if !backup_ok {
                assert!(
                    result.lines.iter().any(|l| l.contains("Không thể sao lưu")),
                    "{mode}"
                );
            }
            if mode == "registration" {
                assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
            }
            let conn = db.conn.lock().unwrap();
            let current:(String,i64,i64) = conn.query_row(
                "SELECT package_hash, revision, (SELECT count(*) FROM skills_fts WHERE skill_uuid=?1 AND skills_fts MATCH 'incomingbody')
                 FROM skills WHERE skill_uuid=?1",[&sk.skill_uuid],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))
            ).unwrap();
            if mode == "race" {
                assert_eq!(
                    current,
                    (p.candidates[0].package_hash.clone().unwrap(), sk.revision + 1, 0)
                );
                assert!(result.lines.iter().any(|l| l.contains("đã thay đổi")));
            } else {
                assert_eq!(current, (sk.package_hash, sk.revision, 0), "{mode}");
            }
        }
    }

    #[test]
    fn stale_group_and_partial_moves_are_atomic() {
        use super::library::{list_groups, move_skills_group};
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let id = &sk.group_uuid;
        let rev = list_groups(&db).unwrap().into_iter().find(|g| &g.group_uuid == id).unwrap().revision;
        // Cloud can rename without changing the local revision.
        db.conn.lock().unwrap().execute(
            "UPDATE groups SET name='Renamed', normalized_name='renamed' WHERE group_uuid=?1", [id]
        ).unwrap();
        let other = save_group(&db, None, &sk.group_name, None, None).unwrap();
        assert!(save_group(&db, Some(id), "Wrong", Some(rev), Some(&sk.group_name)).is_err());
        assert!(delete_group(&db, id, &sk.group_name, rev).is_err());
        assert!(delete_group(&db, id, "Renamed", rev+1).is_err());
        for invalid in ["gone", sk.skill_uuid.as_str()] {
            assert!(move_skills_group(&db, &[sk.skill_uuid.clone(), invalid.into()], &other.group_uuid).is_err());
        }
        let updated = save_group(&db, Some(id), "__proto__", Some(rev), Some("Renamed")).unwrap();
        db.conn.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER fail_delete BEFORE UPDATE OF deleted_at ON groups
             BEGIN SELECT RAISE(ABORT,'qa'); END;"
        ).unwrap();
        assert!(delete_group(&db, id, &updated.name, updated.revision).is_err());
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_delete").unwrap();
        let current = fetch_skills_by_state(&db, "active").unwrap().remove(0);
        assert_eq!(current.revision, sk.revision);
        assert_eq!(current.group_uuid, *id);
        delete_group(&db, id, &updated.name, updated.revision).unwrap();
        let after = fetch_skills_by_state(&db, "active").unwrap().remove(0);
        assert_eq!(after.group_uuid, UNGROUPED_UUID);
        assert_eq!(after.package_hash, sk.package_hash);
        assert!(list_groups(&db).unwrap().iter().any(|g| g.group_uuid == other.group_uuid));
    }

    #[test]
    fn deleted_import_target_does_not_redirect_new_skills_or_block_replace() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let (sk, _) = install_reviewer_fixture(&tmp, &db, &OperationManager::new());
        let group = save_group(&db, None, "Design", None, None).unwrap();
        let src = tmp.path().join("input");
        let mut paths = Vec::new();
        for slug in ["demo", "another", "code-reviewer", "invalid-target", "ignored"] {
            write_skill_dir(&src, slug, "Example", "Body");
            paths.push(src.join(slug).to_string_lossy().into_owned());
        }
        let inspect = import_inspect(&db, &paths).unwrap();
        assert_eq!(inspect.candidates.len(), 5);
        delete_group(&db, &group.group_uuid, &group.name, group.revision).unwrap();
        let decisions: Vec<_> = inspect.candidates.iter().map(|cand| ImportDecisionInput {
            candidate_id: cand.candidate_id.clone(),
            action: match cand.slug.as_str() {
                "code-reviewer" | "invalid-target" => "replace",
                "another" => "keep_separate",
                "ignored" => "skip",
                _ => "import",
            }.into(),
        }).collect();
        let summary = import_commit(&db, &inspect.staging_id, &group.group_uuid,
            &inspect.candidates, &decisions).unwrap();
        assert_eq!((summary.ok_count, summary.error_count, summary.skipped_count), (1,3,1), "{:?}", summary.lines);
        assert_eq!(summary.lines.iter().filter(|v| v.contains("Nhóm đích")).count(), 2);
        let skills = fetch_skills_by_state(&db, "active").unwrap();
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].skill_uuid, sk.skill_uuid);
        assert_eq!(skills[0].group_uuid, sk.group_uuid);
        assert_ne!(skills[0].package_hash, sk.package_hash);

        // Delete the group between two independent candidate transactions.
        let target = save_group(&db, None, "Batch", None, None).unwrap();
        let batch = import_inspect(&db, &paths[..2]).unwrap();
        let actions: Vec<_> = batch.candidates.iter().map(|cand| ImportDecisionInput {
            candidate_id: cand.candidate_id.clone(),
            action: "import".into(),
        }).collect();
        db.conn.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER remove_target AFTER INSERT ON skills
             BEGIN
               UPDATE skills SET group_uuid='00000000-0000-4000-8000-000000000001' WHERE group_uuid=NEW.group_uuid;
               UPDATE groups SET deleted_at='2026-12-15' WHERE group_uuid=NEW.group_uuid;
             END;"
        ).unwrap();
        let result = import_commit(&db, &batch.staging_id, &target.group_uuid, &batch.candidates, &actions).unwrap();
        assert_eq!((result.ok_count, result.error_count), (1, 1), "{:?}", result.lines);
        assert!(result.lines.iter().any(|v| v.contains("Nhóm đích")));
        assert_eq!(fetch_skills_by_state(&db, "active").unwrap().len(), 2);
    }

    #[test]
    fn reinstall_missing_preserves_shared_consumers() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let (sk, plan_req) = install_reviewer_fixture(&tmp, &db, &ops);
        let agent_root = tmp.path().join("custom-agent-skills");
        let other = agent_save(&db, AgentSaveInput {
            agent_uuid: None, display_name: "Second Agent".into(),
            global_root: agent_root.to_string_lossy().into_owned(),
            supports_project: false, project_subdir: None,
        }).unwrap();
        let old = installations_list(&db).unwrap()[0].physical_key.clone();
        Database::upsert_agent_consumer(&db.conn.lock().unwrap(), &old, &other.agent_uuid,
            "Global", None, "disabled").unwrap();
        let scan = || scan_start(&db, &ops, ScanStartOptions {
            agent_uuids: Some(vec![plan_req.targets[0].agent_uuid.clone()]),
            include_projects: false, codex_config_override: None,
        }, None).unwrap();
        let project = tmp.path().join("project");
        fs::create_dir_all(&project).unwrap();
        let project_install = install_apply(&db, &ops, InstallApplyRequest {
            skill_uuids: plan_req.skill_uuids.clone(),
            targets: vec![InstallTargetSpec {
                agent_uuid: plan_req.targets[0].agent_uuid.clone(),
                scope: "Project".into(),
                project_path: Some(project.to_string_lossy().into_owned()),
            }],
            plan_id: None,
        }, None).unwrap();
        assert_eq!(project_install.ok_count, 1);
        let project_file = project.join(".sandbox/skills/code-reviewer/SKILL.md");
        let project_before = fs::read(&project_file).unwrap();
        let target = agent_root.join("code-reviewer");
        fs::rename(&target, tmp.path().join("moved-outside")).unwrap();
        scan();
        let apply = || install_apply(&db, &ops, InstallApplyRequest {
            skill_uuids: plan_req.skill_uuids.clone(), targets: plan_req.targets.clone(),
            plan_id: Some(install_plan(&db, &plan_req).unwrap().plan_id),
        }, None);
        db.conn.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER fail_repoint BEFORE UPDATE OF physical_key ON agent_consumers
             BEGIN SELECT RAISE(ABORT,'repoint failed'); END;"
        ).unwrap();
        let failed = apply().unwrap();
        assert_eq!(failed.error_count, 1);
        let count: i64 = db.conn.lock().unwrap().query_row(
            "SELECT COUNT(*) FROM agent_consumers WHERE physical_key=?1",
            rusqlite::params![old], |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 2);
        assert!(!target.exists());
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_repoint").unwrap();
        assert_eq!(apply().unwrap().ok_count, 1);
        scan();
        let export = tmp.path().join("reinstalled.zip");
        export_skills(&db, &[sk.skill_uuid.clone()], "zip", &export.to_string_lossy()).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&export).unwrap()).unwrap();
        assert!(archive.by_index(0).unwrap().name().ends_with("SKILL.md"));
        let (backup, _) = create_local_backup(&db, &tmp.path().to_string_lossy(), "manual").unwrap();
        let restored = Database::open(&tmp.path().join("restored")).unwrap();
        restore_local_backup(&restored, &backup.to_string_lossy(), "replace").unwrap();
        let restored_skill = fetch_skills_by_state(&restored, "active").unwrap().remove(0);
        assert_eq!(restored_skill.skill_uuid, sk.skill_uuid);
        assert_eq!(restored_skill.package_hash, sk.package_hash);
        assert_eq!(restored_skill.group_uuid, sk.group_uuid);
        let reopened = Database::open(&tmp.path().join("lib")).unwrap();
        let conn = reopened.conn.lock().unwrap();
        let counts: (i64, i64, i64) = conn.query_row(
            "SELECT COUNT(DISTINCT pi.physical_key), COUNT(*), SUM(ac.availability='disabled')
             FROM physical_installations pi JOIN agent_consumers ac USING(physical_key)
             WHERE pi.presence='present' AND pi.owner_skill_uuid=?1 AND pi.physical_key!=?2
               AND ac.scope='Global'",
            rusqlite::params![sk.skill_uuid, old], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).unwrap();
        assert_eq!(counts, (1, 2, 1));
        assert_eq!(fs::read(&project_file).unwrap(), project_before);
        let projects: i64 = conn.query_row(
            "SELECT COUNT(*) FROM agent_consumers WHERE scope='Project' AND project_uuid IS NOT NULL",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(projects, 1);
    }

    #[test]
    fn test_library_import_editor_conflict_trash_purge_orphan_ac01_to_ac114() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let ops = OperationManager::new();

        let (sk, plan_req) = install_reviewer_fixture(&tmp, &db, &ops);
        let agent_root = tmp.path().join("custom-agent-skills");
        let installed = installations_list(&db).unwrap().remove(0);
        let file=agent_root.join("code-reviewer/SKILL.md");
        let original=fs::read(&file).unwrap();
        let remove=||uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:installed.physical_key.clone(),confirm_unmanaged:false}]);
        fs::write(&file,b"changed externally").unwrap();
        assert!(remove().is_err());
        assert_eq!(fs::read(&file).unwrap(),b"changed externally");
        fs::write(&file,&original).unwrap();
        db.conn.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER fail_remove BEFORE DELETE ON agent_consumers
             BEGIN SELECT RAISE(ABORT,'rollback uninstall'); END;"
        ).unwrap();
        assert!(remove().is_err());
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(installations_list(&db).unwrap().len(), 1);
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_remove").unwrap();
        assert_eq!(remove().unwrap().ok_count,1);
        let again = install_plan(&db,&plan_req).unwrap();
        let retry = |id|install_apply(&db,&ops,InstallApplyRequest{skill_uuids:plan_req.skill_uuids.clone(),targets:plan_req.targets.clone(),plan_id:Some(id)},None);
        assert!(retry("stale".into()).is_err());
        assert!(!file.exists());
        db.conn.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER fail_install BEFORE INSERT ON agent_consumers
             BEGIN SELECT RAISE(ABORT,'rollback install'); END;"
        ).unwrap();
        assert!(retry(again.plan_id.clone()).is_err());
        assert!(!file.exists());
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_install").unwrap();
        assert_eq!(retry(again.plan_id).unwrap().ok_count,1);
        assert_eq!(installations_list(&db).unwrap().len(),1);
        assert_eq!(fs::read(file).unwrap(),original);

        // 4. §6.1: Changing agent global_root MUST be blocked while active install exists
        let edit_err = agent_save(
            &db,
            AgentSaveInput {
                agent_uuid: Some(plan_req.targets[0].agent_uuid.clone()),
                display_name: "Sandbox Agent".into(),
                global_root: tmp.path().join("other-root").to_string_lossy().to_string(),
                supports_project: true,
                project_subdir: Some(".sandbox/skills".into()),
            },
        );
        assert!(edit_err.is_err());

        // 5. Editor conflict (§22.1): save v2, then try committing with stale base_hash
        let v2_md = "---\nname: code-reviewer\ndescription: Reviews PRs v2\n---\n\nBody v2\n";
        let res_v2 = editor_commit(&db, &sk.skill_uuid, v2_md, &sk.package_hash, false).unwrap();
        let updated = match res_v2 {
            EditorCommitResult::Saved { skill } => skill,
            other => panic!("Expected Saved, got {:?}", other),
        };
        assert_eq!(updated.revision, sk.revision + 1);

        let stale_res = editor_commit(
            &db,
            &sk.skill_uuid,
            "---\nname: code-reviewer\ndescription: Stale edit\n---\n\nStale body\n",
            &sk.package_hash, // stale base_hash!
            false,
        )
        .unwrap();
        assert!(matches!(stale_res, EditorCommitResult::Conflict { .. }));

        // Resolve editor conflict with keep_separate=true -> creates new skill UUID!
        let sep_res = editor_commit(
            &db,
            &sk.skill_uuid,
            "---\nname: code-reviewer\ndescription: Separate edit\n---\n\nSeparate body\n",
            &sk.package_hash,
            true,
        )
        .unwrap();
        let sep = match sep_res {
            EditorCommitResult::Saved { skill } => skill,
            other => panic!("Expected Saved for keep_separate, got {:?}", other),
        };
        assert_ne!(sep.skill_uuid, sk.skill_uuid);

        // 6. AC106: install_plan with v2 MUST NOT overwrite existing v1 on disk; must report blocked_update
        let plan2 = install_plan(&db, &plan_req).unwrap();
        assert_eq!(plan2.ready_count, 0);
        assert_eq!(plan2.blocked_count, 1);
        assert!(!plan2.can_commit);

        // 7. AC107: update_conflict_apply creates pre-backup ZIP & atomically swaps via APFS RENAME_SWAP
        let installs_before = installations_list(&db).unwrap();
        assert_eq!(installs_before.len(), 1);
        let pkey = installs_before[0].physical_key.clone();
        let upd_sum = update_conflict_apply(
            &db,
            &ops,
            UpdateConflictApplyRequest {
                targets: vec![UpdateConflictTargetInput {
                    physical_key: pkey.clone(),
                    skill_uuid: sk.skill_uuid.clone(),
                    confirm_unmanaged_overwrite: false,
                }],
            },
        )
        .unwrap();
        assert_eq!(upd_sum.ok_count, 1);
        let on_disk_v2 = fs::read_to_string(agent_root.join("code-reviewer/SKILL.md")).unwrap();
        assert!(on_disk_v2.contains("Body v2"));
        assert!(tmp.path().join("lib/backups/pre-update").exists());

        // 8. §22.3 & AC114: Trash -> Purge keeps orphan installation intact and uninstallable!
        delete_skills_to_trash(&db, &[sk.skill_uuid.clone()]).unwrap();
        purge_from_trash(&db, &sk.skill_uuid).unwrap();
        assert!(agent_root.join("code-reviewer/SKILL.md").exists()); // Invariant #6: Purge != Uninstall
        let orphans = installations_list(&db).unwrap();
        assert_eq!(orphans.len(), 1);
        assert!(orphans[0].owner_skill_uuid.is_none());

        // Uninstall orphan cleanly using migrated physical_key
        let orphan_pkey = orphans[0].physical_key.clone();
        let uninst = uninstall_apply(
            &db,
            &ops,
            vec![UninstallTargetInput {
                physical_key: orphan_pkey,
                confirm_unmanaged: false,
            }],
        )
        .unwrap();
        assert_eq!(uninst.ok_count, 1);
        assert!(!agent_root.join("code-reviewer").exists());

        // Delete group moves remaining skill cleanly
        delete_group(&db, &sk.group_uuid, &sk.group_name, 1).unwrap();
    }

    #[test]
    fn test_scanner_unmanaged_autolink_protected_codex_disabled_permission_denied() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let ops = OperationManager::new();

        // Import 1 skill into Library
        let src = tmp.path().join("src");
        write_skill_dir(&src, "matched-skill", "Same content skill", "Exact body");
        let insp =
            import_inspect(&db, &[src.join("matched-skill").to_string_lossy().to_string()])
                .unwrap();
        import_commit(
            &db,
            &insp.staging_id,
            UNGROUPED_UUID,
            &insp.candidates,
            &[ImportDecisionInput {
                candidate_id: insp.candidates[0].candidate_id.clone(),
                action: "import".into(),
            }],
        )
        .unwrap();
        let lib_skill = fetch_skills_by_state(&db, "active").unwrap().pop().unwrap();

        // Setup custom agent root containing:
        // (a) matched-skill (exact same hash -> auto-link unmanaged WITHOUT granting mutation permission! AC109)
        // (b) brand-new-skill (untracked)
        let custom_root = tmp.path().join("agent-root");
        write_skill_dir(&custom_root, "matched-skill", "Same content skill", "Exact body");
        write_skill_dir(&custom_root, "brand-new-skill", "Untracked skill", "Brand new");

        // Also setup a read-only / protected root
        let prot_root = tmp.path().join("plugins/protected-skills");
        write_skill_dir(&prot_root, "sys-plugin", "Protected plugin skill", "Readonly body");

        let ag = agent_save(
            &db,
            AgentSaveInput {
                agent_uuid: None,
                display_name: "Custom Scanner Agent".into(),
                global_root: custom_root.to_string_lossy().to_string(),
                supports_project: false,
                project_subdir: None,
            },
        )
        .unwrap();
        scan_root_add(&db, &prot_root.to_string_lossy(), "Global", Some(&ag.agent_uuid)).unwrap();

        // Also setup a chmod 000 root to verify permission_denied handling (AC16, AC112)
        let denied_root = tmp.path().join("denied-root");
        fs::create_dir_all(&denied_root).unwrap();
        fs::set_permissions(&denied_root, fs::Permissions::from_mode(0o000)).unwrap();
        scan_root_add(&db, &denied_root.to_string_lossy(), "Global", Some(&ag.agent_uuid)).unwrap();

        // Run scan scoped to our sandbox custom agent
        let scan_res = scan_start(
            &db,
            &ops,
            ScanStartOptions {
                agent_uuids: Some(vec![ag.agent_uuid.clone()]),
                include_projects: false,
                codex_config_override: None,
            },
            None,
        )
        .unwrap();

        // Restore permissions so tempdir cleanup succeeds
        fs::set_permissions(&denied_root, fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(scan_res.errors.len(), 1);
        assert!(scan_res.total_skills >= 3);

        // Verify matched-skill was auto-linked with ownership = 'unmanaged' (AC109!)
        let installs = installations_list(&db).unwrap();
        let matched_inst = installs
            .iter()
            .find(|i| i.canonical_path.ends_with("matched-skill"))
            .unwrap();
        assert_eq!(
            matched_inst.owner_skill_uuid.as_deref(),
            Some(lib_skill.skill_uuid.as_str())
        );
        assert_eq!(matched_inst.ownership, "unmanaged");

        // AC108: Attempting to uninstall unmanaged WITHOUT confirm_unmanaged MUST fail!
        let err = uninstall_apply(
            &db,
            &ops,
            vec![UninstallTargetInput {
                physical_key: matched_inst.physical_key.clone(),
                confirm_unmanaged: false,
            }],
        );
        assert!(err.is_err());

        // GAP-03: install_plan on hash-equal unmanaged target returns link_count=1 and can_commit=true!
        let link_plan = install_plan(
            &db,
            &InstallPlanRequest {
                skill_uuids: vec![lib_skill.skill_uuid.clone()],
                targets: vec![InstallTargetSpec {
                    agent_uuid: ag.agent_uuid.clone(),
                    scope: "Global".into(),
                    project_path: None,
                }],
            },
        )
        .unwrap();
        assert_eq!(link_plan.link_count, 1);
        assert!(link_plan.can_commit);

        // AC111: Adopting brand-new-skill succeeds (ownership='adopted'), while sys-plugin stays 'protected'
        let brand_new = scan_res
            .observations
            .iter()
            .find(|o| o.slug == "brand-new-skill")
            .unwrap();
        let sys_plug = scan_res
            .observations
            .iter()
            .find(|o| o.slug == "sys-plugin")
            .unwrap();
        let adopt_sum = scan_adopt(
            &db,
            &ops,
            ScanAdoptRequest {
                run_uuid: scan_res.run_uuid.clone(),
                group_uuid: None,
                items: vec![
                    ScanAdoptItemInput {
                        candidate_id: brand_new.candidate_id.clone(),
                        action: "import".into(),
                        allow_sensitive: false,
                    },
                    ScanAdoptItemInput {
                        candidate_id: sys_plug.candidate_id.clone(),
                        action: "import".into(),
                        allow_sensitive: false,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(adopt_sum.linked_count, 1); // only writable adopted
        assert_eq!(adopt_sum.skipped_count, 1); // protected skipped for ownership change

        let installs_after = installations_list(&db).unwrap();
        let bn_inst = installs_after
            .iter()
            .find(|i| i.canonical_path.ends_with("brand-new-skill"))
            .unwrap();
        let sp_inst = installs_after
            .iter()
            .find(|i| i.canonical_path.ends_with("sys-plugin"))
            .unwrap();
        assert_eq!(bn_inst.ownership, "adopted");
        assert_eq!(sp_inst.ownership, "protected");
    }

    #[test]
    fn test_export_and_local_backup_restore_roundtrip() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let src = tmp.path().join("src");
        write_skill_dir(&src, "backup-demo", "Backup test skill", "Payload 123");
        let insp =
            import_inspect(&db, &[src.join("backup-demo").to_string_lossy().to_string()]).unwrap();
        import_commit(
            &db,
            &insp.staging_id,
            UNGROUPED_UUID,
            &insp.candidates,
            &[ImportDecisionInput {
                candidate_id: insp.candidates[0].candidate_id.clone(),
                action: "import".into(),
            }],
        )
        .unwrap();
        let sk = fetch_skills_by_state(&db, "active").unwrap().pop().unwrap();

        let next_root=tmp.path().join("moved");
        let initial_root=db.root_path();
        let moved=crate::services::transfer::migrate_storage_root(&db,next_root.to_str().unwrap()).unwrap();
        crate::core::db::write_root(initial_root.clone(),std::path::Path::new(&moved)).unwrap();
        let reopened=Database::open(&crate::core::db::read_root(initial_root).unwrap()).unwrap();
        assert_eq!(fetch_skills_by_state(&reopened,"active").unwrap()[0].package_hash,sk.package_hash);
        assert!(crate::services::transfer::migrate_storage_root(&db,src.to_str().unwrap()).is_err());
        assert!(src.join("backup-demo/SKILL.md").exists());
        drop(reopened);
        // Export ZIP
        let exp_zip = tmp.path().join("exported.zip");
        let exp_res = export_skills(
            &db,
            &[sk.skill_uuid.clone()],
            "zip",
            &exp_zip.to_string_lossy(),
        )
        .unwrap();
        assert_eq!(exp_res.ok_count, 1);
        assert!(exp_zip.is_file());
        let mut zip = zip::ZipArchive::new(fs::File::open(&exp_zip).unwrap()).unwrap();
        assert!(zip.by_index(0).unwrap().name().ends_with("SKILL.md"));

        db.conn.lock().unwrap().execute(
            "INSERT INTO catalog_repos(repo_id,canonical_repo,enabled,deleted_at) VALUES
            ('off','org/disabled',0,NULL),('gone','org/gone',0,'2026-01-01')", [],
        ).unwrap();
        // Full local backup -> restore into fresh DB
        let bak_dir = tmp.path().join("bak-dir");
        fs::create_dir_all(&bak_dir).unwrap();
        let (bak_path, _hash) =
            create_local_backup(&db, &bak_dir.to_string_lossy(), "manual").unwrap();
        assert!(bak_path.exists());

        let db2 = Database::open(&tmp.path().join("lib2")).unwrap();
        let rest_res = restore_local_backup(&db2, &bak_path.to_string_lossy(), "replace").unwrap();
        assert_eq!(rest_res.ok_count, 1);
        let restored = fetch_skills_by_state(&db2, "active").unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].slug, "backup-demo");
        let count: i64 = db2.conn.lock().unwrap().query_row(
            "SELECT count(*) FROM catalog_repos WHERE enabled=0 AND
             ((repo_id='off' AND deleted_at IS NULL) OR (repo_id='gone' AND deleted_at IS NOT NULL))",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(count, 2);
    }
}

#[cfg(test)]
mod tests_gate_c {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use std::collections::HashMap;
    use std::fs;
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use crate::core::db::Database;
    use crate::core::models::UNGROUPED_UUID;
    use crate::core::ops::OperationManager;
    use crate::services::agents::{agent_save, AgentSaveInput};
    use crate::services::cloud_restore::{cloud_restore_apply, cloud_restore_plan, CloudRestoreRequest};
    use crate::services::cloud_sync::{
        sync_account_status, sync_delete_cloud_data, sync_first_setup, sync_list_conflict_backups,
        sync_now, sync_now_with_mode, DriveConfig, ReviewedChoice,
    };
    use crate::services::installer::{install_apply, InstallApplyRequest, InstallTargetSpec};
    use crate::services::library::{delete_skills_to_trash, editor_commit, fetch_skills_by_state};
    use crate::services::marketplace::{
        marketplace_add_repo, marketplace_download, marketplace_inspect_url,
        marketplace_list_entries, marketplace_refresh_index, GitHubConfig,
        MarketplaceDownloadRequest,
    };
    use crate::services::oauth::{
        complete_oauth_session, oauth_sign_out, start_oauth_session, OAuthConfig,
    };
    use crate::services::token_store::{InMemoryTokenStore, TokenStore};
    use crate::services::transfer::{import_commit, import_inspect, ImportDecisionInput};

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> (String, String, HashMap<String, String>, Vec<u8>) {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut header_end = None;
        let mut content_len = 0usize;
        loop {
            let n = stream.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if header_end.is_none() {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    let hdr_str = String::from_utf8_lossy(&buf[..pos]);
                    for line in hdr_str.lines().skip(1) {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                }
            }
            if let Some(he) = header_end {
                if buf.len() >= he + content_len {
                    break;
                }
            }
        }
        let he = header_end.unwrap_or(buf.len());
        let hdr_str = String::from_utf8_lossy(&buf[..he.saturating_sub(4)]).to_string();
        let mut lines = hdr_str.lines();
        let req_line = lines.next().unwrap_or("");
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("GET").to_string();
        let path = parts.next().unwrap_or("/").to_string();
        let mut headers = HashMap::new();
        for l in lines {
            if let Some((k, v)) = l.split_once(':') {
                headers.insert(k.trim().to_lowercase(), v.trim().to_string());
            }
        }
        let body = if he <= buf.len() { buf[he..].to_vec() } else { Vec::new() };
        (method, path, headers, body)
    }

    async fn write_http_response(
        stream: &mut tokio::net::TcpStream,
        status: &str,
        content_type: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
    ) {
        let mut hdr = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            status,
            content_type,
            body.len()
        );
        for (k, v) in extra_headers {
            hdr.push_str(&format!("{}: {}\r\n", k, v));
        }
        hdr.push_str("\r\n");
        let _ = stream.write_all(hdr.as_bytes()).await;
        let _ = stream.write_all(body).await;
        let _ = stream.shutdown().await;
    }

    #[tokio::test]
    async fn test_marketplace_github_mock_index_branch_slash_status_and_download() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);

        let skill_md_ok = "---\nname: git-helper\ndescription: Helps with Git workflows\n---\n\nSafe instructions.\n";
        let skill_md_blocked = "---\nname: secret-leak\ndescription: Leaks token\n---\n\nAKIAIOSFODNN7EXAMPLE\n";

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (method, path, headers, _) = read_http_request(&mut stream).await;
                let _ = method;
                if path == "/repos/demo/skills" {
                    let body = serde_json::json!({"default_branch":"main","license":{"spdx_id":"MIT"}}).to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], body.as_bytes()).await;
                } else if path.starts_with("/repos/demo/skills/branches") {
                    let body = serde_json::json!([
                        {"name":"main","commit":{"sha":"sha_main_111"}},
                        {"name":"feature/v2","commit":{"sha":"sha_feat_222"}}
                    ])
                    .to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], body.as_bytes()).await;
                } else if path.starts_with("/repos/demo/skills/git/trees/main") {
                    if headers.get("if-none-match").map(String::as_str) == Some("\"etag-v1\"") {
                        write_http_response(&mut stream, "304 Not Modified", "application/json", &[], b"").await;
                    } else {
                        let body = serde_json::json!({
                            "sha":"sha_main_111",
                            "truncated":false,
                            "tree":[
                                {"path":"dev/git-helper/SKILL.md","type":"blob","size":100},
                                {"path":"dev/secret-leak/SKILL.md","type":"blob","size":100}
                            ]
                        })
                        .to_string();
                        write_http_response(&mut stream, "200 OK", "application/json", &[("ETag", "\"etag-v1\"")], body.as_bytes()).await;
                    }
                } else if path.starts_with("/repos/demo/skills/git/trees/feature/v2") {
                    let body = serde_json::json!({
                        "sha":"sha_feat_222",
                        "truncated":false,
                        "tree":[{"path":"dev/git-helper/SKILL.md","type":"blob","size":100}]
                    })
                    .to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], body.as_bytes()).await;
                } else if path.ends_with("/dev/git-helper/SKILL.md") {
                    write_http_response(&mut stream, "200 OK", "text/plain", &[], skill_md_ok.as_bytes()).await;
                } else if path.ends_with("/dev/secret-leak/SKILL.md") {
                    write_http_response(&mut stream, "200 OK", "text/plain", &[], skill_md_blocked.as_bytes()).await;
                } else {
                    write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await;
                }
            }
        });

        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let cfg = GitHubConfig {
            api_base: base.clone(),
            raw_base: base.clone(),
        };

        let repo = marketplace_add_repo(&db, "demo/skills").unwrap();
        marketplace_refresh_index(&db, Some(&repo.repo_id), Some(cfg.clone())).await.unwrap();
        db.conn.lock().unwrap().execute(
            "UPDATE catalog_entries SET category='Prompt AI', description='code prompt' WHERE canonical_repo='demo/skills'",
            [],
        ).unwrap();
        // Second refresh hits ETag 304 cleanly!
        marketplace_refresh_index(&db, Some(&repo.repo_id), Some(cfg.clone())).await.unwrap();

        let entries = marketplace_list_entries(&db, "", None, Some("demo/skills")).unwrap();
        assert_eq!(entries.len(), 2);
        let ok_e = entries.iter().find(|e| e.name == "git-helper").unwrap();
        let blk_e = entries.iter().find(|e| e.name == "secret-leak").unwrap();
        assert_eq!(ok_e.status, "Chưa tải");
        assert_eq!(blk_e.status, "Bị chặn");

        assert_eq!(ok_e.category, "Coding");
        let filtered = marketplace_list_entries(&db, "", Some("Coding"), Some("demo/skills")).unwrap();
        assert!(filtered.iter().any(|entry| entry.key == ok_e.key));
        marketplace_add_repo(&db, "demo/invalid").unwrap();
        assert!(marketplace_refresh_index(&db, None, Some(cfg.clone())).await.is_err());
        let repos = crate::services::marketplace::marketplace_list_repos(&db).unwrap();
        assert!(repos.iter().any(|r| r.repo == "demo/invalid" && r.state.starts_with("Lỗi")));
        assert!(repos.iter().any(|r| r.repo == "demo/skills" && r.count == 2));
        // Inspect branch-with-slash URL (AC35)
        let inspected = marketplace_inspect_url(
            &db,
            "https://github.com/demo/skills/blob/feature/v2/dev/git-helper/SKILL.md",
            Some(cfg.clone()),
        )
        .await
        .unwrap();
        assert_eq!(inspected.commit_sha, "sha_feat_222");
        assert_eq!(inspected.path, "dev/git-helper");

        // Download safe skill -> status transitions to "Đã tải" (and NEVER auto-installs!)
        let downloaded = marketplace_download(
            &db,
            MarketplaceDownloadRequest {
                repo: ok_e.repo.clone(),
                path: ok_e.path.clone(),
                commit_sha: ok_e.commit_sha.clone(),
                files: ok_e.files.clone(),
                license: ok_e.license.clone(),
                requirements: ok_e.requirements.clone(),
                group_uuid: None,
                accept_review_risk: false,
                conflict_action: None,
                git_ref: None,
                target_skill_uuid: None,
            },
            Some(cfg.clone()),
        )
        .await
        .unwrap();
        assert!(downloaded.installed_agents.is_empty());

        let entries_after = marketplace_list_entries(&db, "", None, Some("demo/skills")).unwrap();
        assert_eq!(
            entries_after.iter().find(|e| e.name == "git-helper").unwrap().status,
            "Đã tải"
        );

        // Move downloaded skill to Trash -> status transitions to "Trong thùng rác" (GAP-06!)
        delete_skills_to_trash(&db, &[downloaded.skill_uuid]).unwrap();
        let entries_trash = marketplace_list_entries(&db, "", None, Some("demo/skills")).unwrap();
        assert_eq!(
            entries_trash.iter().find(|e| e.name == "git-helper").unwrap().status,
            "Trong thùng rác"
        );
    }

    #[tokio::test]
    async fn test_oauth_pkce_multi_head_drive_sync_reset_and_cloud_restore() {
        run_cloud_conflict(false).await;
    }

    #[tokio::test]
    async fn remote_choice_rejects_stale_metadata() {
        run_cloud_conflict(true).await;
    }

    async fn run_cloud_conflict(keep_remote: bool) {
        // Shared in-memory mock Google OAuth + Google Drive v3 appDataFolder server
        #[derive(Default)]
        struct MockGoogleState {
            files: HashMap<String, (String, Vec<u8>)>, // id -> (name, bytes)
            next_id: usize,
            active_sub: String,
            active_nonce: String,
            order_log: Vec<String>,
            fail_delete: bool,
            deny_marker: Option<&'static str>,
            fail_after_denial: bool,
            fail_list: bool,
            lose_marker_response: bool,
            lose_revision_response: bool,
        }
        let state = Arc::new(Mutex::new(MockGoogleState {
            active_sub: "sub-user-A".into(),
            ..Default::default()
        }));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);
        let st_srv = Arc::clone(&state);
        let base_srv = base.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (method, path, _headers, body) = read_http_request(&mut stream).await;
                if method == "POST" && path == "/token" {
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
                        let payload = URL_SAFE_NO_PAD.encode(
                            serde_json::json!({
                                "iss": base_srv,
                                "aud": "test-client-id",
                                "sub": st.active_sub,
                                "nonce": st.active_nonce,
                                "exp": chrono::Utc::now().timestamp() + 3600,
                                "email": format!("{}@example.com", st.active_sub),
                                "name": "Tester"
                            })
                            .to_string(),
                        );
                        let id_tok = format!("{}.{}.sig", header, payload);
                        serde_json::json!({
                            "access_token": "mock_access_tok",
                            "refresh_token": "mock_refresh_tok",
                            "id_token": id_tok,
                            "expires_in": 3600,
                            "scope": "openid email profile https://www.googleapis.com/auth/drive.appdata"
                        })
                        .to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "POST" && path == "/revoke" {
                    write_http_response(&mut stream, "200 OK", "application/json", &[], b"{}").await;
                } else if method == "GET" && path.starts_with("/drive/v3/files?") {
                    if std::mem::take(&mut st_srv.lock().unwrap().fail_list) {
                        write_http_response(&mut stream, "403 Forbidden", "application/json", &[], b"{}").await;
                        continue;
                    }
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let list: Vec<_> = st
                            .files
                            .iter()
                            .map(|(id, (name, data))| serde_json::json!({"id": id, "name": name, "size": data.len().to_string()}))
                            .collect();
                        if path.contains("pageToken=last") {
                            serde_json::json!({"files": list}).to_string()
                        } else {
                            let first: Vec<_> = (0..1000).map(|n| serde_json::json!({
                                "id": format!("other-{n}"), "name": format!("other-{n}"), "size": "0"
                            })).collect();
                            serde_json::json!({"files": first, "nextPageToken":"last"}).to_string()
                        }
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "GET" && path.starts_with("/drive/v3/files/") {
                    let fid = path
                        .trim_start_matches("/drive/v3/files/")
                        .split('?')
                        .next()
                        .unwrap_or("");
                    let data = st_srv.lock().unwrap().files.get(fid).map(|(_, d)| d.clone());
                    match data {
                        Some(bytes) => write_http_response(&mut stream, "200 OK", "application/octet-stream", &[], &bytes).await,
                        None => write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await,
                    }
                } else if method == "POST" && path.starts_with("/upload/drive/v3/files") {
                    // Parse simple multipart body: part 1 JSON metadata, part 2 raw bytes
                    let raw = String::from_utf8_lossy(&body);
                    let first_line = raw.lines().next().unwrap_or("").trim();
                    let boundary = first_line.to_string();
                    let mut name = "unknown".to_string();
                    let mut file_bytes = Vec::new();
                    if !boundary.is_empty() {
                        let b_bytes = boundary.as_bytes();
                        let mut positions = Vec::new();
                        let mut idx = 0;
                        while idx + b_bytes.len() <= body.len() {
                            if &body[idx..idx + b_bytes.len()] == b_bytes {
                                positions.push(idx);
                                idx += b_bytes.len();
                            } else {
                                idx += 1;
                            }
                        }
                        if positions.len() >= 3 {
                            let part1 = &body[positions[0] + b_bytes.len()..positions[1]];
                            if let Some(p1_end) = part1.windows(4).position(|w| w == b"\r\n\r\n") {
                                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&part1[p1_end + 4..]) {
                                    if let Some(n) = v.get("name").and_then(|s| s.as_str()) {
                                        name = n.to_string();
                                    }
                                }
                            }
                            let part2 = &body[positions[1] + b_bytes.len()..positions[2]];
                            if let Some(p2_end) = part2.windows(4).position(|w| w == b"\r\n\r\n") {
                                let mut content = &part2[p2_end + 4..];
                                if content.ends_with(b"\r\n") {
                                    content = &content[..content.len() - 2];
                                }
                                file_bytes = content.to_vec();
                            }
                        }
                    }
                    if name.starts_with("reset-") {
                        let denied = st_srv.lock().unwrap().deny_marker.take();
                        if let Some(status) = denied {
                            {
                                let mut state = st_srv.lock().unwrap();
                                state.fail_list = std::mem::take(&mut state.fail_after_denial);
                            }
                            write_http_response(&mut stream, status, "application/json", &[], b"{}").await;
                            continue;
                        }
                    }
                    let resp = {
                        let mut st = st_srv.lock().unwrap();
                        st.next_id += 1;
                        let fid = format!("f{}", st.next_id);
                        st.order_log.push(format!("UPLOAD:{}", name));
                        let lost = name.starts_with("reset-") && std::mem::take(&mut st.lose_marker_response)
                            || name.starts_with("rev-")
                            && std::mem::take(&mut st.lose_revision_response);
                        st.files.insert(fid.clone(), (name, file_bytes));
                        if lost {
                            "{}".into()
                        } else {
                            serde_json::json!({"id": fid}).to_string()
                        }
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "DELETE" && path.starts_with("/drive/v3/files/") {
                    let fid = path.trim_start_matches("/drive/v3/files/");
                    let fail = std::mem::take(&mut st_srv.lock().unwrap().fail_delete);
                    if fail {
                        write_http_response(
                            &mut stream,
                            "403 Forbidden",
                            "application/json",
                            &[],
                            b"{}",
                        )
                        .await;
                        continue;
                    }
                    {
                        let mut st = st_srv.lock().unwrap();
                        if let Some((name, _)) = st.files.remove(fid) {
                            st.order_log.push(format!("DELETE:{}", name));
                        }
                    }
                    write_http_response(&mut stream, "204 No Content", "text/plain", &[], b"").await;
                } else {
                    write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await;
                }
            }
        });

        let oauth_cfg = OAuthConfig {
            client_id: "test-client-id".into(),
            client_secret: None,
            auth_url: format!("{}/auth", base),
            token_url: format!("{}/token", base),
            revoke_url: format!("{}/revoke", base),
            userinfo_url: format!("{}/userinfo", base),
        };
        let drive_cfg = DriveConfig {
            api_base: base.clone(),
            retry_delays_ms: vec![10],
        };

        // Helper to complete OAuth PKCE loopback sign-in on a DB
        async fn sign_in_mock(
            db: &Database,
            store: Arc<dyn TokenStore>,
            oauth_cfg: OAuthConfig,
            state: &Arc<Mutex<MockGoogleState>>,
            sub: &str,
        ) -> crate::services::oauth::OAuthSignInOutcome {
            let (start, session) = start_oauth_session(oauth_cfg).await.unwrap();
            {
                let mut st = state.lock().unwrap();
                st.active_sub = sub.into();
                st.active_nonce = session.nonce.clone();
            }
            let cb_url = format!("{}?code=mock_code&state={}", start.redirect_uri, start.state);
            let hit = tokio::spawn(async move {
                let _ = reqwest::get(&cb_url).await;
            });
            let out = complete_oauth_session(db, store, session, 10).await.unwrap();
            let _ = hit.await;
            out
        }

        // Device A setup: import 1 skill, install to a custom agent, sign in, upload_local
        let tmp_a = tempdir().unwrap();
        let db_a = Database::open(&tmp_a.path().join("lib_a")).unwrap();
        let ops_a = OperationManager::new();
        let store_a: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());

        let src_dir = tmp_a.path().join("src/cloud-skill");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(
            src_dir.join("SKILL.md"),
            "---\nname: cloud-skill\ndescription: Synced across devices\n---\n\nVersion 1\n",
        )
        .unwrap();
        let insp = import_inspect(&db_a, &[src_dir.to_string_lossy().to_string()]).unwrap();
        import_commit(
            &db_a,
            &insp.staging_id,
            UNGROUPED_UUID,
            &insp.candidates,
            &[ImportDecisionInput {
                candidate_id: insp.candidates[0].candidate_id.clone(),
                action: "import".into(),
            }],
        )
        .unwrap();
        let sk_a = fetch_skills_by_state(&db_a, "active").unwrap().pop().unwrap();

        let ag_a_root = tmp_a.path().join("ag_a");
        fs::create_dir_all(&ag_a_root).unwrap();
        let ag_a = agent_save(
            &db_a,
            AgentSaveInput {
                agent_uuid: None,
                display_name: "My Custom Agent".into(),
                global_root: ag_a_root.to_string_lossy().to_string(),
                supports_project: true,
                project_subdir: Some(".myag/skills".into()),
            },
        )
        .unwrap();
        install_apply(
            &db_a,
            &ops_a,
            InstallApplyRequest {
                skill_uuids: vec![sk_a.skill_uuid.clone()],
                targets: vec![InstallTargetSpec {
                    agent_uuid: ag_a.agent_uuid.clone(),
                    scope: "Global".into(),
                    project_path: None,
                }],
                plan_id: None,
            },
            None,
        )
        .unwrap();

        let sign_a = sign_in_mock(&db_a, Arc::clone(&store_a), oauth_cfg.clone(), &state, "sub-user-A").await;
        assert!(sign_a.needs_first_setup);

        let sync_a = sync_first_setup(
            &db_a,
            &ops_a,
            Arc::clone(&store_a),
            "upload_local",
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
        )
        .await
        .unwrap();
        assert_eq!(sync_a.status, "synced");
        assert_eq!(sync_a.uploaded_packages, 1);

        // Device B setup: sign in as same user, download_remote, verify skill downloaded & zero OS paths leaked!
        let tmp_b = tempdir().unwrap();
        let db_b = Database::open(&tmp_b.path().join("lib_b")).unwrap();
        let ops_b = OperationManager::new();
        let store_b: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());
        sign_in_mock(&db_b, Arc::clone(&store_b), oauth_cfg.clone(), &state, "sub-user-A").await;

        let before = state.lock().unwrap().order_log.len();
        assert!(sync_first_setup(&db_b,&ops_b,Arc::clone(&store_b),"upload_local",Some(drive_cfg.clone()),Some(oauth_cfg.clone())).await.is_err());
        assert!(sync_account_status(&db_b).unwrap().needs_first_setup);
        assert!(!state.lock().unwrap().order_log[before..].iter().any(|s|s.starts_with("UPLOAD:")));
        let sync_b = sync_first_setup(
            &db_b,
            &ops_b,
            Arc::clone(&store_b),
            "download_remote",
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
        )
        .await
        .unwrap();
        assert_eq!(sync_b.status, "synced");
        assert_eq!(sync_b.downloaded_packages, 1);
        let skills_b = fetch_skills_by_state(&db_b, "active").unwrap();
        assert_eq!(skills_b.len(), 1);
        assert_eq!(skills_b[0].skill_uuid, sk_a.skill_uuid);

        // Test Cross-Device Restore (GAP-20 custom agent lock + AC53 duplicate canonical project path!)
        let dev_a_uuid = sync_a.account.device_uuid.clone();
        let ag_b_root = tmp_b.path().join("ag_b");
        fs::create_dir_all(&ag_b_root).unwrap();
        let ag_b = agent_save(
            &db_b,
            AgentSaveInput {
                agent_uuid: None,
                display_name: "Device B Agent".into(),
                global_root: ag_b_root.to_string_lossy().to_string(),
                supports_project: false,
                project_subdir: None,
            },
        )
        .unwrap();

        // GAP-20: Unmapped custom agent MUST fail!
        let unmapped_err = cloud_restore_plan(
            &db_b,
            &CloudRestoreRequest {
                source_device_uuid: dev_a_uuid.clone(),
                selected_skill_uuids: vec![sk_a.skill_uuid.clone()],
                agent_mappings: HashMap::new(),
                project_mappings: HashMap::new(),
                include_project_scope: false,
                selected_agents: None,
            },
        );
        assert!(unmapped_err.is_err());

        // AC53: Duplicate canonical project mapping MUST fail!
        let dup_proj_dir = tmp_b.path().join("proj-shared");
        fs::create_dir_all(&dup_proj_dir).unwrap();
        let mut dup_pmap = HashMap::new();
        dup_pmap.insert("p1".into(), dup_proj_dir.to_string_lossy().to_string());
        dup_pmap.insert("p2".into(), format!("{}/.", dup_proj_dir.to_string_lossy()));
        let dup_err = cloud_restore_plan(
            &db_b,
            &CloudRestoreRequest {
                source_device_uuid: dev_a_uuid.clone(),
                selected_skill_uuids: vec![sk_a.skill_uuid.clone()],
                agent_mappings: HashMap::from([(ag_a.adapter_key.clone(), ag_b.agent_uuid.clone())]),
                project_mappings: dup_pmap,
                include_project_scope: false,
                selected_agents: None,
            },
        );
        assert!(dup_err.is_err());

        // Mapped custom agent succeeds and installs atomically!
        let restore_sum = cloud_restore_apply(
            &db_b,
            &ops_b,
            &CloudRestoreRequest {
                source_device_uuid: dev_a_uuid.clone(),
                selected_skill_uuids: vec![sk_a.skill_uuid.clone()],
                agent_mappings: HashMap::from([(ag_a.adapter_key.clone(), ag_b.agent_uuid.clone())]),
                project_mappings: HashMap::new(),
                include_project_scope: false,
                selected_agents: None,
            },
            None,
        )
        .unwrap();
        assert_eq!(restore_sum.ok_count, 1);
        assert!(ag_b_root.join("cloud-skill/SKILL.md").exists());

        if keep_remote {
            super::library::update_skill_metadata(&db_a, &sk_a.skill_uuid, "Name from A", "", UNGROUPED_UUID, None).unwrap();
        }
        // Simulate content conflict: Device A edits to v2 & syncs, Device B edits to v3 & syncs!
        editor_commit(
            &db_a,
            &sk_a.skill_uuid,
            "---\nname: cloud-skill\ndescription: v2 from A\n---\n\nVersion 2A\n",
            &sk_a.package_hash,
            false,
        )
        .unwrap();
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone()))
            .await
            .unwrap();

        editor_commit(
            &db_b,
            &skills_b[0].skill_uuid,
            "---\nname: cloud-skill\ndescription: v3 from B\n---\n\nVersion 3B\n",
            &skills_b[0].package_hash,
            false,
        )
        .unwrap();
        let conflict_res = sync_now(&db_b, &ops_b, Arc::clone(&store_b), Some(drive_cfg.clone()), Some(oauth_cfg.clone()))
            .await
            .unwrap();
        assert_eq!(conflict_res.status, "conflicts");
        assert_eq!(conflict_res.conflicts.len(), 1);
        let cf = &conflict_res.conflicts[0];

        if keep_remote {
            use super::library::{get_skill_by_uuid, update_skill_metadata};
            let old = get_skill_by_uuid(&db_b, &cf.skill_uuid).unwrap();
            let choice = ReviewedChoice { conflict_id: cf.conflict_id.clone(),
                signature: cf.signature.clone(), choice: "keep_remote".into() };
            let applied = sync_now_with_mode(&db_b, &ops_b, store_b.clone(), None,
                Some(drive_cfg.clone()), Some(oauth_cfg.clone()), &[choice]).await.unwrap();
            assert_eq!(applied.status, "synced");
            let current = get_skill_by_uuid(&db_b, &cf.skill_uuid).unwrap();
            assert_eq!(current.display_name, "Name from A");
            assert_ne!(current.package_hash, old.package_hash);
            assert_eq!(current.revision, old.revision + 1);
            assert_eq!(update_skill_metadata(&db_b, &cf.skill_uuid, "Stale B", "", UNGROUPED_UUID,
                Some(old.revision)).unwrap_err().code, "REVISION_MISMATCH");
            sync_now(&db_b, &ops_b, store_b.clone(), Some(drive_cfg), Some(oauth_cfg)).await.unwrap();
            assert_eq!(get_skill_by_uuid(&db_b, &cf.skill_uuid).unwrap().revision, current.revision);
            update_skill_metadata(&db_b, &cf.skill_uuid, "Fresh B", "", UNGROUPED_UUID,
                Some(current.revision)).unwrap();
            return;
        }
        // Stale signature MUST fail (AC46), valid signature succeeds
        assert!(sync_now_with_mode(
            &db_b,
            &ops_b,
            Arc::clone(&store_b),
            None,
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
            &[ReviewedChoice {
                conflict_id: cf.conflict_id.clone(),
                signature: ("wrong_sig").to_string(),
                choice: "keep_local".into()
            }]
        )
        .await
        .is_err());
        state.lock().unwrap().lose_revision_response = true;
        let decision = ReviewedChoice {
            conflict_id: cf.conflict_id.clone(),
            signature: cf.signature.clone(),
            choice: "keep_local".into(),
        };
        assert!(sync_now_with_mode(
            &db_b,
            &ops_b,
            store_b.clone(),
            None,
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
            &[decision]
        )
        .await
        .is_err());
        let uploads = state.lock().unwrap().next_id;
        let resumed = sync_now(
            &db_b,
            &ops_b,
            store_b.clone(),
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
        )
        .await
        .unwrap();
        assert_eq!(resumed.status, "synced");
        assert_eq!(state.lock().unwrap().next_id, uploads);
        assert_eq!(sync_list_conflict_backups(&db_b).unwrap().len(), 1);

        let uploads = state.lock().unwrap().next_id;
        super::cloud_sync::sync_set_settings(&db_b, None, Some(true)).unwrap();
        state.lock().unwrap().deny_marker = Some("403 Forbidden");
        assert!(sync_delete_cloud_data(&db_b, &ops_b, store_b.clone(),
            Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.is_err());
        assert!(sync_account_status(&db_b).unwrap().paused);
        super::cloud_sync::sync_set_settings(&db_b, None, Some(false)).unwrap();
        state.lock().unwrap().deny_marker = Some("403 Forbidden");
        let denied = sync_delete_cloud_data(&db_b, &ops_b, store_b.clone(),
            Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap_err();
        assert_eq!(denied.code, "PERMISSION_DENIED");
        let account = sync_account_status(&db_b).unwrap();
        assert_eq!(account.dataset_epoch, 1);
        assert!(!account.paused);
        assert_eq!(sync_now(&db_b, &ops_b, store_b.clone(),
            Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap().status, "synced");
        assert_eq!(state.lock().unwrap().next_id, uploads);
        assert!(!state.lock().unwrap().order_log.iter().any(|op| op.starts_with("DELETE:")));
        for (status, delayed) in [("413 Payload Too Large", false), ("413 Payload Too Large", true),
                                  ("429 Too Many Requests", false), ("400 Bad Request", true),
                                  ("429 Too Many Requests", true)] {
            state.lock().unwrap().deny_marker = Some(status);
            state.lock().unwrap().fail_after_denial = delayed;
            let before = super::cloud_sync::build_local_manifest(&db_b, "sub-user-A").unwrap();
            let err = sync_delete_cloud_data(&db_b, &ops_b, store_b.clone(),
                Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap_err();
            assert_eq!(err.code, "DRIVE_HTTP_ERROR");
            assert_eq!(sync_account_status(&db_b).unwrap().paused, delayed, "{status}");
            if delayed && status.starts_with("413") {
                let busy = ops_b.sync_lock.lock().await;
                let blocked = sync_delete_cloud_data(&db_b, &ops_b, store_b.clone(),
                    Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap_err();
                assert!(blocked.message.contains("Đang đồng bộ"));
                drop(busy);

                // A failed pending deletion must roll back the pause change too.
                db_b.conn.lock().unwrap().execute_batch(
                    "CREATE TEMP TRIGGER fail_clear BEFORE DELETE ON app_meta
                     WHEN old.key LIKE 'reset_pending_%' BEGIN SELECT RAISE(ABORT,'qa'); END;"
                ).unwrap();
                assert!(sync_now(&db_b, &ops_b, store_b.clone(),
                    Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.is_err());
                assert!(sync_account_status(&db_b).unwrap().paused);
                db_b.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_clear").unwrap();
                let reopened = Database::open(&tmp_b.path().join("lib_b")).unwrap();
                let result = sync_now(&reopened, &ops_b, store_b.clone(),
                    Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
                assert_eq!(result.status, "synced");
            }
            if delayed && status.starts_with("429") {
                let auto = sync_account_status(&db_b).unwrap().auto_sync;
                super::cloud_sync::sync_set_settings(&db_b, Some(!auto), Some(true)).unwrap();
                let retry = sync_delete_cloud_data(&db_b, &ops_b, store_b.clone(),
                    Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap_err();
                assert!(retry.message.contains("Chưa xóa"));
                let account = sync_account_status(&db_b).unwrap();
                assert!(account.paused);
                assert_eq!(account.auto_sync, !auto);
                super::cloud_sync::sync_set_settings(&db_b, Some(auto), Some(false)).unwrap();
            }
            for _ in 0..2 {
                let result = sync_now(&db_b, &ops_b, store_b.clone(),
                    Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
                assert_eq!(result.status, "synced");
                assert_eq!(result.account.dataset_epoch, 1);
            }
            let after = super::cloud_sync::build_local_manifest(&db_b, "sub-user-A").unwrap();
            assert_eq!(before.skills, after.skills);
            assert_eq!(before.groups, after.groups);
            let pending: usize = db_b.conn.lock().unwrap().query_row(
                "SELECT count(*) FROM app_meta WHERE key LIKE 'reset_pending_%'", [], |r| r.get(0)).unwrap();
            assert_eq!(pending, 0);
            let st = state.lock().unwrap();
            assert!(!st.files.values().any(|(name, _)| name.starts_with("reset-")));
            assert_eq!(st.next_id, uploads);
            assert!(!st.order_log.iter().any(|op| op.starts_with("DELETE:")));
        }
        // Lost local bytes must be recovered from Drive before reset.
        let hash: String = db_b
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT package_hash FROM conflict_backups LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let package = db_b.cas().unwrap().package_dir(&hash);
        fs::rename(&package, tmp_b.path().join("offline-copy")).unwrap();
        assert!(sync_list_conflict_backups(&db_b).unwrap().is_empty());
        assert_eq!(sync_account_status(&db_b).unwrap().conflict_backup_count, 0);
        // The first 401 is definitive only for that attempt. The refreshed POST may succeed.
        state.lock().unwrap().deny_marker = Some("401 Unauthorized");
        state.lock().unwrap().lose_marker_response = true;
        assert!(sync_delete_cloud_data(&db_b, &ops_b, store_b.clone(),
            Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.is_err());
        // A temporarily invisible marker is not a rejection. Neither read nor retry may POST twice.
        let hidden = {
            let mut st = state.lock().unwrap();
            let id = st.files.iter().find(|(_, (name,_))| name == "reset-2.json").unwrap().0.clone();
            (id.clone(), st.files.remove(&id).unwrap(), st.order_log.clone())
        };
        assert!(sync_now(&db_b, &ops_b, store_b.clone(),
            Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.is_err());
        assert!(sync_delete_cloud_data(&db_b, &ops_b, store_b.clone(),
            Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.is_err());
        assert_eq!(sync_account_status(&db_b).unwrap().dataset_epoch, 1);
        assert_eq!(state.lock().unwrap().order_log, hidden.2);
        state.lock().unwrap().files.insert(hidden.0, hidden.1);
        // Simulate a restart with the legacy pending tuple, no intent sidecar.
        let intent_key: String = db_b.conn.lock().unwrap().query_row(
            "SELECT key FROM app_meta WHERE key LIKE 'reset_pending_%_intent'", [], |r| r.get(0)).unwrap();
        db_b.conn.lock().unwrap().execute("DELETE FROM app_meta WHERE key=?1", [&intent_key]).unwrap();
        let log = state.lock().unwrap().order_log.clone();
        assert!(sync_now(&db_b, &ops_b, store_b.clone(),
            Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.is_err());
        assert_eq!(sync_account_status(&db_b).unwrap().dataset_epoch, 2);
        assert_eq!(state.lock().unwrap().order_log, log);
        state.lock().unwrap().fail_delete = true;
        assert!(sync_delete_cloud_data(
            &db_b,
            &ops_b,
            store_b.clone(),
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone())
        )
        .await
        .is_err());
        assert_eq!(sync_account_status(&db_b).unwrap().dataset_epoch, 2);
        assert!(sync_account_status(&db_b).unwrap().paused);
        // AC117 & AC119: Device B deletes cloud data -> reset-2.json written FIRST, local conflict backup preserved!
        sync_delete_cloud_data(
            &db_b,
            &ops_b,
            Arc::clone(&store_b),
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
        )
        .await
        .unwrap();
        assert_eq!(
            crate::core::cas::inspect_package_dir(&package, false)
                .unwrap()
                .package_hash,
            hash
        );
        // §9.4: previous epoch is private, recoverable through local restore only.
        assert!(sync_list_conflict_backups(&db_b).unwrap().is_empty());
        let saved: (i64,String) = db_b.conn.lock().unwrap().query_row(
            "SELECT (SELECT COUNT(*) FROM conflict_backups WHERE dataset_epoch=1),file_path FROM local_backups WHERE kind='conflicts'",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!(saved.0,1);
        let restored = Database::open(&tmp_b.path().join("recovered")).unwrap();
        assert_eq!(crate::services::transfer::restore_local_backup(&restored,&saved.1,"merge").unwrap().ok_count,1);
        {
            let log = &state.lock().unwrap().order_log;
            assert_eq!(
                log.iter()
                    .filter(|v| v.starts_with("UPLOAD:reset-"))
                    .count(),
                1
            );
            let reset_pos = log.iter().position(|e| e == "UPLOAD:reset-2.json").unwrap();
            let first_del = log.iter().position(|e| e.starts_with("DELETE:")).unwrap();
            assert!(reset_pos < first_del, "reset-2.json MUST be uploaded BEFORE deleting old files!");
        }

        // A legacy row with no bytes must not prevent processing a remote reset.
        db_a.conn.lock().unwrap().execute("INSERT INTO conflict_backups(backup_id,account_sub,dataset_epoch,storage_scope,conflict_id,entity_type,entity_uuid,display_name,package_hash,metadata_snapshot_json,context,created_at) VALUES ('lost','sub-user-A',1,'local','old','skill','lost','Legacy',?1,'{}','old','old')",rusqlite::params!["e".repeat(64)]).unwrap();
        // Offline Device A attempts sync -> MUST detect reset epoch and pause instead of resurrecting data (AC119!)
        let res_a_after_reset = sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone()))
            .await
            .unwrap();
        assert_eq!(res_a_after_reset.status, "reset_detected");
        assert_eq!(
            db_a.conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM conflict_backups WHERE backup_id='lost'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        assert!(sync_account_status(&db_a).unwrap().paused);

        // §22.5 (AC118): Sign out A, sign in as B, then return to A -> MUST require first-setup re-consent!
        // A storage migration while Google has not responded cannot revive the old session.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut slow = oauth_cfg.clone();
        slow.revoke_url = format!("http://{}/revoke", listener.local_addr().unwrap());
        {
            let logout = oauth_sign_out(&db_a, &ops_a, &store_a, Some(&slow), |acc| assert!(!acc.signed_in));
            tokio::pin!(logout);
            let (mut stream, _) = tokio::select! {
                v = listener.accept() => v.unwrap(),
                v = &mut logout => panic!("unexpected logout: {v:?}"),
            };
            {
                let _publication = ops_a.publishing.try_lock().unwrap();
                let _writer = ops_a.dataset_lock.try_write().unwrap();
                let _single = ops_a.sync_lock.try_lock().unwrap();
                ops_a.invalidate_cloud();
                let dst = tmp_a.path().join("new-root");
                fs::create_dir_all(&dst).unwrap();
                super::transfer::migrate_storage_root(&db_a, dst.to_str().unwrap()).unwrap();
            }
            assert!(!sync_account_status(&db_a).unwrap().signed_in);
            assert!(store_a.load("sub-user-A").unwrap().is_none());
            write_http_response(&mut stream, "403 Forbidden", "application/json", &[], b"{}").await;
            assert!(!logout.await.unwrap().signed_in);
        }
        let again = sign_in_mock(&db_a, Arc::clone(&store_a), oauth_cfg.clone(), &state, "sub-user-A").await;
        assert!(again.needs_first_setup);
        assert!(store_a.load("sub-user-A").unwrap().is_some());
        oauth_sign_out(&db_a, &ops_a, &store_a, None, |_| {}).await.unwrap();
        let sign_other = sign_in_mock(&db_a, Arc::clone(&store_a), oauth_cfg.clone(), &state, "sub-user-B").await;
        assert!(sign_other.workspace_switched_account);
        assert!(sign_other.needs_first_setup);
    }

    /// Regression 1 (Critical #2): conflict resolution (content + delete-vs-modify) converges on next sync
    /// without infinite re-conflict loop and keeps FTS5 index synchronized.
    #[tokio::test]
    async fn test_sync_resolve_conflict_converges_no_loop() {
        #[derive(Default)]
        struct DriveMem {
            files: HashMap<String, (String, Vec<u8>)>,
            next_id: usize,
            active_nonce: String,
        }
        let state = Arc::new(Mutex::new(DriveMem::default()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);
        let st_srv = Arc::clone(&state);
        let base_srv = base.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (method, path, _headers, body) = read_http_request(&mut stream).await;
                if method == "POST" && path == "/token" {
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
                        let payload = URL_SAFE_NO_PAD.encode(
                            serde_json::json!({
                                "iss": base_srv,
                                "aud": "test-client-id",
                                "sub": "sub-conv",
                                "nonce": st.active_nonce,
                                "exp": chrono::Utc::now().timestamp() + 3600,
                                "email": "conv@example.com",
                                "name": "Conv"
                            })
                            .to_string(),
                        );
                        serde_json::json!({
                            "access_token": "tok_conv",
                            "refresh_token": "ref_conv",
                            "id_token": format!("{}.{}.sig", header, payload),
                            "expires_in": 3600,
                            "scope": "openid email profile https://www.googleapis.com/auth/drive.appdata"
                        })
                        .to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "GET" && path.starts_with("/drive/v3/files?") {
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let list: Vec<_> = st
                            .files
                            .iter()
                            .map(|(id, (name, data))| serde_json::json!({"id": id, "name": name, "size": data.len().to_string()}))
                            .collect();
                        serde_json::json!({"files": list}).to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "GET" && path.starts_with("/drive/v3/files/") {
                    let fid = path.trim_start_matches("/drive/v3/files/").split('?').next().unwrap_or("");
                    let data = st_srv.lock().unwrap().files.get(fid).map(|(_, d)| d.clone());
                    match data {
                        Some(b) => write_http_response(&mut stream, "200 OK", "application/octet-stream", &[], &b).await,
                        None => write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await,
                    }
                } else if method == "POST" && path.starts_with("/upload/drive/v3/files") {
                    let raw = String::from_utf8_lossy(&body);
                    let boundary = raw.lines().next().unwrap_or("").trim().to_string();
                    let mut name = "unknown".to_string();
                    let mut file_bytes = Vec::new();
                    if !boundary.is_empty() {
                        let b_bytes = boundary.as_bytes();
                        let mut pos = Vec::new();
                        let mut i = 0;
                        while i + b_bytes.len() <= body.len() {
                            if &body[i..i + b_bytes.len()] == b_bytes {
                                pos.push(i);
                                i += b_bytes.len();
                            } else {
                                i += 1;
                            }
                        }
                        if pos.len() >= 3 {
                            let p1 = &body[pos[0] + b_bytes.len()..pos[1]];
                            if let Some(e) = p1.windows(4).position(|w| w == b"\r\n\r\n") {
                                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&p1[e + 4..]) {
                                    if let Some(n) = v.get("name").and_then(|s| s.as_str()) {
                                        name = n.to_string();
                                    }
                                }
                            }
                            let p2 = &body[pos[1] + b_bytes.len()..pos[2]];
                            if let Some(e) = p2.windows(4).position(|w| w == b"\r\n\r\n") {
                                let mut c = &p2[e + 4..];
                                if c.ends_with(b"\r\n") {
                                    c = &c[..c.len() - 2];
                                }
                                file_bytes = c.to_vec();
                            }
                        }
                    }
                    let resp = {
                        let mut st = st_srv.lock().unwrap();
                        st.next_id += 1;
                        let fid = format!("f{}", st.next_id);
                        st.files.insert(fid.clone(), (name, file_bytes));
                        serde_json::json!({"id": fid}).to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "DELETE" && path.starts_with("/drive/v3/files/") {
                    let fid = path.trim_start_matches("/drive/v3/files/");
                    st_srv.lock().unwrap().files.remove(fid);
                    write_http_response(&mut stream, "204 No Content", "text/plain", &[], b"").await;
                } else {
                    write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await;
                }
            }
        });

        let oauth_cfg = OAuthConfig {
            client_id: "test-client-id".into(),
            client_secret: None,
            auth_url: format!("{}/auth", base),
            token_url: format!("{}/token", base),
            revoke_url: format!("{}/revoke", base),
            userinfo_url: format!("{}/userinfo", base),
        };
        let drive_cfg = DriveConfig {
            api_base: base.clone(),
            retry_delays_ms: vec![10],
        };

        let sign_in = |db: Database, store: Arc<dyn TokenStore>, oauth_cfg: OAuthConfig, state: Arc<Mutex<DriveMem>>| async move {
            let (start, session) = start_oauth_session(oauth_cfg).await.unwrap();
            state.lock().unwrap().active_nonce = session.nonce.clone();
            let cb_url = format!("{}?code=mock_code&state={}", start.redirect_uri, start.state);
            let hit = tokio::spawn(async move {
                let _ = reqwest::get(&cb_url).await;
            });
            let _ = complete_oauth_session(&db, store, session, 10).await.unwrap();
            let _ = hit.await;
            db
        };

        let tmp_a = tempdir().unwrap();
        let db_a = sign_in(
            Database::open(&tmp_a.path().join("lib_a")).unwrap(),
            Arc::new(InMemoryTokenStore::new()),
            oauth_cfg.clone(),
            Arc::clone(&state),
        )
        .await;
        // Reuse exact store_a/store_b for sync calls
        let store_a: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());
        let (s_a, sess_a) = start_oauth_session(oauth_cfg.clone()).await.unwrap();
        state.lock().unwrap().active_nonce = sess_a.nonce.clone();
        let cb_a = format!("{}?code=c&state={}", s_a.redirect_uri, s_a.state);
        tokio::spawn(async move { let _ = reqwest::get(&cb_a).await; });
        complete_oauth_session(&db_a, Arc::clone(&store_a), sess_a, 10).await.unwrap();
        let ops_a = OperationManager::new();

        let src_dir = tmp_a.path().join("src/conv-skill");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(
            src_dir.join("SKILL.md"),
            "---\nname: conv-skill\ndescription: Convergence v1\n---\n\nBase v1\n",
        )
        .unwrap();
        let insp = import_inspect(&db_a, &[src_dir.to_string_lossy().to_string()]).unwrap();
        import_commit(
            &db_a,
            &insp.staging_id,
            UNGROUPED_UUID,
            &insp.candidates,
            &[ImportDecisionInput {
                candidate_id: insp.candidates[0].candidate_id.clone(),
                action: "import".into(),
            }],
        )
        .unwrap();
        let sk_a = fetch_skills_by_state(&db_a, "active").unwrap().pop().unwrap();
        sync_first_setup(&db_a, &ops_a, Arc::clone(&store_a), "upload_local", Some(drive_cfg.clone()), Some(oauth_cfg.clone()))
            .await
            .unwrap();

        let tmp_b = tempdir().unwrap();
        let db_b = Database::open(&tmp_b.path().join("lib_b")).unwrap();
        let store_b: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());
        let (s_b, sess_b) = start_oauth_session(oauth_cfg.clone()).await.unwrap();
        state.lock().unwrap().active_nonce = sess_b.nonce.clone();
        let cb_b = format!("{}?code=c&state={}", s_b.redirect_uri, s_b.state);
        tokio::spawn(async move { let _ = reqwest::get(&cb_b).await; });
        complete_oauth_session(&db_b, Arc::clone(&store_b), sess_b, 10).await.unwrap();
        let ops_b = OperationManager::new();
        sync_first_setup(&db_b, &ops_b, Arc::clone(&store_b), "download_remote", Some(drive_cfg.clone()), Some(oauth_cfg.clone()))
            .await
            .unwrap();
        let sk_b = fetch_skills_by_state(&db_b, "active").unwrap().pop().unwrap();

        // 1) Content conflict: A edits to v2 and pushes, B edits to v3 and syncs -> conflict
        editor_commit(&db_a, &sk_a.skill_uuid, "---\nname: conv-skill\ndescription: v2A\n---\n\nBody 2A\n", &sk_a.package_hash, false).unwrap();
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();

        editor_commit(&db_b, &sk_b.skill_uuid, "---\nname: conv-skill\ndescription: v3B\n---\n\nBody 3B\n", &sk_b.package_hash, false).unwrap();
        let c1 = sync_now(&db_b, &ops_b, Arc::clone(&store_b), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        assert_eq!(c1.status, "conflicts");
        assert_eq!(c1.conflicts.len(), 1);
        assert!(c1.account.pending_conflict);
        assert!(super::cloud_sync::sync_account_status(&db_b).unwrap().pending_conflict);
        super::cloud_sync::sync_set_settings(&db_b, None, Some(true)).unwrap();
        assert_eq!(super::cloud_sync::sync_account_status(&db_b).unwrap().status, "Có xung đột cần xử lý");
        super::cloud_sync::sync_set_settings(&db_b, None, Some(false)).unwrap();


        // Resolve via keep_both -> next sync MUST converge (status == "synced", 0 conflicts!)
        sync_now_with_mode(
            &db_b,
            &ops_b,
            Arc::clone(&store_b),
            None,
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
            &[ReviewedChoice {
                conflict_id: c1.conflicts[0].conflict_id.clone(),
                signature: (&c1.conflicts[0].signature).to_string(),
                choice: "keep_both".into(),
            }],
        )
        .await
        .unwrap();
        let after_keep_both = sync_now(
            &db_b,
            &ops_b,
            Arc::clone(&store_b),
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
        )
        .await
        .unwrap();
        assert_eq!(after_keep_both.status, "synced");
        assert!(after_keep_both.conflicts.is_empty());
        assert!(!after_keep_both.account.pending_conflict);

        // Verify FTS5 index contains the newly created copy skill (both skills searchable!)
        let fts_hits = crate::services::library::list_skills_filtered(&db_b, None, "bản đám mây", "all", "asc").unwrap();
        assert_eq!(fts_hits.len(), 1);

        // 2) Delete-vs-modify conflict: A syncs then deletes original skill, B edits it -> conflict -> keep_local converges!
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        delete_skills_to_trash(&db_a, &[sk_a.skill_uuid.clone()]).unwrap();
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();

        let sk_b_now = fetch_skills_by_state(&db_b, "active")
            .unwrap()
            .into_iter()
            .find(|x| x.skill_uuid == sk_a.skill_uuid)
            .unwrap();
        editor_commit(&db_b, &sk_b_now.skill_uuid, "---\nname: conv-skill\ndescription: v4B\n---\n\nBody 4B\n", &sk_b_now.package_hash, false).unwrap();
        let c2 = sync_now(&db_b, &ops_b, Arc::clone(&store_b), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        assert_eq!(c2.status, "conflicts");
        assert_eq!(c2.conflicts.len(), 1);
        sync_now_with_mode(
            &db_b,
            &ops_b,
            Arc::clone(&store_b),
            None,
            Some(drive_cfg.clone()),
            Some(oauth_cfg.clone()),
            &[ReviewedChoice {
                conflict_id: c2.conflicts[0].conflict_id.clone(),
                signature: (&c2.conflicts[0].signature).to_string(),
                choice: "keep_local".into(),
            }],
        )
        .await
        .unwrap();

        let after_dvm = sync_now(&db_b, &ops_b, Arc::clone(&store_b), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        assert_eq!(after_dvm.status, "synced");
        assert!(after_dvm.conflicts.is_empty());
    }

    /// Regression 2 & 3 (High #2 + High #3):
    /// - Multi-head concurrent revisions on Drive preserve BOTH skills (never drop older head).
    /// - Deleted device profile tombstone stays removed across subsequent syncs (never resurrected).
    #[tokio::test]
    async fn test_sync_multi_head_and_deleted_device_tombstone() {
        #[derive(Default)]
        struct DriveMem {
            files: HashMap<String, (String, Vec<u8>)>,
            next_id: usize,
            active_nonce: String,
        }
        let state = Arc::new(Mutex::new(DriveMem::default()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);
        let st_srv = Arc::clone(&state);
        let base_srv = base.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (method, path, _headers, body) = read_http_request(&mut stream).await;
                if method == "POST" && path == "/token" {
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
                        let payload = URL_SAFE_NO_PAD.encode(
                            serde_json::json!({
                                "iss": base_srv,
                                "aud": "test-client-id",
                                "sub": "sub-mh",
                                "nonce": st.active_nonce,
                                "exp": chrono::Utc::now().timestamp() + 3600,
                                "email": "mh@example.com",
                                "name": "MH"
                            })
                            .to_string(),
                        );
                        serde_json::json!({
                            "access_token": "tok_mh",
                            "refresh_token": "ref_mh",
                            "id_token": format!("{}.{}.sig", header, payload),
                            "expires_in": 3600,
                            "scope": "openid email profile https://www.googleapis.com/auth/drive.appdata"
                        })
                        .to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "GET" && path.starts_with("/drive/v3/files?") {
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let list: Vec<_> = st
                            .files
                            .iter()
                            .map(|(id, (name, data))| serde_json::json!({"id": id, "name": name, "size": data.len().to_string()}))
                            .collect();
                        serde_json::json!({"files": list}).to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "GET" && path.starts_with("/drive/v3/files/") {
                    let fid = path.trim_start_matches("/drive/v3/files/").split('?').next().unwrap_or("");
                    let data = st_srv.lock().unwrap().files.get(fid).map(|(_, d)| d.clone());
                    match data {
                        Some(b) => write_http_response(&mut stream, "200 OK", "application/octet-stream", &[], &b).await,
                        None => write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await,
                    }
                } else if method == "POST" && path.starts_with("/upload/drive/v3/files") {
                    let raw = String::from_utf8_lossy(&body);
                    let boundary = raw.lines().next().unwrap_or("").trim().to_string();
                    let mut name = "unknown".to_string();
                    let mut file_bytes = Vec::new();
                    if !boundary.is_empty() {
                        let b_bytes = boundary.as_bytes();
                        let mut pos = Vec::new();
                        let mut i = 0;
                        while i + b_bytes.len() <= body.len() {
                            if &body[i..i + b_bytes.len()] == b_bytes {
                                pos.push(i);
                                i += b_bytes.len();
                            } else {
                                i += 1;
                            }
                        }
                        if pos.len() >= 3 {
                            let p1 = &body[pos[0] + b_bytes.len()..pos[1]];
                            if let Some(e) = p1.windows(4).position(|w| w == b"\r\n\r\n") {
                                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&p1[e + 4..]) {
                                    if let Some(n) = v.get("name").and_then(|s| s.as_str()) {
                                        name = n.to_string();
                                    }
                                }
                            }
                            let p2 = &body[pos[1] + b_bytes.len()..pos[2]];
                            if let Some(e) = p2.windows(4).position(|w| w == b"\r\n\r\n") {
                                let mut c = &p2[e + 4..];
                                if c.ends_with(b"\r\n") {
                                    c = &c[..c.len() - 2];
                                }
                                file_bytes = c.to_vec();
                            }
                        }
                    }
                    let resp = {
                        let mut st = st_srv.lock().unwrap();
                        st.next_id += 1;
                        let fid = format!("f{}", st.next_id);
                        st.files.insert(fid.clone(), (name, file_bytes));
                        serde_json::json!({"id": fid}).to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "DELETE" && path.starts_with("/drive/v3/files/") {
                    let fid = path.trim_start_matches("/drive/v3/files/");
                    st_srv.lock().unwrap().files.remove(fid);
                    write_http_response(&mut stream, "204 No Content", "text/plain", &[], b"").await;
                } else {
                    write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await;
                }
            }
        });

        let oauth_cfg = OAuthConfig {
            client_id: "test-client-id".into(),
            client_secret: None,
            auth_url: format!("{}/auth", base),
            token_url: format!("{}/token", base),
            revoke_url: format!("{}/revoke", base),
            userinfo_url: format!("{}/userinfo", base),
        };
        let drive_cfg = DriveConfig {
            api_base: base.clone(),
            retry_delays_ms: vec![10],
        };

        let make_device = |tmp_dir: &std::path::Path, sub_name: &str| {
            let db = Database::open(&tmp_dir.join(sub_name)).unwrap();
            let store: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());
            (db, store, OperationManager::new())
        };

        let tmp = tempdir().unwrap();
        let (db_a, store_a, ops_a) = make_device(tmp.path(), "a");
        let (db_b, store_b, ops_b) = make_device(tmp.path(), "b");
        let (db_c, store_c, ops_c) = make_device(tmp.path(), "c");

        for (db, store) in [(&db_a, &store_a), (&db_b, &store_b), (&db_c, &store_c)] {
            let (s, sess) = start_oauth_session(oauth_cfg.clone()).await.unwrap();
            state.lock().unwrap().active_nonce = sess.nonce.clone();
            let cb = format!("{}?code=c&state={}", s.redirect_uri, s.state);
            tokio::spawn(async move { let _ = reqwest::get(&cb).await; });
            complete_oauth_session(db, Arc::clone(store), sess, 10).await.unwrap();
        }

        // Seed Device A with skill-x -> pushes rev-A. Temporarily snapshot & hide rev-A so Device B pushes a TRUE concurrent head rev-B (parents=[]), then restore rev-A on Drive!
        let dir_x = tmp.path().join("src/skill-x");
        fs::create_dir_all(&dir_x).unwrap();
        fs::write(dir_x.join("SKILL.md"), "---\nname: skill-x\ndescription: Skill X\n---\n\nX body\n").unwrap();
        let ix = import_inspect(&db_a, &[dir_x.to_string_lossy().to_string()]).unwrap();
        import_commit(&db_a, &ix.staging_id, UNGROUPED_UUID, &ix.candidates, &[ImportDecisionInput { candidate_id: ix.candidates[0].candidate_id.clone(), action: "import".into() }]).unwrap();
        let res_a = sync_first_setup(&db_a, &ops_a, Arc::clone(&store_a), "upload_local", Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();

        // Hide rev-A temporarily to simulate concurrent offline push by Device B
        let hidden_rev_a: Vec<(String, (String, Vec<u8>))> = {
            let mut st = state.lock().unwrap();
            let rev_ids: Vec<String> = st
                .files
                .iter()
                .filter(|(_, (name, _))| name.starts_with("rev-"))
                .map(|(id, _)| id.clone())
                .collect();
            rev_ids
                .into_iter()
                .filter_map(|id| st.files.remove(&id).map(|v| (id, v)))
                .collect()
        };

        let dir_y = tmp.path().join("src/skill-y");
        fs::create_dir_all(&dir_y).unwrap();
        fs::write(dir_y.join("SKILL.md"), "---\nname: skill-y\ndescription: Skill Y\n---\n\nY body\n").unwrap();
        let iy = import_inspect(&db_b, &[dir_y.to_string_lossy().to_string()]).unwrap();
        import_commit(&db_b, &iy.staging_id, UNGROUPED_UUID, &iy.candidates, &[ImportDecisionInput { candidate_id: iy.candidates[0].candidate_id.clone(), action: "import".into() }]).unwrap();
        let res_b = sync_first_setup(&db_b, &ops_b, Arc::clone(&store_b), "upload_local", Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();

        // Restore rev-A alongside rev-B -> Drive now has TWO concurrent heads!
        {
            let mut st = state.lock().unwrap();
            for (id, val) in hidden_rev_a {
                st.files.insert(id, val);
            }
        }

        // ST-01: fresh installation, two independent UUID conflicts across the same pair of Drive heads.
        let original = state.lock().unwrap().files.clone();
        {
            let mut st = state.lock().unwrap();
            for (name, bytes) in st.files.values_mut().filter(|(n, _)| n.starts_with("rev-")) {
                let mut doc: super::cloud_sync::CloudRevisionDoc =
                    serde_json::from_slice(bytes).unwrap();
                let skill = doc.manifest.skills.values().next().unwrap().clone();
                doc.manifest.skills.clear();
                for n in [1, 2] {
                    let mut v = skill.clone();
                    v.skill_uuid = format!("qa-{n}");
                    doc.manifest.skills.insert(v.skill_uuid.clone(), v);
                }
                doc.manifest_hash = super::cloud_sync::manifest_hash(&doc.manifest).unwrap();
                assert_eq!(*name, format!("rev-{}.json", doc.op_uuid));
                *bytes = serde_json::to_vec(&doc).unwrap();
            }
        }
        // Vary the canonical head order, not just the mock's listing order.
        let pair = state.lock().unwrap().files.clone();
        for order in ["pair", "ABC", "ACB", "BAC", "BCA", "CAB", "CBA", "ABC-local",
            "ABC-source", "ACB-source", "BAC-source", "BCA-source", "CAB-source", "CBA-source",
            "ABC-dual-source", "ACB-dual-source",
            "ABC-empty-source", "ACB-empty-source", "BAC-empty-source", "BCA-empty-source",
            "CAB-empty-source", "CBA-empty-source", "ABC-empty-dual-source", "ACB-empty-dual-source",
            "BAC-empty-dual-source", "BCA-empty-dual-source", "CAB-empty-dual-source",
            "CBA-empty-dual-source", "ABCD-empty-dual-source"] {
            let empty_parent = order.contains("-empty-");
            let b_first = order.find('B') < order.find('C');
            let dual = order.ends_with("-dual-source");
            let same_package = order.ends_with("-source");
            let mut expected_source = None;
            let local = order.ends_with("-local");
            let mut files = pair.clone();
            if order != "pair" {
                use super::cloud_sync::{CloudRevisionDoc, manifest_hash, zip_cas_package};
                let mut docs: Vec<CloudRevisionDoc> = files.values()
                    .filter(|(n, _)| n.starts_with("rev-"))
                    .map(|(_, v)| serde_json::from_slice(v).unwrap()).collect();
                docs.sort_by_key(|v| v.op_uuid.clone());
                files.retain(|_, (n, _)| !n.starts_with("rev-"));
                let mut root = docs[0].clone();
                root.op_uuid = "root".into();
                let source = tmp.path().join("start");
                fs::create_dir_all(&source).unwrap();
                fs::write(source.join("SKILL.md"), "---\nname: start\ndescription: initial\n---\nBase").unwrap();
                let hash = db_a.cas().unwrap().store_package(&source, false).unwrap().package_hash;
                files.insert("base-pkg".into(), (format!("pkg-{hash}.zip"), zip_cas_package(&db_a, &hash).unwrap()));
                for skill in root.manifest.skills.values_mut() {
                    skill.package_hash = Some(hash.clone());
                    skill.slug = "start".into();
                }
                docs.push(if same_package { docs[1].clone() } else { root.clone() });
                for (index, v) in docs.iter_mut().enumerate() {
                    let branch = ["A", "B", "C"][index];
                    v.op_uuid = format!("branch-{}", order.find(branch).unwrap());
                    v.dataset_uuid = root.dataset_uuid.clone();
                    v.parents = vec!["root".into()];
                    for sk in v.manifest.skills.values_mut() {
                        sk.display_name = if branch == "C" { "Rename C" } else { "base" }.into();
                        if (branch == "C" && same_package) || (branch == "B" && dual) {
                            let repo = format!("qa/source-{}", branch.to_lowercase());
                            let h = sk.package_hash.clone().unwrap();
                            sk.source = Some(serde_json::from_value(serde_json::json!({
                                "provider":"GitHub", "repo":repo, "path":"skills/demo",
                                "commit_sha":"a".repeat(40), "rev":"main", "package_hash":h,
                                "upstream_base_hash":h, "key":format!("{repo}/demo")
                            })).unwrap());
                            if !dual || (branch == "B") == b_first {
                                expected_source = Some((h, sk.source.clone()));
                            }
                        }
                        if branch == "A" { sk.description_override = Some("Description A".into()); }
                    }
                }
                for sk in root.manifest.skills.values_mut() { sk.display_name = "base".into(); }
                if order.starts_with("ABCD") {
                    // Two tips report the same losing source with different timestamps.
                    let mut duplicate = docs[2].clone();
                    duplicate.op_uuid = "branch-3".into();
                    for sk in duplicate.manifest.skills.values_mut() {
                        sk.updated_at = "2026-01-01T00:00:00Z".into();
                    }
                    docs.push(duplicate);
                }
                if empty_parent { root.manifest.skills.clear(); }
                docs.push(root);
                for mut doc in docs {
                    doc.manifest_hash = manifest_hash(&doc.manifest).unwrap();
                    files.insert(doc.op_uuid.clone(), (format!("rev-{}.json", doc.op_uuid), serde_json::to_vec(&doc).unwrap()));
                }
            }
            state.lock().unwrap().files = files;
            let (fresh, token, ops) = make_device(tmp.path(), order);
            let (login, session) = start_oauth_session(oauth_cfg.clone()).await.unwrap();
            state.lock().unwrap().active_nonce = session.nonce.clone();
            let cb = format!("{}?code=c&state={}", login.redirect_uri, login.state);
            tokio::spawn(async move {
                let _ = reqwest::get(cb).await;
            });
            complete_oauth_session(&fresh, token.clone(), session, 10)
                .await
                .unwrap();
            let mode = if local {
                let all = state.lock().unwrap().files.clone();
                state.lock().unwrap().files.retain(|_, (n, _)| !n.starts_with("rev-branch"));
                sync_first_setup(&fresh, &ops, token.clone(), "download_remote",
                    Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
                for id in ["qa-1", "qa-2"] {
                    super::library::update_skill_metadata(&fresh, id, "Local edit", "", UNGROUPED_UUID, None).unwrap();
                }
                state.lock().unwrap().files = all;
                None
            } else { Some("merge") };
            let review = sync_now_with_mode(&fresh, &ops, token.clone(), mode,
                Some(drive_cfg.clone()), Some(oauth_cfg.clone()), &[]).await.unwrap();
            assert_eq!(review.conflicts.len(), 2);
            assert!(review
                .conflicts
                .iter()
                .all(|v| v.cloud_pair && v.local_lines != v.remote_lines));
            let pick = |i: usize, choice: &str| ReviewedChoice {
                conflict_id: review.conflicts[i].conflict_id.clone(),
                signature: review.conflicts[i].signature.clone(),
                choice: choice.into(),
            };
            let mut choices = vec![pick(0, "keep_both")];
            let partial = sync_now_with_mode(
                &fresh,
                &ops,
                token.clone(),
                mode,
                Some(drive_cfg.clone()),
                Some(oauth_cfg.clone()),
                &choices,
            )
            .await
            .unwrap();
            assert_eq!(partial.conflicts.len(), 1);
            assert_eq!(fetch_skills_by_state(&fresh, "active").unwrap().len(), if local { 2 } else { 0 });
            assert_eq!(sync_account_status(&fresh).unwrap().needs_first_setup, !local);
            assert!(sync_list_conflict_backups(&fresh).unwrap().is_empty());
            choices.push(pick(1, "keep_remote"));
            let done = sync_now_with_mode(
                &fresh,
                &ops,
                token.clone(),
                mode,
                Some(drive_cfg.clone()),
                Some(oauth_cfg.clone()),
                &choices,
            )
            .await
            .unwrap();
            assert_eq!(done.status, "synced");
            assert_eq!(fetch_skills_by_state(&fresh, "active").unwrap().len(), 3);
            let backup_count = sync_list_conflict_backups(&fresh).unwrap().len();
            let metadata_conflict = empty_parent && !order.starts_with('A');
            assert_eq!(backup_count, if local || dual || metadata_conflict { 3 } else { 1 }, "{order}");
            if local {
                let recovered: i64 = fresh.conn.lock().unwrap().query_row(
                    "SELECT count(*) FROM conflict_backups WHERE entity_type='skill_metadata'
                     AND metadata_snapshot_json LIKE '%Rename C%'", [], |r| r.get(0)).unwrap();
                assert_eq!(recovered, 2);
            }
            let again = sync_now(
                &fresh,
                &ops,
                token.clone(),
                Some(drive_cfg.clone()),
                Some(oauth_cfg.clone()),
            )
            .await
            .unwrap();
            assert_eq!(again.status, "synced");
            assert_eq!(fetch_skills_by_state(&fresh, "active").unwrap().len(), 3);
            assert_eq!(again.revision_id, done.revision_id);
            if order != "pair" {
                let manifest = super::cloud_sync::build_local_manifest(&fresh, "sub-mh").unwrap();
                assert_eq!(manifest.skills.len(), 3);
                assert_eq!(sync_list_conflict_backups(&fresh).unwrap().len(), backup_count);
                if let Some((hash, source)) = expected_source {
                    let published = state.lock().unwrap().files.values()
                        .filter(|(name, _)| name.starts_with("rev-"))
                        .map(|(_, bytes)| serde_json::from_slice::<super::cloud_sync::CloudRevisionDoc>(bytes).unwrap())
                        .find(|doc| Some(&doc.op_uuid) == done.revision_id.as_ref()).unwrap();
                    assert_eq!(published.manifest.skills, manifest.skills, "{order}");
                    let mut active = 0;
                    for skill in manifest.skills.values() {
                        if skill.package_hash.as_ref() == Some(&hash) {
                            assert_eq!(skill.source, source, "{order}");
                            active += 1;
                        } else {
                            assert!(skill.source.is_none(), "{order}");
                        }
                    }
                    if dual {
                        let other = if b_first { "qa/source-c" } else { "qa/source-b" };
                        let count: usize = fresh.conn.lock().unwrap().query_row(
                            "SELECT count(*) FROM conflict_backups WHERE package_hash=?1 AND entity_type='skill_metadata'
                             AND json_extract(metadata_snapshot_json,'$.source.repo')=?2", [hash.as_str(), other], |r| r.get(0)).unwrap();
                        assert_eq!(count, 2, "{order}");
                    }
                    let backups: usize = fresh.conn.lock().unwrap().query_row(
                        "SELECT count(*) FROM conflict_backups WHERE package_hash=?1
                         AND entity_type='skill' AND json_extract(metadata_snapshot_json,'$.source.repo') IS NOT NULL", [&hash], |r| r.get(0)).unwrap();
                    assert_eq!(active + backups, 2, "{order}");
                    if backups == 1 {
                        let id: String = fresh.conn.lock().unwrap().query_row(
                            "SELECT backup_id FROM conflict_backups WHERE entity_type='skill' AND package_hash=?1",
                            [&hash], |r| r.get(0)).unwrap();
                        let restored = super::cloud_sync::sync_restore_conflict_backup(&fresh, &id).unwrap();
                        let after = super::cloud_sync::build_local_manifest(&fresh, "sub-mh").unwrap();
                        assert_eq!(after.skills[&restored].source, source);
                        assert_eq!(after.skills[&restored].package_hash.as_ref(), Some(&hash));
                    }
                    assert_eq!(active, if order.starts_with('A') { 2 } else { 1 }, "{order}");
                }
                if empty_parent { continue; }
                for skill in manifest.skills.values() {
                    assert!(skill.display_name.starts_with(if local { "Local edit" } else { "Rename C" }), "{order}: {skill:?}");
                    assert_eq!(skill.description_override.as_deref(), Some("Description A"), "{order}");
                }
            }
        }
        state.lock().unwrap().files = original;

        // Device C syncs (download_remote / merge) -> fold_remote_heads MUST merge BOTH heads -> C gets BOTH skill-x AND skill-y!
        sync_first_setup(&db_c, &ops_c, Arc::clone(&store_c), "merge", Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        let slugs_c: Vec<String> = fetch_skills_by_state(&db_c, "active").unwrap().into_iter().map(|s| s.slug).collect();
        assert!(slugs_c.contains(&"skill-x".to_string()), "Head A (skill-x) was dropped! Got: {:?}", slugs_c);
        assert!(slugs_c.contains(&"skill-y".to_string()), "Head B (skill-y) was dropped! Got: {:?}", slugs_c);

        // High #3: Device C deletes Device B's profile -> syncs -> Device A syncs -> Device B MUST stay absent!
        let dev_b_uuid = res_b.account.device_uuid.clone();
        let _dev_a_uuid = res_a.account.device_uuid.clone();
        crate::services::cloud_restore::device_profile_remove(&db_c, &dev_b_uuid).unwrap();
        sync_now(&db_c, &ops_c, Arc::clone(&store_c), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();

        let profiles_a = crate::services::cloud_restore::device_profiles_list(&db_a).unwrap();
        assert!(
            !profiles_a.iter().any(|p| p.device_uuid == dev_b_uuid),
            "Deleted device profile {} was resurrected!",
            dev_b_uuid
        );

        // C has a dialog open while A renames the group and reuses its name.
        use super::library::{delete_group, list_groups, move_skills_group, save_group};
        let skill = fetch_skills_by_state(&db_a, "active").unwrap().remove(0);
        let group = save_group(&db_a, None, "Design", None, None).unwrap();
        move_skills_group(&db_a, &[skill.skill_uuid.clone()], &group.group_uuid).unwrap();
        for renamed in [false, true] {
            if renamed {
                save_group(&db_a, Some(&group.group_uuid), "Renamed", Some(group.revision), Some("Design")).unwrap();
                save_group(&db_a, None, "Design", None, None).unwrap();
            }
            sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
            sync_now(&db_c, &ops_c, Arc::clone(&store_c), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
            let groups = list_groups(&db_c).unwrap();
            let current = groups.iter().find(|g| g.group_uuid == group.group_uuid).unwrap();
            if !renamed {
                assert_eq!(current.name, "Design");
                continue;
            }
            assert_eq!(current.name, "Renamed");
            assert!(groups.iter().any(|g| g.name == "Design" && g.group_uuid != group.group_uuid));
            assert!(delete_group(&db_c, &group.group_uuid, "Design", current.revision).is_err());
            assert!(save_group(&db_c, Some(&group.group_uuid), "Wrong", Some(current.revision), Some("Design")).is_err());
            let linked = fetch_skills_by_state(&db_c, "active").unwrap().into_iter()
                .find(|s| s.skill_uuid == skill.skill_uuid).unwrap();
            assert_eq!(linked.group_uuid, group.group_uuid);
            assert_eq!(linked.package_hash, skill.package_hash);
        }
    }

    /// Regression 4 (High #1): APFS RENAME_SWAP physical_key migration followed by scan_start
    /// produces zero UNIQUE constraint errors and keeps agent_consumers intact.
    #[test]
    fn test_update_conflict_swap_followed_by_scan_no_unique_error() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let ops = OperationManager::new();

        let src_dir = tmp.path().join("src/swap-skill");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(
            src_dir.join("SKILL.md"),
            "---\nname: swap-skill\ndescription: Swap test\n---\n\nOriginal\n",
        )
        .unwrap();
        let insp = import_inspect(&db, &[src_dir.to_string_lossy().to_string()]).unwrap();
        import_commit(
            &db,
            &insp.staging_id,
            UNGROUPED_UUID,
            &insp.candidates,
            &[ImportDecisionInput {
                candidate_id: insp.candidates[0].candidate_id.clone(),
                action: "import".into(),
            }],
        )
        .unwrap();
        let sk = fetch_skills_by_state(&db, "active").unwrap().pop().unwrap();

        let ag_root = tmp.path().join("agent_skills");
        fs::create_dir_all(&ag_root).unwrap();
        let ag = agent_save(
            &db,
            AgentSaveInput {
                agent_uuid: None,
                display_name: "Swap Agent".into(),
                global_root: ag_root.to_string_lossy().to_string(),
                supports_project: false,
                project_subdir: None,
            },
        )
        .unwrap();

        install_apply(
            &db,
            &ops,
            InstallApplyRequest {
                skill_uuids: vec![sk.skill_uuid.clone()],
                targets: vec![InstallTargetSpec {
                    agent_uuid: ag.agent_uuid.clone(),
                    scope: "Global".into(),
                    project_path: None,
                }],
                plan_id: None,
            },
            None,
        )
        .unwrap();

        // Externally modify installed file and scan so DB records conflict
        fs::write(
            ag_root.join("swap-skill/SKILL.md"),
            "---\nname: swap-skill\ndescription: Swap test\n---\n\nExternal edit\n",
        )
        .unwrap();
        crate::services::scanner::scan_start(
            &db,
            &ops,
            crate::services::scanner::ScanStartOptions {
                agent_uuids: Some(vec![ag.agent_uuid.clone()]),
                include_projects: false,
                codex_config_override: None,
            },
            None,
        )
        .unwrap();
        let before = crate::services::agents::installations_list(&db).unwrap();
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].status, "conflict");
        let old_pkey = before[0].physical_key.clone();

        // Apply atomic RENAME_SWAP update -> migrates physical_key safely
        let upd = crate::services::installer::update_conflict_apply(
            &db,
            &ops,
            crate::services::installer::UpdateConflictApplyRequest {
                targets: vec![crate::services::installer::UpdateConflictTargetInput {
                    physical_key: old_pkey.clone(),
                    skill_uuid: sk.skill_uuid.clone(),
                    confirm_unmanaged_overwrite: true,
                }],
            },
        )
        .unwrap();
        assert_eq!(upd.ok_count, 1);

        // Scan immediately afterwards -> MUST succeed with 0 UNIQUE constraint errors and keep consumer linked!
        let scan_res = crate::services::scanner::scan_start(
            &db,
            &ops,
            crate::services::scanner::ScanStartOptions {
                agent_uuids: Some(vec![ag.agent_uuid.clone()]),
                include_projects: false,
                codex_config_override: None,
            },
            None,
        )
        .unwrap();
        assert!(scan_res.errors.is_empty(), "Unexpected scan errors: {:?}", scan_res.errors);

        let after = crate::services::agents::installations_list(&db).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].status, "ok");
        assert_eq!(after[0].agent_uuid, ag.agent_uuid);
    }

    /// Regression 5 (High #4): marketplace_update_skill works on repositories whose default_branch is "master".
    #[tokio::test]
    async fn test_marketplace_update_on_master_default_branch() {
        let version = Arc::new(Mutex::new(1u32));
        let v_srv = Arc::clone(&version);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (_method, path, _headers, _) = read_http_request(&mut stream).await;
                let ver = *v_srv.lock().unwrap();
                let sha = if ver == 1 { "sha_master_111" } else { "sha_master_222" };
                let md = format!("---\nname: master-skill\ndescription: Master branch v{}\n---\n\nBody v{}\n", ver, ver);

                if path == "/repos/org/master-repo" {
                    let body = serde_json::json!({"default_branch": "master", "license": {"spdx_id": "MIT"}}).to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], body.as_bytes()).await;
                } else if path.starts_with("/repos/org/master-repo/git/trees/master") {
                    let body = serde_json::json!({
                        "sha": sha,
                        "truncated": false,
                        "tree": [{"path": "skills/master-skill/SKILL.md", "type": "blob", "size": md.len()}]
                    })
                    .to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], body.as_bytes()).await;
                } else if path.ends_with("/skills/master-skill/SKILL.md") {
                    write_http_response(&mut stream, "200 OK", "text/plain", &[], md.as_bytes()).await;
                } else {
                    // Explicitly reject "main" with 404 to prove no hardcoded main fallback!
                    write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await;
                }
            }
        });

        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let cfg = GitHubConfig {
            api_base: base.clone(),
            raw_base: base.clone(),
        };

        let repo = marketplace_add_repo(&db, "org/master-repo").unwrap();
        marketplace_refresh_index(&db, Some(&repo.repo_id), Some(cfg.clone())).await.unwrap();
        let entries = marketplace_list_entries(&db, "", None, Some("org/master-repo")).unwrap();
        assert_eq!(entries.len(), 1);
        let e = &entries[0];

        let dl = marketplace_download(
            &db,
            MarketplaceDownloadRequest {
                repo: e.repo.clone(),
                path: e.path.clone(),
                commit_sha: e.commit_sha.clone(),
                files: e.files.clone(),
                license: e.license.clone(),
                requirements: e.requirements.clone(),
                group_uuid: None,
                accept_review_risk: false,
                conflict_action: None,
                git_ref: Some("master".into()),
                target_skill_uuid: None,
            },
            Some(cfg.clone()),
        )
        .await
        .unwrap();
        assert!(dl.skill_md.contains("Body v1"));

        // Upstream publishes v2 on master branch -> marketplace_update_skill MUST replace exact skill_uuid!
        *version.lock().unwrap() = 2;
        assert!(crate::services::marketplace::marketplace_update_skill(
            &db, &dl.skill_uuid, true, "sha_master_111", &dl.package_hash, Some(cfg.clone()),
        ).await.is_err());
        let updated = crate::services::marketplace::marketplace_update_skill(
            &db,
            &dl.skill_uuid,
            false,
            "sha_master_222",
            &dl.package_hash,
            Some(cfg.clone()),
        )
        .await
        .unwrap();
        assert_eq!(updated.skill_uuid, dl.skill_uuid);
        assert!(updated.skill_md.contains("Body v2"));
    }

    /// Regression 6: OAuth rejects bad nonce, bad audience, and missing drive.appdata scope.
    #[tokio::test]
    async fn test_oauth_rejects_bad_nonce_aud_or_missing_appdata_scope() {
        #[derive(Clone)]
        struct BadTokenCase {
            aud: &'static str,
            use_wrong_nonce: bool,
            scope: &'static str,
        }
        let cases = [
            BadTokenCase {
                aud: "test-client-id",
                use_wrong_nonce: true,
                scope: "openid email https://www.googleapis.com/auth/drive.appdata",
            },
            BadTokenCase {
                aud: "wrong-client-id",
                use_wrong_nonce: false,
                scope: "openid email https://www.googleapis.com/auth/drive.appdata",
            },
            BadTokenCase {
                aud: "test-client-id",
                use_wrong_nonce: false,
                scope: "openid email profile",
            },
        ];

        for case in cases {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let base = format!("http://127.0.0.1:{}", port);
            let nonce_holder = Arc::new(Mutex::new(String::new()));
            let nh_srv = Arc::clone(&nonce_holder);
            let base_srv = base.clone();

            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let _ = read_http_request(&mut stream).await;
                    let nonce = if case.use_wrong_nonce {
                        "tampered-nonce".to_string()
                    } else {
                        nh_srv.lock().unwrap().clone()
                    };
                    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
                    let payload = URL_SAFE_NO_PAD.encode(
                        serde_json::json!({
                            "iss": base_srv,
                            "aud": case.aud,
                            "sub": "sub-bad",
                            "nonce": nonce,
                            "exp": chrono::Utc::now().timestamp() + 3600,
                            "email": "bad@example.com",
                            "name": "Bad"
                        })
                        .to_string(),
                    );
                    let resp = serde_json::json!({
                        "access_token": "tok_bad",
                        "refresh_token": "ref_bad",
                        "id_token": format!("{}.{}.sig", header, payload),
                        "expires_in": 3600,
                        "scope": case.scope
                    })
                    .to_string();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                }
            });

            let oauth_cfg = OAuthConfig {
                client_id: "test-client-id".into(),
                client_secret: None,
                auth_url: format!("{}/auth", base),
                token_url: format!("{}/token", base),
                revoke_url: format!("{}/revoke", base),
                userinfo_url: format!("{}/userinfo", base),
            };
            let tmp = tempdir().unwrap();
            let db = Database::open(&tmp.path().join("lib")).unwrap();
            let store: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());
            let (start, session) = start_oauth_session(oauth_cfg).await.unwrap();
            *nonce_holder.lock().unwrap() = session.nonce.clone();
            let cb_url = format!("{}?code=mock_code&state={}", start.redirect_uri, start.state);
            let hit = tokio::spawn(async move {
                let _ = reqwest::get(&cb_url).await;
            });
            let res = complete_oauth_session(&db, store, session, 10).await;
            let _ = hit.await;
            assert!(res.is_err(), "Expected OAuth rejection for case aud={} wrong_nonce={} scope={}", case.aud, case.use_wrong_nonce, case.scope);
        }
    }

    /// Round-2 Regression 1 & 2 (Critical #1 + High #2 + Upgrade #1):
    /// - Remote update reconciles local `physical_installations.integrity = 'old'` without touching disk.
    /// - Remote trash -> purge propagates to Device B without resurrection, clears FTS5, and detaches local install into §22.3 orphan (`owner_skill_uuid = NULL`).
    /// - `device_profiles_list` sets `is_current = true` ONLY for the local machine.
    #[tokio::test]
    async fn test_sync_remote_trash_purge_install_reconcile_and_is_current() {
        #[derive(Default)]
        struct DriveMem {
            files: HashMap<String, (String, Vec<u8>)>,
            next_id: usize,
            active_nonce: String,
        }
        let state = Arc::new(Mutex::new(DriveMem::default()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);
        let st_srv = Arc::clone(&state);
        let base_srv = base.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (method, path, _headers, body) = read_http_request(&mut stream).await;
                if method == "POST" && path == "/token" {
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
                        let payload = URL_SAFE_NO_PAD.encode(
                            serde_json::json!({
                                "iss": base_srv,
                                "aud": "test-client-id",
                                "sub": "sub-r2-1",
                                "nonce": st.active_nonce,
                                "exp": chrono::Utc::now().timestamp() + 3600,
                                "email": "r2@example.com",
                                "name": "R2"
                            })
                            .to_string(),
                        );
                        serde_json::json!({
                            "access_token": "tok_r2",
                            "refresh_token": "ref_r2",
                            "id_token": format!("{}.{}.sig", header, payload),
                            "expires_in": 3600,
                            "scope": "openid email profile https://www.googleapis.com/auth/drive.appdata"
                        })
                        .to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "GET" && path.starts_with("/drive/v3/files?") {
                    let resp = {
                        let st = st_srv.lock().unwrap();
                        let list: Vec<_> = st
                            .files
                            .iter()
                            .map(|(id, (name, data))| serde_json::json!({"id": id, "name": name, "size": data.len().to_string()}))
                            .collect();
                        serde_json::json!({"files": list}).to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else if method == "GET" && path.starts_with("/drive/v3/files/") {
                    let fid = path.trim_start_matches("/drive/v3/files/").split('?').next().unwrap_or("");
                    let data = st_srv.lock().unwrap().files.get(fid).map(|(_, d)| d.clone());
                    match data {
                        Some(b) => write_http_response(&mut stream, "200 OK", "application/octet-stream", &[], &b).await,
                        None => write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await,
                    }
                } else if method == "POST" && path.starts_with("/upload/drive/v3/files") {
                    let raw = String::from_utf8_lossy(&body);
                    let boundary = raw.lines().next().unwrap_or("").trim().to_string();
                    let mut name = "unknown".to_string();
                    let mut file_bytes = Vec::new();
                    if !boundary.is_empty() {
                        let b_bytes = boundary.as_bytes();
                        let mut pos = Vec::new();
                        let mut i = 0;
                        while i + b_bytes.len() <= body.len() {
                            if &body[i..i + b_bytes.len()] == b_bytes {
                                pos.push(i);
                                i += b_bytes.len();
                            } else {
                                i += 1;
                            }
                        }
                        if pos.len() >= 3 {
                            let p1 = &body[pos[0] + b_bytes.len()..pos[1]];
                            if let Some(e) = p1.windows(4).position(|w| w == b"\r\n\r\n") {
                                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&p1[e + 4..]) {
                                    if let Some(n) = v.get("name").and_then(|s| s.as_str()) {
                                        name = n.to_string();
                                    }
                                }
                            }
                            let p2 = &body[pos[1] + b_bytes.len()..pos[2]];
                            if let Some(e) = p2.windows(4).position(|w| w == b"\r\n\r\n") {
                                let mut c = &p2[e + 4..];
                                if c.ends_with(b"\r\n") {
                                    c = &c[..c.len() - 2];
                                }
                                file_bytes = c.to_vec();
                            }
                        }
                    }
                    let resp = {
                        let mut st = st_srv.lock().unwrap();
                        st.next_id += 1;
                        let fid = format!("f{}", st.next_id);
                        st.files.insert(fid.clone(), (name, file_bytes));
                        serde_json::json!({"id": fid}).to_string()
                    };
                    write_http_response(&mut stream, "200 OK", "application/json", &[], resp.as_bytes()).await;
                } else {
                    write_http_response(&mut stream, "404 Not Found", "application/json", &[], b"{}").await;
                }
            }
        });

        let oauth_cfg = OAuthConfig {
            client_id: "test-client-id".into(),
            client_secret: None,
            auth_url: format!("{}/auth", base),
            token_url: format!("{}/token", base),
            revoke_url: format!("{}/revoke", base),
            userinfo_url: format!("{}/userinfo", base),
        };
        let drive_cfg = DriveConfig {
            api_base: base.clone(),
            retry_delays_ms: vec![10],
        };

        let tmp = tempdir().unwrap();
        let db_a = Database::open(&tmp.path().join("a")).unwrap();
        let db_b = Database::open(&tmp.path().join("b")).unwrap();
        let store_a: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());
        let store_b: Arc<dyn TokenStore> = Arc::new(InMemoryTokenStore::new());
        let ops_a = OperationManager::new();
        let ops_b = OperationManager::new();

        for (db, store) in [(&db_a, &store_a), (&db_b, &store_b)] {
            let (s, sess) = start_oauth_session(oauth_cfg.clone()).await.unwrap();
            state.lock().unwrap().active_nonce = sess.nonce.clone();
            let cb = format!("{}?code=c&state={}", s.redirect_uri, s.state);
            tokio::spawn(async move { let _ = reqwest::get(&cb).await; });
            complete_oauth_session(db, Arc::clone(store), sess, 10).await.unwrap();
        }

        // Device A imports skill and uploads
        let src = tmp.path().join("src/prop-skill");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("SKILL.md"), "---\nname: prop-skill\ndescription: v1\n---\n\nBody v1\n").unwrap();
        let insp = import_inspect(&db_a, &[src.to_string_lossy().to_string()]).unwrap();
        import_commit(&db_a, &insp.staging_id, UNGROUPED_UUID, &insp.candidates, &[ImportDecisionInput { candidate_id: insp.candidates[0].candidate_id.clone(), action: "import".into() }]).unwrap();
        let sk_a = fetch_skills_by_state(&db_a, "active").unwrap().pop().unwrap();
        sync_first_setup(&db_a, &ops_a, Arc::clone(&store_a), "upload_local", Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();

        // Device B downloads & installs locally on an agent
        sync_first_setup(&db_b, &ops_b, Arc::clone(&store_b), "download_remote", Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        let ag_b_root = tmp.path().join("ag_b");
        fs::create_dir_all(&ag_b_root).unwrap();
        let ag_b = agent_save(&db_b, AgentSaveInput {
            agent_uuid: None,
            display_name: "Agent B".into(),
            global_root: ag_b_root.to_string_lossy().to_string(),
            supports_project: false,
            project_subdir: None,
        }).unwrap();
        install_apply(&db_b, &ops_b, InstallApplyRequest {
            skill_uuids: vec![sk_a.skill_uuid.clone()],
            targets: vec![InstallTargetSpec { agent_uuid: ag_b.agent_uuid.clone(), scope: "Global".into(), project_path: None }],
            plan_id: None,
        }, None).unwrap();

        // High #2: device_profiles_list on Device B MUST have EXACTLY ONE is_current == true (Device B only!)
        let profiles_b = crate::services::cloud_restore::device_profiles_list(&db_b).unwrap();
        assert_eq!(profiles_b.len(), 2);
        assert_eq!(profiles_b.iter().filter(|p| p.is_current).count(), 1);
        let b_dev_uuid = db_b.get_meta("local_device_uuid").unwrap().unwrap();
        assert!(profiles_b.iter().find(|p| p.device_uuid == b_dev_uuid).unwrap().is_current);

        // Upgrade #1: Device A edits skill to v2 and syncs -> Device B syncs -> local install integrity becomes 'old' without touching disk!
        editor_commit(&db_a, &sk_a.skill_uuid, "---\nname: prop-skill\ndescription: v2\n---\n\nBody v2\n", &sk_a.package_hash, false).unwrap();
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        let r_b_upd = sync_now(&db_b, &ops_b, Arc::clone(&store_b), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        assert_eq!(r_b_upd.status, "synced");
        let inst_after_upd = crate::services::agents::installations_list(&db_b).unwrap();
        assert_eq!(inst_after_upd[0].integrity, "old");
        assert!(fs::read_to_string(ag_b_root.join("prop-skill/SKILL.md")).unwrap().contains("Body v1"));

        // Critical #1: Device A moves skill to trash and syncs -> Device B syncs -> skill MUST move to trash on B (NOT resurrected!)
        delete_skills_to_trash(&db_a, &[sk_a.skill_uuid.clone()]).unwrap();
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        let r_b_trash = sync_now(&db_b, &ops_b, Arc::clone(&store_b), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        assert_eq!(r_b_trash.status, "synced");
        assert!(fetch_skills_by_state(&db_b, "active").unwrap().is_empty());
        assert_eq!(fetch_skills_by_state(&db_b, "trash").unwrap().len(), 1);
        assert!(crate::services::library::list_skills_filtered(&db_b, None, "prop-skill", "all", "asc").unwrap().is_empty());

        // Device A purges from trash and syncs -> Device B syncs -> skill purged on B & local install detached into §22.3 orphan!
        crate::services::library::purge_from_trash(&db_a, &sk_a.skill_uuid).unwrap();
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        let r_b_purge = sync_now(&db_b, &ops_b, Arc::clone(&store_b), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        assert_eq!(r_b_purge.status, "synced");
        assert!(fetch_skills_by_state(&db_b, "trash").unwrap().is_empty());
        let inst_after_purge = crate::services::agents::installations_list(&db_b).unwrap();
        assert_eq!(inst_after_purge.len(), 1);
        assert!(inst_after_purge[0].owner_skill_uuid.is_none());
        assert!(ag_b_root.join("prop-skill/SKILL.md").exists()); // Invariant #6: disk untouched!

        // Device A syncs again -> skill stays purged (never resurrected by B!)
        sync_now(&db_a, &ops_a, Arc::clone(&store_a), Some(drive_cfg.clone()), Some(oauth_cfg.clone())).await.unwrap();
        assert!(fetch_skills_by_state(&db_a, "active").unwrap().is_empty());
        assert!(fetch_skills_by_state(&db_a, "trash").unwrap().is_empty());
    }

    /// Round-2 Regression 3 (Medium #1): `sync_resolve_conflict` with `keep_remote` updates all fields
    /// (`description_override`, `group_uuid`, `deleted_at`) and restores even when local row was deleted.
    #[test]
    fn test_sync_resolve_keep_remote_updates_all_fields_and_missing_row() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        let sub = "sub-kr";
        db.set_meta("active_sync_account_sub", sub).unwrap();

        let src = tmp.path().join("src/kr-skill");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("SKILL.md"), "---\nname: kr-skill\ndescription: orig\n---\n\nBody\n").unwrap();
        let insp = import_inspect(&db, &[src.to_string_lossy().to_string()]).unwrap();
        import_commit(&db, &insp.staging_id, UNGROUPED_UUID, &insp.candidates, &[ImportDecisionInput { candidate_id: insp.candidates[0].candidate_id.clone(), action: "import".into() }]).unwrap();
        let sk = fetch_skills_by_state(&db, "active").unwrap().pop().unwrap();

        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO sync_accounts (account_sub, email, display_name, dataset_uuid, dataset_epoch, enabled, paused, auto_sync, device_uuid, device_name)
                 VALUES (?1, 'kr@example.com', 'KR', 'ds-1', 1, 1, 0, 1, 'dev-1', 'Mac')",
                rusqlite::params![sub],
            ).unwrap();
            // Simulate local row missing completely (deleted) while remote is active with description_override
            conn.execute("DELETE FROM skills WHERE skill_uuid = ?1", rusqlite::params![sk.skill_uuid]).unwrap();
            let remote_snap = serde_json::json!({
                "skill_uuid": sk.skill_uuid,
                "display_name": "Remote Renamed",
                "description_override": "Remote custom description",
                "group_uuid": UNGROUPED_UUID,
                "slug": "kr-skill",
                "package_hash": sk.package_hash,
                "source": null,
                "state": "active",
                "updated_at": now,
                "deleted_at": null
            });
            conn.execute(
                "INSERT INTO conflict_backups (backup_id, account_sub, dataset_epoch, storage_scope, conflict_id, entity_type, entity_uuid, display_name, package_hash, metadata_snapshot_json, context, created_at)
                 VALUES ('bak-1', ?1, 1, 'local', 'cf-kr', 'skill', ?2, 'Remote Renamed', ?3, ?4, 'test', ?5)",
                rusqlite::params![sub, sk.skill_uuid, sk.package_hash, remote_snap.to_string(), now],
            ).unwrap();
        }

        let json: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT metadata_snapshot_json FROM conflict_backups WHERE backup_id='bak-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let remote: super::cloud_sync::SyncSkillEntry = serde_json::from_str(&json).unwrap();
        let mut manifest = super::cloud_sync::build_local_manifest(&db, sub).unwrap();
        let mut left = remote.clone();
        left.display_name = "Earlier".into();
        super::cloud_sync::choose_version(
            &mut manifest.skills,
            &left,
            &remote,
            &ReviewedChoice {
                conflict_id: "cf-kr".into(),
                signature: "review".into(),
                choice: "keep_remote".into(),
            },
        )
        .unwrap();
        super::cloud_sync::apply_manifest_to_local_db(&db, sub, &manifest, false, None).unwrap();
        let restored = crate::services::library::get_skill_by_uuid(&db, &sk.skill_uuid).unwrap();
        assert_eq!(restored.display_name, "Remote Renamed");
        assert_eq!(restored.description_override.as_deref(), Some("Remote custom description"));
        let fts = crate::services::library::list_skills_filtered(&db, None, "Remote Renamed", "all", "asc").unwrap();
        assert_eq!(fts.len(), 1);
    }

    /// Round-2 Regression 4 (High #3a/b/c + Upgrade #2):
    /// Cross-Device Cloud Restore uses exact `(skill_uuid, target)` pairs (no Cartesian product),
    /// skips unmapped blank Projects, and respects `selected_agents` for built-in agents.
    #[test]
    fn test_cloud_restore_exact_pairs_partial_projects_and_agent_filter() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let now = chrono::Utc::now().to_rfc3339();
        let sub = "sub-cr";
        db.set_meta("active_sync_account_sub", sub).unwrap();

        // Import 2 distinct skills: skill-one & skill-two
        let d1 = tmp.path().join("src/skill-one");
        let d2 = tmp.path().join("src/skill-two");
        fs::create_dir_all(&d1).unwrap();
        fs::create_dir_all(&d2).unwrap();
        fs::write(d1.join("SKILL.md"), "---\nname: skill-one\ndescription: One\n---\n\nOne\n").unwrap();
        fs::write(d2.join("SKILL.md"), "---\nname: skill-two\ndescription: Two\n---\n\nTwo\n").unwrap();
        for d in [&d1, &d2] {
            let insp = import_inspect(&db, &[d.to_string_lossy().to_string()]).unwrap();
            import_commit(&db, &insp.staging_id, UNGROUPED_UUID, &insp.candidates, &[ImportDecisionInput { candidate_id: insp.candidates[0].candidate_id.clone(), action: "import".into() }]).unwrap();
        }
        let skills = fetch_skills_by_state(&db, "active").unwrap();
        let s1 = skills.iter().find(|s| s.slug == "skill-one").unwrap();
        let s2 = skills.iter().find(|s| s.slug == "skill-two").unwrap();

        // Override built-in Claude Code & Codex global_root to temp sandbox paths
        let claude_root = tmp.path().join("claude_global");
        let codex_root = tmp.path().join("codex_global");
        fs::create_dir_all(&claude_root).unwrap();
        fs::create_dir_all(&codex_root).unwrap();
        let (claude_uuid, codex_uuid): (String, String) = {
            let conn = db.conn.lock().unwrap();
            let c1: String = conn.query_row("SELECT agent_uuid FROM agents WHERE adapter_key = 'claude-code'", [], |r| r.get(0)).unwrap();
            let c2: String = conn.query_row("SELECT agent_uuid FROM agents WHERE adapter_key = 'codex'", [], |r| r.get(0)).unwrap();
            conn.execute("UPDATE agents SET global_root = ?1 WHERE agent_uuid = ?2", rusqlite::params![claude_root.to_string_lossy().to_string(), c1]).unwrap();
            conn.execute("UPDATE agents SET global_root = ?1 WHERE agent_uuid = ?2", rusqlite::params![codex_root.to_string_lossy().to_string(), c2]).unwrap();

            // Seed remote device profile:
            // - skill-one on Claude Global + Claude Project p1
            // - skill-two on Codex Global + Codex Project p2
            let recs = serde_json::json!([
                {
                    "skill_uuid": s1.skill_uuid, "skill_name": s1.display_name, "package_hash": s1.package_hash,
                    "adapter_key": "claude-code", "agent_display_name": "Claude Code", "custom_agent_uuid": null,
                    "scope": "Global", "project_uuid": null, "project_name": null
                },
                {
                    "skill_uuid": s1.skill_uuid, "skill_name": s1.display_name, "package_hash": s1.package_hash,
                    "adapter_key": "claude-code", "agent_display_name": "Claude Code", "custom_agent_uuid": null,
                    "scope": "Project", "project_uuid": "p1", "project_name": "ProjOne"
                },
                {
                    "skill_uuid": s2.skill_uuid, "skill_name": s2.display_name, "package_hash": s2.package_hash,
                    "adapter_key": "codex", "agent_display_name": "Codex", "custom_agent_uuid": null,
                    "scope": "Global", "project_uuid": null, "project_name": null
                },
                {
                    "skill_uuid": s2.skill_uuid, "skill_name": s2.display_name, "package_hash": s2.package_hash,
                    "adapter_key": "codex", "agent_display_name": "Codex", "custom_agent_uuid": null,
                    "scope": "Project", "project_uuid": "p2", "project_name": "ProjTwo"
                }
            ]);
            conn.execute(
                "INSERT INTO sync_device_profiles (account_sub, device_uuid, display_name, is_current, records_json, updated_at)
                 VALUES (?1, 'dev-remote', 'Old Mac', 0, ?2, ?3)",
                rusqlite::params![sub, recs.to_string(), now],
            ).unwrap();
            (c1, c2)
        };

        // 1) Map p1 ONLY (leave p2 blank -> skipped cleanly!) & enable BOTH agents -> verify NO Cartesian product!
        let proj1_local = tmp.path().join("local_proj_1");
        fs::create_dir_all(&proj1_local).unwrap();
        let req_both = CloudRestoreRequest {
            source_device_uuid: "dev-remote".into(),
            selected_skill_uuids: vec![s1.skill_uuid.clone(), s2.skill_uuid.clone()],
            agent_mappings: HashMap::new(),
            project_mappings: HashMap::from([("p1".into(), proj1_local.to_string_lossy().to_string())]),
            include_project_scope: true,
            selected_agents: Some(vec![claude_uuid.clone(), codex_uuid.clone()]),
        };
        let plan_both = cloud_restore_plan(&db, &req_both).unwrap();
        // Exact 3 rows: (s1, claude Global), (s1, claude p1), (s2, codex Global). NOT 4 or 6!
        assert_eq!(plan_both.rows.len(), 3);
        assert!(!plan_both.rows.iter().any(|r| r.skill_uuid == s1.skill_uuid && r.agent_uuid == codex_uuid));
        assert!(!plan_both.rows.iter().any(|r| r.skill_uuid == s2.skill_uuid && r.agent_uuid == claude_uuid));

        // 2) Disable Codex via selected_agents -> ONLY Claude Code rows (s1 Global + s1 p1) installed!
        let req_claude_only = CloudRestoreRequest {
            selected_agents: Some(vec![claude_uuid.clone()]),
            ..req_both
        };
        let sum = cloud_restore_apply(&db, &ops, &req_claude_only, None).unwrap();
        assert_eq!(sum.ok_count, 2);
        assert!(claude_root.join("skill-one/SKILL.md").exists());
        assert!(proj1_local.join(".claude/skills/skill-one/SKILL.md").exists());
        assert!(!codex_root.join("skill-two/SKILL.md").exists());
        assert!(!claude_root.join("skill-two/SKILL.md").exists());
    }

    /// Round-2 Regression 5 (High #4 + Upgrade #3):
    /// Newly discovered unmanaged skills have `tracked == true`; removing Project root `/proj`
    /// marks ONLY Claude's `/proj` location as `tracked == false` while keeping `/proj-2` `tracked == true`.
    #[test]
    fn test_scan_unmanaged_tracked_and_root_removal_path_component_safe() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();
        let ops = OperationManager::new();

        let claude_uuid: String = {
            let conn = db.conn.lock().unwrap();
            conn.query_row("SELECT agent_uuid FROM agents WHERE adapter_key = 'claude-code'", [], |r| r.get(0)).unwrap()
        };

        let proj1 = tmp.path().join("proj");
        let proj2 = tmp.path().join("proj-2");
        fs::create_dir_all(proj1.join(".claude/skills/unmanaged-a")).unwrap();
        fs::create_dir_all(proj2.join(".claude/skills/unmanaged-b")).unwrap();
        fs::write(proj1.join(".claude/skills/unmanaged-a/SKILL.md"), "---\nname: unmanaged-a\ndescription: A\n---\n\nA\n").unwrap();
        fs::write(proj2.join(".claude/skills/unmanaged-b/SKILL.md"), "---\nname: unmanaged-b\ndescription: B\n---\n\nB\n").unwrap();

        let roots1 = crate::services::agents::scan_root_add(&db, &proj1.to_string_lossy(), "Project", Some(&claude_uuid)).unwrap();
        let _roots2 = crate::services::agents::scan_root_add(&db, &proj2.to_string_lossy(), "Project", Some(&claude_uuid)).unwrap();

        let scan_res = crate::services::scanner::scan_start(
            &db,
            &ops,
            crate::services::scanner::ScanStartOptions {
                agent_uuids: Some(vec![claude_uuid.clone()]),
                include_projects: true,
                codex_config_override: None,
            },
            None,
        ).unwrap();

        // Both newly discovered unmanaged skills MUST have tracked == true!
        let obs_a = scan_res.observations.iter().find(|o| o.slug == "unmanaged-a").unwrap();
        let obs_b = scan_res.observations.iter().find(|o| o.slug == "unmanaged-b").unwrap();
        assert!(obs_a.locations.iter().all(|l| l.tracked));
        assert!(obs_b.locations.iter().all(|l| l.tracked));

        // Remove `/proj` root -> scan_last_result MUST mark `/proj` untracked while keeping `/proj-2` tracked!
        crate::services::agents::scan_root_remove(&db, &roots1[0].root_uuid).unwrap();
        let refreshed = crate::services::scanner::scan_last_result(&db).unwrap().unwrap();
        let obs_a2 = refreshed.observations.iter().find(|o| o.slug == "unmanaged-a").unwrap();
        let obs_b2 = refreshed.observations.iter().find(|o| o.slug == "unmanaged-b").unwrap();
        assert!(obs_a2.locations.iter().all(|l| !l.tracked), "Removed /proj root should be untracked");
        assert!(obs_b2.locations.iter().all(|l| l.tracked), "Sibling /proj-2 root must remain tracked");
    }

    /// Round-2 Regression 6 (Medium #2b): `get_skill_by_uuid` O(1) lookup (active, trash, missing)
    /// and `list_skills_filtered` single-batch FTS5 hydration.
    #[test]
    fn test_library_get_skill_by_uuid_and_fts_batch() {
        let tmp = tempdir().unwrap();
        let db = Database::open(&tmp.path().join("lib")).unwrap();

        for i in 1..=3 {
            let d = tmp.path().join(format!("src/batch-skill-{}", i));
            fs::create_dir_all(&d).unwrap();
            fs::write(
                d.join("SKILL.md"),
                format!("---\nname: batch-skill-{}\ndescription: Shared keyword alpha {}\n---\n\nContent {}\n", i, i, i),
            ).unwrap();
            let insp = import_inspect(&db, &[d.to_string_lossy().to_string()]).unwrap();
            import_commit(&db, &insp.staging_id, UNGROUPED_UUID, &insp.candidates, &[ImportDecisionInput { candidate_id: insp.candidates[0].candidate_id.clone(), action: "import".into() }]).unwrap();
        }
        let all = fetch_skills_by_state(&db, "active").unwrap();
        assert_eq!(all.len(), 3);

        // Move skill #3 to trash
        let s3 = all.iter().find(|s| s.slug == "batch-skill-3").unwrap().clone();
        delete_skills_to_trash(&db, &[s3.skill_uuid.clone()]).unwrap();

        // get_skill_by_uuid finds active, finds trash, rejects unknown
        assert_eq!(crate::services::library::get_skill_by_uuid(&db, &all[0].skill_uuid).unwrap().state, "active");
        assert_eq!(crate::services::library::get_skill_by_uuid(&db, &s3.skill_uuid).unwrap().state, "trash");
        assert!(crate::services::library::get_skill_by_uuid(&db, "non-existent-uuid").is_err());

        // FTS5 batch search returns exactly the 2 active matching skills
        let hits = crate::services::library::list_skills_filtered(&db, None, "alpha", "all", "asc").unwrap();
        assert_eq!(hits.len(), 2);
    }
}

#[cfg(test)]
mod bench_m1_suite {
    use rusqlite::params;
    use std::time::Instant;
    use tempfile::tempdir;

    use crate::core::db::Database;
    use crate::core::models::UNGROUPED_UUID;
    use crate::services::library::{fetch_skills_by_state, list_skills_filtered};

    fn summarize_ms(mut samples: Vec<f64>) -> (f64, f64, f64) {
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = samples.len();
        let med = samples[n / 2];
        let p95 = samples[((n as f64) * 0.95).floor().min((n - 1) as f64) as usize];
        let max = *samples.last().unwrap();
        (med, p95, max)
    }

    fn seed_synthetic_skills(db: &Database, count: usize) {
        let now = chrono::Utc::now().to_rfc3339();
        let mut conn = db.conn.lock().unwrap();
        let tx = conn.transaction().unwrap();
        for i in 0..count {
            let hash = format!("{:064x}", i + 1);
            let slug = format!("skill-bench-{:05}", i);
            let name = format!("Skill Benchmark {:05}", i);
            let desc = format!("Mô tả chi tiết tiếng Việt cho skill kiểm thử hiệu năng số {}", i);
            let md = format!("---\nname: {}\ndescription: {}\n---\n\n# {}\nBody content {}\n", slug, desc, name, i);
            let uuid = format!("00000000-0000-4000-9000-{:012}", i);
            tx.execute(
                "INSERT INTO packages (package_hash, total_bytes, file_count, manifest_json, skill_md_text, slug, yaml_description, validation_status, safety_status, safety_reasons_json, created_at)
                 VALUES (?1, 128, 1, '{\"version\":1,\"entries\":[]}', ?2, ?3, ?4, 'valid', 'clean', '[]', ?5)",
                params![hash, md, slug, desc, now],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO skills (skill_uuid, display_name, group_uuid, slug, package_hash, revision, state, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, 'active', ?6, ?6)",
                params![uuid, name, UNGROUPED_UUID, slug, hash, now],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO skills_fts (skill_uuid, display_name, description, skill_md) VALUES (?1, ?2, ?3, ?4)",
                params![uuid, name, desc, md],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }

    #[test]
    #[ignore]
    fn bench_m1() {
        // Fixture A: 1,000 skills (§19)
        let tmp_a = tempdir().unwrap();
        let db_a = Database::open(&tmp_a.path().join("fix_a")).unwrap();
        seed_synthetic_skills(&db_a, 1_000);

        let mut list_a = Vec::new();
        let mut search_a = Vec::new();
        for _ in 0..30 {
            let t0 = Instant::now();
            let rows = fetch_skills_by_state(&db_a, "active").unwrap();
            assert_eq!(rows.len(), 1_000);
            list_a.push(t0.elapsed().as_secs_f64() * 1000.0);

            let t1 = Instant::now();
            let found = list_skills_filtered(&db_a, None, "00500", "all", "asc").unwrap();
            assert_eq!(found.len(), 1);
            search_a.push(t1.elapsed().as_secs_f64() * 1000.0);
        }
        let (la_med, la_p95, la_max) = summarize_ms(list_a);
        let (sa_med, sa_p95, sa_max) = summarize_ms(search_a);
        println!(
            "FIXTURE_A (1,000 skills, n=30): list median={:.2}ms p95={:.2}ms max={:.2}ms | search median={:.2}ms p95={:.2}ms max={:.2}ms",
            la_med, la_p95, la_max, sa_med, sa_p95, sa_max
        );

        // Fixture B: 10,000 metadata entries (§19)
        let tmp_b = tempdir().unwrap();
        let db_b = Database::open(&tmp_b.path().join("fix_b")).unwrap();
        seed_synthetic_skills(&db_b, 10_000);

        let mut search_b = Vec::new();
        for _ in 0..30 {
            let t0 = Instant::now();
            let found = list_skills_filtered(&db_b, None, "09999", "all", "asc").unwrap();
            assert_eq!(found.len(), 1);
            search_b.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let (sb_med, sb_p95, sb_max) = summarize_ms(search_b);
        println!(
            "FIXTURE_B (10,000 skills, n=30): search median={:.2}ms p95={:.2}ms max={:.2}ms",
            sb_med, sb_p95, sb_max
        );
    }
}
