use super::{agents::*, installer::*, library::*, scanner::*, transfer::*};
use crate::core::{db::Database, models::UNGROUPED_UUID, ops::OperationManager};
use std::fs;

#[test]
fn f02_special_names_keep_global_project_install_scan_and_rename_links() {
    let t=tempfile::tempdir().unwrap();let base=t.path().canonicalize().unwrap();
    let root=base.join("library");let db=Database::open(&root).unwrap();
    let source=base.join("qa-package");fs::create_dir(&source).unwrap();
    fs::write(source.join("SKILL.md"),"---\nname: qa-package\ndescription: QA\n---\n\nQA\n").unwrap();
    fs::write(source.join("resource.txt"),"same resource").unwrap();
    let p=import_inspect(&db,&[source.to_string_lossy().into()]).unwrap();
    import_commit(&db,&p.staging_id,UNGROUPED_UUID,&p.candidates,&[ImportDecisionInput{candidate_id:p.candidates[0].candidate_id.clone(),action:"import".into()}]).unwrap();
    let skill=fetch_skills_by_state(&db,"active").unwrap().pop().unwrap();
    let global=base.join("agent");let project=base.join("project");fs::create_dir(&project).unwrap();
    let input=AgentSaveInput{agent_uuid:None,display_name:"__proto__".into(),global_root:global.to_string_lossy().into(),supports_project:true,project_subdir:Some(".qa/skills".into())};
    let agent=agent_save(&db,input.clone()).unwrap();let ops=OperationManager::new();
    for scope in ["Global","Project"] {
        let target=InstallTargetSpec{agent_uuid:agent.agent_uuid.clone(),scope:scope.into(),project_path:(scope=="Project").then(||project.to_string_lossy().into())};
        let plan=install_plan(&db,&InstallPlanRequest{skill_uuids:vec![skill.skill_uuid.clone()],targets:vec![target.clone()]}).unwrap();
        assert_eq!(plan.ready_count,1);
        install_apply(&db,&ops,InstallApplyRequest{skill_uuids:vec![skill.skill_uuid.clone()],targets:vec![target],plan_id:Some(plan.plan_id)},None).unwrap();
    }
    for name in ["constructor","toString","QA Agent"] {
        let renamed=agent_save(&db,AgentSaveInput{agent_uuid:Some(agent.agent_uuid.clone()),display_name:name.into(),..input.clone()}).unwrap();
        assert_eq!(renamed.agent_uuid,agent.agent_uuid);
        let scan=scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(vec![agent.agent_uuid.clone()]),include_projects:true,codex_config_override:Some(base.join("none"))},None).unwrap();
        assert!(scan.observations.iter().any(|o|o.slug==skill.slug));
        let rows=installations_list(&db).unwrap();assert_eq!(rows.len(),2);
        assert!(rows.iter().all(|r|r.agent_uuid==agent.agent_uuid && r.owner_skill_uuid.as_deref()==Some(&skill.skill_uuid)));
    }
    drop(db);let db=Database::open(&root).unwrap();
    assert_eq!(installations_list(&db).unwrap().len(),2);
    assert_eq!(get_skill_by_uuid(&db,&skill.skill_uuid).unwrap().package_hash,skill.package_hash);
    assert_eq!(fs::read_to_string(global.join(&skill.slug).join("resource.txt")).unwrap(),"same resource");
    assert_eq!(fs::read_to_string(project.join(".qa/skills").join(&skill.slug).join("resource.txt")).unwrap(),"same resource");
    let c=db.conn.lock().unwrap();assert_eq!(c.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
    assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}
