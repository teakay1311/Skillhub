//! Small, explicitly isolated native smoke fixture. No network or real Agent roots.
use skill_manager_lib::{core::{db::Database,models::UNGROUPED_UUID},services::{agents,transfer}};
use std::{fs,path::PathBuf};
fn main()->Result<(),Box<dyn std::error::Error>> {
 let base=PathBuf::from(std::env::args().nth(1).ok_or("Explicit QA root required")?);
 if !base.is_absolute() || base.exists() || !base.file_name().unwrap().to_string_lossy().starts_with("Skillhub-QA-system-") {return Err("Fresh isolated QA root required".into());}
 let db=Database::open(&base.join("library"))?;
 fs::create_dir_all(base.join("empty"))?;
 db.conn.lock().unwrap().execute("UPDATE agents SET adapter_key='qa:'||agent_uuid,global_root=?1",[base.join("empty").to_string_lossy().as_ref()])?;
 db.conn.lock().unwrap().execute("UPDATE catalog_repos SET enabled=0",[])?;
 db.set_meta("watch_enabled","0")?;
 fs::create_dir_all(base.join("agent"))?;
 agents::agent_save(&db,agents::AgentSaveInput{agent_uuid:None,display_name:"QA Agent".into(),global_root:base.join("agent").to_string_lossy().into_owned(),supports_project:false,project_subdir:None})?;
 for name in ["qa-edit-skill","qa-other-skill"] {
  let source=base.join("source").join(name);fs::create_dir_all(&source)?;
  fs::write(source.join("SKILL.md"),format!("---\nname: {name}\ndescription: Native repair smoke\n---\n\nOriginal QA body\n"))?;
  let preview=transfer::import_inspect(&db,&[source.to_string_lossy().into_owned()])?;
  transfer::import_commit(&db,&preview.staging_id,UNGROUPED_UUID,&preview.candidates,&[transfer::ImportDecisionInput{candidate_id:preview.candidates[0].candidate_id.clone(),action:"import".into()}])?;
 }
 println!("{}",base.join("library").canonicalize()?.display());
 Ok(())
}
