//! Explicit QA only; never opens the user's default library or installs onto Agents.
use serde_json::json;
use skill_manager_lib::{
    commands::AppBackendState,
    core::db::Database,
    services::{catalog_cache, library, marketplace},
};
use std::{fs, path::Path, time::Instant};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 3 || !matches!(args[0].as_str(), "offline" | "online") {
        return Err("Usage: verify_marketplace <offline|online> <fresh Skillhub-QA-marketplace-* folder> <evidence.json>".into());
    }
    let root = Path::new(&args[1]);
    let output = Path::new(&args[2]);
    if !root.is_absolute()
        || !root
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("Skillhub-QA-marketplace-"))
    {
        return Err("Explicit isolated QA folder required".into());
    }
    if args[0] == "offline" && root.exists() {
        return Err("Offline initialization requires a fresh QA directory".into());
    }
    if args[0] == "online" && !root.join("skill_manager.db").is_file() {
        return Err("Run offline QA first".into());
    }
    let start = Instant::now();
    let db = Database::open(root)?;
    if args[0] == "online" && db.get_meta("qa_marketplace_fixture_v1")?.as_deref() != Some("1") {
        return Err("QA marker not found".into());
    }
    let state = AppBackendState::new(db);
    if args[0] == "offline" {
        state.db.set_meta("qa_marketplace_fixture_v1", "1")?;
    }
    let (repos, entries) = marketplace::marketplace_catalog_snapshot(&state.db)?;
    let expected = catalog_cache::bundled()?
        .repos
        .iter()
        .map(|r| r.entries.len())
        .sum::<usize>();
    assert_eq!(repos.len(), 4);
    assert!(entries.len() >= expected);
    assert!(entries
        .iter()
        .all(|e| !e.skill_md.is_empty() && !e.files.is_empty()));
    let mut evidence = json!({"phase":args[0],"qa_root":root,"initial_catalog_entries":entries.len(),"sources":repos,"local_startup_ms":start.elapsed().as_millis(),"user_library_used":false,"agent_installation_performed":false});
    if args[0] == "offline" {
        assert!(library::fetch_skills_by_state(&state.db, "active")?.is_empty());
        evidence["network_calls_in_phase"] = json!(0);
    } else {
        let native_auto_observed = repos
            .iter()
            .filter(|r| r.enabled)
            .all(|r| r.last_checked_at.is_some());
        evidence["native_auto_refresh_observed_before_harness"] = json!(native_auto_observed);
        if !native_auto_observed {
            let network_start = Instant::now();
            state
                .ops
                .cloud_scope(marketplace::marketplace_refresh_index(
                    &state.db, None, None,
                ))
                .await?;
            evidence["real_refresh_ms"] = json!(network_start.elapsed().as_millis());
        }
        let (_, current) = marketplace::marketplace_catalog_snapshot(&state.db)?;
        let entry = current
            .into_iter()
            .filter(|e| e.repo == "vercel-labs/agent-skills" && e.risk != "blocked")
            .min_by_key(|e| e.files.len())
            .ok_or("No small verified QA package")?;
        let download = state
            .ops
            .cloud_scope(marketplace::marketplace_download(
                &state.db,
                marketplace::MarketplaceDownloadRequest {
                    repo: entry.repo.clone(),
                    path: entry.path.clone(),
                    commit_sha: entry.commit_sha.clone(),
                    files: entry.files,
                    license: entry.license,
                    requirements: entry.requirements,
                    group_uuid: None,
                    accept_review_risk: true,
                    conflict_action: None,
                    git_ref: None,
                    target_skill_uuid: None,
                },
                None,
            ))
            .await?;
        assert!(download.installed_agents.is_empty());
        let status = marketplace::marketplace_list_entries(&state.db, "", None, Some(&entry.repo))?
            .into_iter()
            .find(|e| e.path == entry.path)
            .ok_or("Downloaded entry missing")?;
        assert_eq!(status.status, "Đã tải");
        assert_eq!(
            status.local_skill_uuid.as_deref(),
            Some(download.skill_uuid.as_str())
        );
        evidence["download"] = json!({"repo":entry.repo,"path":entry.path,"commit":entry.commit_sha,"skill_uuid":download.skill_uuid,"package_hash":download.package_hash,"status":status.status,"installed_agents":download.installed_agents});
        let uuid = download.skill_uuid.clone();
        let hash = download.package_hash.clone();
        drop(state);
        let reopened = Database::open(root)?;
        let skill = library::get_skill_by_uuid(&reopened, &uuid)?;
        assert_eq!(skill.package_hash, hash);
        assert!(skill.installed_agents.is_empty());
        let conn = reopened.conn.lock().unwrap();
        assert_eq!(
            conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?,
            "ok"
        );
        assert!(!conn.prepare("PRAGMA foreign_key_check")?.exists([])?);
        evidence["reopen_preserves_uuid_hash_status"] = json!(true);
        evidence["sqlite_integrity"] = json!("ok");
        evidence["foreign_key_violations"] = json!(0);
    }
    fs::write(output, serde_json::to_vec_pretty(&evidence)?)?;
    println!("{}", serde_json::to_string_pretty(&evidence)?);
    Ok(())
}
