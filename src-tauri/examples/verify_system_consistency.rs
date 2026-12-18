//! Explicit isolated QA fixture. Never uses a default/user library or real Agent roots.
use rusqlite::params;
use skill_manager_lib::{
    core::{db::Database, ops::OperationManager},
    services::{agents::*, library::*, linked_sources::*, marketplace, scanner::*},
};
use std::{fs, path::Path};
fn package(path: &Path, name: &str) {
    fs::create_dir_all(path).unwrap();
    fs::write(path.join("SKILL.md"),format!("---\nname: {name}\ndescription: System consistency QA\n---\n\nSafe original body for QA.\n")).unwrap();
}
fn add(db: &Database, name: &str, path: &Path) -> String {
    fs::create_dir_all(path).unwrap();
    agent_save(
        db,
        AgentSaveInput {
            agent_uuid: None,
            display_name: name.into(),
            global_root: path.to_string_lossy().into_owned(),
            supports_project: false,
            project_subdir: None,
        },
    )
    .unwrap()
    .agent_uuid
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 2 || !matches!(args[0].as_str(), "seed" | "online") {
        return Err(
            "Usage: verify_system_consistency seed|online /absolute/Skillhub-QA-system-*".into(),
        );
    }
    let base = Path::new(&args[1]);
    if !base.is_absolute()
        || !base
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("Skillhub-QA-system-")
    {
        return Err("Explicit QA folder required".into());
    }
    if args[0] == "seed" && base.exists() {
        return Err("QA folder must be fresh".into());
    }
    if args[0] == "online" && !base.join("library/skill_manager.db").is_file() {
        return Err("Seed QA first".into());
    }
    let db = Database::open(&base.join("library"))?;
    let ops = OperationManager::new();
    if args[0] == "online" {
        if db.get_meta("qa_system_consistency")?.as_deref() != Some("1") {
            return Err("QA marker required".into());
        }
        let result =
            marketplace::marketplace_discover(&db, "agent skills planning", 1, None).await?;
        fs::write(
            base.join("discovery-online.json"),
            serde_json::to_vec_pretty(&result)?,
        )?;
        println!(
            "PUBLIC_DISCOVERY repos={} checked={} entries={} paused={} errors={:?}",
            result.repos.len(),
            result.checked,
            result.entries.len(),
            result.paused,
            result.errors
        );
        return Ok(());
    }
    db.set_meta("qa_system_consistency", "1")?;
    // Keep builtin IDs stable, redirect every scan to QA roots, disable real shared-root adapters.
    db.conn.lock().unwrap().execute("UPDATE agents SET adapter_key='qa:'||agent_uuid,global_root=?1,capabilities_json='{\"supports_project\":false}'",[base.join("empty").to_string_lossy().as_ref()])?;
    fs::create_dir_all(base.join("empty"))?;
    let root = base.join("sources");
    let duplicate = base.join("duplicates");
    fs::create_dir_all(&duplicate)?;
    for n in 0..4 {
        let id = add(&db, &format!("QA Direct {n}"), &root);
        scan_root_add(&db, duplicate.to_str().unwrap(), "Global", Some(&id))?;
    }
    let aliases = base.join("aliases");
    add(&db, "QA Alias", &aliases);
    for i in 0..429 {
        let name = format!("skill-{i:03}");
        package(&root.join(&name), &name);
        if i < 19 {
            package(&duplicate.join(&name), &name);
        }
    }
    for i in 0..298 {
        std::os::unix::fs::symlink(
            root.join(format!("skill-{i:03}")),
            aliases.join(format!("skill-{i:03}")),
        )?;
    }
    for i in 0..19 {
        std::os::unix::fs::symlink(
            duplicate.join(format!("skill-{i:03}")),
            aliases.join(format!("duplicate-{i:03}")),
        )?;
    }
    let hermes = base.join("hermes");
    for i in 0..44 {
        let name = format!("hermes-qa-{i:02}");
        package(&hermes.join(format!("category-{}/{}", i % 4, name)), &name);
    }
    db.conn.lock().unwrap().execute("UPDATE agents SET adapter_key='hermes',global_root=?1 WHERE agent_uuid='00000000-0000-4000-8000-00000000a005'",[hermes.to_string_lossy().as_ref()])?;
    let scan = scan_start(
        &db,
        &ops,
        ScanStartOptions {
            agent_uuids: None,
            include_projects: false,
            codex_config_override: Some(base.join("absent.toml")),
        },
        None,
    )?;
    let workspace = db.get_meta("workspace_uuid")?.unwrap();
    let mut last = None;
    for i in 0..29 {
        let target = root.join(format!("skill-{i:03}"));
        let request = SourceRequest {
            workspace_uuid: workspace.clone(),
            physical_key: skill_manager_lib::core::fs_atomic::physical_key_for(&target),
            action: "adopt".into(),
            source_entry_id: None,
            skill_uuid: None,
        };
        let plan = preview(&db, &ops, request.clone())?;
        last = Some(adopt(&db, &ops, request, &plan.plan_id)?);
    }
    let last = get_skill_by_uuid(&db, &last.unwrap())?;
    let now = chrono::Utc::now().to_rfc3339();
    for i in 29..429 {
        let id = uuid::Uuid::new_v4().to_string();
        let name = format!("QA Library {i:03}");
        let c = db.conn.lock().unwrap();
        c.execute("INSERT INTO skills(skill_uuid,display_name,group_uuid,slug,package_hash,revision,state,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,1,'active',?6,?6)",params![id,name,last.group_uuid,last.slug,last.package_hash,now])?;
        Database::upsert_skill_fts(&c, &id, &name, "QA metadata", &last.skill_md, true)?;
    }
    // Refresh scan-to-owner projections after adoption, preserving the isolated source graph.
    scan_start(
        &db,
        &ops,
        ScanStartOptions {
            agent_uuids: None,
            include_projects: false,
            codex_config_override: Some(base.join("absent.toml")),
        },
        None,
    )?;
    skill_manager_lib::services::catalog_cache::seed_bundled_catalog(&db)?;
    fs::write(
        base.join("seed-evidence.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"workspace":workspace,"library":db.root_path(),"observations_before_adoption":scan.total_skills,"physical_targets":scan.total_locations,"library_skills":fetch_skills_by_state(&db,"active")?.len(),"hermes_skills":44}),
        )?,
    )?;
    println!("QA_READY {}", base.join("library").display());
    Ok(())
}
