use skill_manager_lib::{core::{db::Database,ops::OperationManager,models::*},services::{agents::*,scanner::*,installer::*,cloud_restore::build_current_device_profile}};
use std::{fs,path::{Path,PathBuf},os::unix::fs::PermissionsExt};
use serde_json::{json,Value};
struct Fixture{_tmp:tempfile::TempDir,root:PathBuf,db:Database,ops:OperationManager}
impl Fixture {
 fn new(label:&str)->Self{let mut tmp=tempfile::Builder::new().prefix(label).tempdir_in("/private/tmp/skillhub-fixes-r1-r2-20261217").unwrap();tmp.disable_cleanup(true);let root=tmp.path().to_path_buf();let db=Database::open(&root.join("library")).unwrap();{
 let conn=db.conn.lock().unwrap();let mut stmt=conn.prepare("SELECT agent_uuid FROM agents WHERE is_custom=0").unwrap();let ids=stmt.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap();drop(stmt);
 for id in ids{conn.execute("UPDATE agents SET adapter_key=?1,global_root=?2,is_custom=1,ready=1,capabilities_json='{}' WHERE agent_uuid=?3",rusqlite::params![format!("qa-{id}"),root.join("absent").join(&id).to_string_lossy(),id]).unwrap();}}
 Self{_tmp:tmp,root,db,ops:OperationManager::new()}}
 fn agent(&self,name:&str)->(AgentDto,PathBuf){let root=self.root.join(name);fs::create_dir_all(&root).unwrap();let a=agent_save(&self.db,AgentSaveInput{agent_uuid:None,display_name:name.into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();(a,root)}
 fn scan(&self,ids:Vec<String>)->ScanRunResultDto{scan_start(&self.db,&self.ops,ScanStartOptions{agent_uuids:Some(ids),include_projects:false,codex_config_override:Some(self.root.join("absent-config"))},None).unwrap()}
 fn adopt(&self,s:&ScanRunResultDto)->OperationSummaryDto{scan_adopt(&self.db,&self.ops,ScanAdoptRequest{run_uuid:s.run_uuid.clone(),group_uuid:None,items:vec![ScanAdoptItemInput{candidate_id:s.observations[0].candidate_id.clone(),action:"import".into(),allow_sensitive:false}]}).unwrap()}
 fn installs(&self)->Value{serde_json::to_value(installations_list(&self.db).unwrap()).unwrap()}
 fn invariants(&self)->Value{let conn=self.db.conn.lock().unwrap();json!({"integrity":conn.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"foreign_key_violations":conn.prepare("PRAGMA foreign_key_check").unwrap().query_map([],|r|r.get::<_,String>(0)).unwrap().count()})}
}
fn pkg(root:&Path,slug:&str){fs::create_dir_all(root.join(slug)).unwrap();fs::write(root.join(slug).join("SKILL.md"),format!("---\nname: {slug}\ndescription: isolated review\n---\nQA_{slug}\n")).unwrap();}
fn retarget()->Value{let f=Fixture::new("retarget-");let(a,ar)=f.agent("A");let(b,br)=f.agent("B");let(c,cr)=f.agent("C");pkg(&ar,"one");pkg(&cr,"two");let sa=f.scan(vec![a.agent_uuid.clone()]);assert_eq!(f.adopt(&sa).ok_count,1);let sc=f.scan(vec![c.agent_uuid.clone()]);assert_eq!(f.adopt(&sc).ok_count,1);
 let link=br.join("alias");fs::symlink_metadata(&link).err();std::os::unix::fs::symlink(ar.join("one"),&link).unwrap();f.scan(vec![a.agent_uuid.clone(),b.agent_uuid.clone(),c.agent_uuid.clone()]);f.scan(vec![a.agent_uuid.clone()]);let original_key=installations_list(&f.db).unwrap().iter().find(|i|i.agent_uuid==a.agent_uuid).unwrap().physical_key.clone();let original_guard=uninstall_apply(&f.db,&f.ops,vec![UninstallTargetInput{physical_key:original_key,confirm_unmanaged:true}]).unwrap();assert_eq!(original_guard.ok_count,0);let before=f.installs();let key=installations_list(&f.db).unwrap().iter().find(|i|i.agent_uuid==c.agent_uuid).unwrap().physical_key.clone();
 fs::remove_file(&link).unwrap();std::os::unix::fs::symlink(cr.join("two"),&link).unwrap();let linked_before=fs::canonicalize(&link).unwrap();let owner=installations_list(&f.db).unwrap().iter().find(|i|i.agent_uuid==c.agent_uuid).unwrap().owner_skill_uuid.clone().unwrap();let updated=update_conflict_apply(&f.db,&f.ops,UpdateConflictApplyRequest{targets:vec![UpdateConflictTargetInput{physical_key:key,skill_uuid:owner,confirm_unmanaged_overwrite:false}]}).unwrap();let key=installations_list(&f.db).unwrap().iter().find(|i|i.agent_uuid==c.agent_uuid).unwrap().physical_key.clone();let result=uninstall_apply(&f.db,&f.ops,vec![UninstallTargetInput{physical_key:key,confirm_unmanaged:false}]);
 json!({"fixture":f.root,"original_partial_scan_guard":original_guard,"installations_before":before,"live_link_target_before_uninstall":linked_before,"update_after_retarget":updated,"operation":match result{Ok(r)=>serde_json::to_value(r).unwrap(),Err(e)=>json!({"error":e.to_string()})},"target_exists_after":cr.join("two").exists(),"alias_still_symlink":fs::symlink_metadata(&link).unwrap().file_type().is_symlink(),"alias_resolves_after":link.try_exists().unwrap(),"integrity":f.invariants()})}
fn stale_consumer()->Value{let f=Fixture::new("stale-consumer-");let(a,ar)=f.agent("A");let(b,br)=f.agent("B");pkg(&ar,"one");let sa=f.scan(vec![a.agent_uuid.clone()]);assert_eq!(f.adopt(&sa).ok_count,1);let link=br.join("alias");std::os::unix::fs::symlink(ar.join("one"),&link).unwrap();f.scan(vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);let before=f.installs();fs::remove_file(&link).unwrap();let scanned=f.scan(vec![a.agent_uuid,b.agent_uuid.clone()]);let after=f.installs();let profile=build_current_device_profile(&f.db).unwrap();
 json!({"fixture":f.root,"before":before,"scan_after_alias_removed":scanned,"after":after,"removed_agent_uuid":b.agent_uuid,"profile":profile,"alias_exists_after":link.try_exists().unwrap(),"target_exists":ar.join("one").exists(),"integrity":f.invariants()})}
fn lost_warning()->Value{let f=Fixture::new("lost-warning-");let(a,ar)=f.agent("A");let(b,br)=f.agent("B");pkg(&ar,"one");pkg(&br,"two");f.scan(vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);fs::set_permissions(&ar,fs::Permissions::from_mode(0)).unwrap();let bad=f.scan(vec![a.agent_uuid]);let before=scan_cache_requires_rescan(&f.db).unwrap();let bad_flag=f.db.get_meta("needs_rescan").unwrap();let good=f.scan(vec![b.agent_uuid]);let unreadable=fs::read_dir(&ar).is_err();let after=scan_cache_requires_rescan(&f.db).unwrap();let good_flag=f.db.get_meta("needs_rescan").unwrap();let requirements=f.db.get_meta(SCAN_RESCAN_META).unwrap();fs::set_permissions(&ar,fs::Permissions::from_mode(0o700)).unwrap();json!({"fixture":f.root,"failed_scan":bad,"requires_rescan_after_failed_A":before,"flag_after_failed_A":bad_flag,"successful_B":good,"A_still_unreadable_during_B":unreadable,"requires_rescan_after_B":after,"flag_after_B":good_flag,"requirements_after_B":requirements,"integrity":f.invariants()})}
fn permission()->Value{let f=Fixture::new("read-permission-");let(a,ar)=f.agent("A");pkg(&ar,"one");f.scan(vec![a.agent_uuid]);let path=ar.join("one/SKILL.md");fs::set_permissions(&path,fs::Permissions::from_mode(0o044)).unwrap();let read=fs::File::open(&path).is_ok();let cached=scan_last_result(&f.db).unwrap().unwrap();fs::set_permissions(&path,fs::Permissions::from_mode(0o600)).unwrap();json!({"os_can_read":read,"cached":cached,"integrity":f.invariants()})}
fn original_cache_fix()->Value{let f=Fixture::new("original-cache-");let(a,ar)=f.agent("A");let(b,br)=f.agent("B");pkg(&ar,"one");pkg(&br,"two");let old=f.scan(vec![a.agent_uuid.clone()]);let latest=f.scan(vec![a.agent_uuid.clone()]);{let mut c=f.db.conn.lock().unwrap();let tx=c.transaction().unwrap();tx.execute("UPDATE scan_runs SET status='invalidated',counts_json='{}' WHERE run_uuid=?1",[&latest.run_uuid]).unwrap();remember_cache_invalidations(&tx).unwrap();tx.commit().unwrap();}let no_fallback=scan_last_result(&f.db).unwrap().is_none();let cap_after_invalid=scan_cache_requires_rescan(&f.db).unwrap();let sb=f.scan(vec![b.agent_uuid]);let adopted=f.adopt(&sb);let cap_after_b=scan_cache_requires_rescan(&f.db).unwrap();let pending_after_b=f.db.get_meta(SCAN_RESCAN_META).unwrap();f.scan(vec![a.agent_uuid]);let cap_after_a=scan_cache_requires_rescan(&f.db).unwrap();json!({"fixture":f.root,"old_run":old.run_uuid,"invalidated_run":latest.run_uuid,"no_fallback":no_fallback,"cap_after_invalid":cap_after_invalid,"B_import":adopted,"cap_after_B":cap_after_b,"pending_after_B":pending_after_b,"cap_after_A":cap_after_a,"integrity":f.invariants()})}

fn removed_root_consumer()->Value {
 let f=Fixture::new("removed-root-");let(a,ar)=f.agent("A");let(b,br)=f.agent("B");pkg(&ar,"one");let sa=f.scan(vec![a.agent_uuid.clone()]);assert_eq!(f.adopt(&sa).ok_count,1);
 let extra=f.root.join("extra");fs::create_dir(&extra).unwrap();let added=scan_root_add(&f.db,extra.to_str().unwrap(),"Global",Some(&b.agent_uuid)).unwrap().remove(0);
 std::os::unix::fs::symlink(ar.join("one"),br.join("alias")).unwrap();std::os::unix::fs::symlink(ar.join("one"),extra.join("alias")).unwrap();
 f.scan(vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);scan_root_remove(&f.db,&added.root_uuid).unwrap();
 let after_config_remove=f.installs();fs::remove_file(br.join("alias")).unwrap();fs::remove_file(extra.join("alias")).unwrap();
 let scanned=f.scan(vec![b.agent_uuid.clone()]);let rows=f.installs();let profile=build_current_device_profile(&f.db).unwrap();
 let library=skill_manager_lib::services::library::fetch_skills_by_state(&f.db,"active").unwrap();let count=agents_list(&f.db,false).unwrap().into_iter().find(|a|a.agent_uuid==b.agent_uuid).unwrap().installed_count;
 let roots=scan_roots_list(&f.db).unwrap();
 json!({"fixture":f.root,"removed_root_uuid":added.root_uuid,"active_roots":roots,"after_config_remove":after_config_remove,"after_scan":rows,"scan":scanned,"B_count":count,"library":library,"profile":profile,"both_aliases_absent":!br.join("alias").is_symlink()&&!extra.join("alias").is_symlink(),"integrity":f.invariants()})
}
fn unknown_warning()->Value {
 let f=Fixture::new("unknown-warning-");let(a,ar)=f.agent("A");let(b,br)=f.agent("B");pkg(&ar,"one");pkg(&br,"two");f.scan(vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);
 f.db.set_meta("needs_rescan","1").unwrap();
 let before=scan_cache_requires_rescan(&f.db).unwrap();fs::set_permissions(&ar,fs::Permissions::from_mode(0)).unwrap();
 let bad=f.scan(vec![a.agent_uuid.clone()]);let during=f.db.get_meta("needs_rescan").unwrap();let watcher_during=f.db.get_meta("watcher_rescan_pending").unwrap();
 fs::set_permissions(&ar,fs::Permissions::from_mode(0o700)).unwrap();let good=f.scan(vec![a.agent_uuid]);
 json!({"fixture":f.root,"warning_before":before,"failure":bad,"flag_during_failure":during,"watcher_during_failure":watcher_during,"success_A_only":good,"warning_after_A_only":scan_cache_requires_rescan(&f.db).unwrap(),"flag_after_A_only":f.db.get_meta("needs_rescan").unwrap(),"requirements_after":f.db.get_meta(SCAN_RESCAN_META).unwrap(),"integrity":f.invariants()})
}
fn main(){
 let output=json!({"retarget":retarget(),"stale_consumer":stale_consumer(),"lost_warning":lost_warning(),"permission_fixed":permission(),"original_cache_fixed":original_cache_fix(),"removed_root_consumer":removed_root_consumer(),"unknown_warning":unknown_warning()});
 for case in output.as_object().unwrap().values(){assert_eq!(case["integrity"]["integrity"],"ok");assert_eq!(case["integrity"]["foreign_key_violations"],0);}
 
 assert_eq!(output["retarget"]["update_after_retarget"]["ok_count"],0);
 assert_eq!(output["retarget"]["operation"]["ok_count"],0);
 assert_eq!(output["retarget"]["target_exists_after"],true);
 assert_eq!(output["retarget"]["alias_resolves_after"],true);
 assert_eq!(output["stale_consumer"]["after"].as_array().unwrap().len(),1);
 assert_eq!(output["lost_warning"]["requires_rescan_after_B"],true);
 assert_eq!(output["original_cache_fixed"]["B_import"]["ok_count"],1);
 assert_eq!(output["original_cache_fixed"]["cap_after_A"],false);
 assert_eq!(output["removed_root_consumer"]["B_count"],0);
 assert_eq!(output["removed_root_consumer"]["after_scan"].as_array().unwrap().len(),1);
 assert!(output["removed_root_consumer"]["profile"]["records"].as_array().unwrap().iter().all(|r|r["agent_display_name"]!="B"));
 assert_eq!(output["unknown_warning"]["warning_after_A_only"],true);
 let path="/private/tmp/skillhub-fixes-r1-r2-20261217/reproductions.json";fs::write(path,serde_json::to_vec_pretty(&output).unwrap()).unwrap();
 println!("{}",json!({"artifact":path,"F01_update_ok":output["retarget"]["update_after_retarget"]["ok_count"],"F01_uninstall_ok":output["retarget"]["operation"]["ok_count"],"F02_basic_consumers":output["stale_consumer"]["after"].as_array().unwrap().len(),"F03_basic_warning":output["lost_warning"]["requires_rescan_after_B"],"removed_root_B_count":output["removed_root_consumer"]["B_count"],"unknown_warning_after":output["unknown_warning"]["warning_after_A_only"]}));
}
