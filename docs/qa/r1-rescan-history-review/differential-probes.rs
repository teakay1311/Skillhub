
#[test]
fn review_shared_context_fresh_scan_must_not_recreate_permission_pending() {
    use super::scan_cache;
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");
    let hermes=residual_hermes(&db,&root);
    let protected=r1r2_agent(&db,target.parent().unwrap(),"Independent protected source");
    let ops=OperationManager::new();
    let mut pending_counts=Vec::new();
    for round in 1..=2 {
        let scan=r1r2_scan(&db,&ops,&[hermes.clone(),protected.agent_uuid.clone()],&base);
        let obs=scan.observations.iter().find(|o|o.slug=="demo").unwrap();let req=scan_cache::current(&db.conn.lock().unwrap()).unwrap();
        eprintln!("REVIEW_SHARED round={round} ownership={} location_type={} pending={:?}",obs.locations[0].ownership,obs.locations[0].location_type,req.pending);
        pending_counts.push(req.pending.len());
    }
    assert_eq!(pending_counts,vec![0,0],"fresh successful context evidence must not require another rescan");
}
#[test]
fn review_removed_hermes_category_projection_keeps_proven_namespace() {
    use super::{source_policy::ContextIndex,source_registry};
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();r1r2_scan(&db,&ops,&[agent.clone()],&base);
    agent_save(&db,AgentSaveInput{agent_uuid:Some(agent),display_name:"Hermes Agent".into(),global_root:base.join("new-root").to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
    let history={let c=db.conn.lock().unwrap();let roots=authorized_roots(&c,None,true).unwrap();let sources=source_registry::bindings(&c).unwrap();ContextIndex::with_history(&c,&roots,&sources).unwrap().namespace_protected(&target,&sources)};
    let projected=scan_last_result(&db).unwrap().unwrap();let obs=projected.observations.iter().find(|o|o.slug=="demo").unwrap();
    eprintln!("REVIEW_HISTORY historical_protected={history} projection_ownership={} projection_tracked={}",obs.locations[0].ownership,obs.locations[0].tracked);
    assert_eq!(obs.locations[0].ownership=="protected",history,"historical category must have the same namespace in projection and registry");
}

#[test]
fn review_control_personal_only_repeated_scan_clears_pending() {
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");package(&root.join("web/.claude/plugins/demo"),"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();
    for _ in 0..2 {r1r2_scan(&db,&ops,&[agent.clone()],&base);assert!(super::scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());}
    eprintln!("REVIEW_CONTROL personal_only two scans pending=[0,0]");
}
