//! Explicit QA harness. Uses only fresh QA directories, never the default library.
use skill_manager_lib::{
    core::{db::Database, ops::OperationManager},
    services::{cloud_sync, folder_native, folder_store, library, transfer},
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 {
        return Err(
            "Usage: verify_icloud <QA parent on iCloud> <local QA library> <evidence.json>".into(),
        );
    }
    let parent = PathBuf::from(&args[1]);
    let root = PathBuf::from(&args[2]);
    if !parent
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .starts_with("Skillhub-QA-")
        || root.exists()
    {
        return Err("Fresh explicit QA paths required".into());
    }
    fs::create_dir(&parent)?;
    if !folder_native::is_icloud(&parent)? {
        return Err("QA parent is not in real iCloud".into());
    }
    let db = Database::open(&root)?;
    let ops = OperationManager::new();
    let source = root
        .parent()
        .unwrap()
        .join("icloud-qa");
    fs::create_dir(&source)?;
    fs::write(
        source.join("SKILL.md"),
        "---\nname: icloud-qa\ndescription: Isolated verification\n---\n\nQA only\n",
    )?;
    let preview = transfer::import_inspect(&db, &[source.to_string_lossy().into()])?;
    let result = transfer::import_commit(
        &db,
        &preview.staging_id,
        skill_manager_lib::core::models::UNGROUPED_UUID,
        &preview.candidates,
        &[transfer::ImportDecisionInput {
            candidate_id: preview.candidates[0].candidate_id.clone(),
            action: "import".into(),
        }],
    )?;
    assert_eq!(result.ok_count, 1);
    let before = library::fetch_skills_by_state(&db, "active")?
        .pop()
        .unwrap();
    let store = folder_store::create(&db, &parent.to_string_lossy())?;
    let client = folder_store::FolderClient::new(&db, &store)?;
    let outcome = ops
        .cloud_scope(cloud_sync::sync_first_setup(&db, &ops, "upload_local"))
        .await?;
    assert_eq!(outcome.status, "synced");
    let path = client.root.clone();
    drop(client);
    drop(db);
    let reopened = Database::open(&root)?;
    let client = folder_store::FolderClient::new(&reopened, &store)?;
    assert_eq!(client.root, path);
    let after = library::get_skill_by_uuid(&reopened, &before.skill_uuid)?;
    assert_eq!(before.package_hash, after.package_hash);
    let files = client.list_files().await?;
    assert!(files.iter().any(|f| f.name.starts_with("pkg-")));
    let start = Instant::now();
    let uploaded = loop {
        if client.all_uploaded().await? {
            break true;
        }
        if start.elapsed() > Duration::from_secs(90) {
            break false;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    };
    folder_store::disconnect(&reopened)?;
    assert!(!cloud_sync::sync_status(&reopened)?.connected);
    folder_native::coordinated_delete(&parent, |actual| {
        fs::remove_dir_all(actual)?;
        Ok(())
    })?;
    fs::remove_dir_all(&source)?;
    fs::write(
        &args[3],
        serde_json::to_vec_pretty(
            &serde_json::json!({"passed":uploaded,"real_iCloud":true,"production_library_code":true,"bookmark_reopened":true,"uuid_hash_preserved":true,"os_confirmed_uploaded":uploaded,"disconnect_preserves_library":library::get_skill_by_uuid(&reopened,&before.skill_uuid).is_ok(),"qa_cloud_removed":!parent.exists(),"physical_macs":1,"managed_file_count":files.len(),"library_path":root}),
        )?,
    )?;
    if !uploaded {
        return Err("OS did not confirm upload within QA window".into());
    }
    println!("REAL_ICLOUD_PASSED");
    Ok(())
}
