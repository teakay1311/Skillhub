from pathlib import Path
import json
p=Path('/private/tmp/skillhub-r1-two-implementation-20261218');checks=[]
def norm(v):
 if isinstance(v,dict):return {k:norm(x) for k,x in v.items() if k not in ['candidate_id','last_outcome_run_uuid']}
 if isinstance(v,list):return [norm(x) for x in v]
 if isinstance(v,str):
  try:return norm(json.loads(v))
  except (ValueError,TypeError):return v
 return v
def meta(snapshot):return {k:v for k,v in json.loads(snapshot[4])}
def normalized_meta(snapshot):return norm({k:v for k,v in meta(snapshot).items() if k!='last_scan_at'})
def key(x):return json.dumps(x,sort_keys=True)
for f in sorted((p/'snapshots').glob('*.json')):
 x=json.loads(f.read_text());n=f.name
 if n.startswith('r1-final-evidence-'):
  assert x['before']==x['after'] and x['untracked'] and not x['readable'] and not x['writable'];assert x['protected']==(x['mode'] not in ['valid','registry_missing','policy_empty'])
 elif n=='r1-final-history-counts.json':
  assert x['zero_writes'] and (x['skills'],x['categories'],x['completed_runs'])==(12,2,8);assert x['fast']=={'calls':1,'missing':0,'walks':0,'rows':0}
  assert all(c['calls']==1 and c['missing']==2 and c['walks']==1 and 1<=c['rows']<=8 for c in x['phases'])
 elif n=='r1-final-retired-evidence.json':
  assert x['cached_old_protection_not_reintroduced'] and x['no_grant_inferred'] and x['projection_zero_writes'] and x['old_run']!=x['fresh_run'];assert all(r[4]=='unmanaged' for r in json.loads(x['snapshot'][2]))
 elif n=='r1-final-persisted-pending.json':
  both={key(x['fake']),key(x['real'])};real={key(x['real'])}
  expectations={'before':both,'after_open':both,'after_startup_and_reader':both,'after_unrelated':both,'after_cancel':both,'after_fake_success':real,'after_real_success':set(),'after_new_epoch':set(),'final':set()}
  for phase,wanted in expectations.items():
   m=meta(x[phase]);r=json.loads(m['scan_rescan_requirements_v1']);assert {key(v) for v in r['pending']}==wanted,(phase,r['pending'],wanted)
   if phase=='final':assert m['needs_rescan']=='0' and m.get('watcher_rescan_pending')!='1'
   else:assert m['needs_rescan']=='1' and m['watcher_rescan_pending']=='1'
  assert x['before'][:4]==x['after_open'][:4]
  assert all(x[k] for k in ['reader_zero_writes','startup_idempotent','cancel_keeps_pending','watcher_fence_verified','source_bytes_inode_unchanged'])
 elif n.startswith('residual-sync-'):
  waiting=not x['mode'].startswith('orphan_');s=x['state'];r=x['resumed'];b=x['before'];assert s[0]==('waiting_icloud' if waiting else 'up_to_date') and (s[1] is None)==waiting;assert s[2]==r[2]==b[0] and s[4]==r[3]==b[1] and s[3] and r[0]=='up_to_date' and r[1] and x['revision_count']==2 and x['reads_parses_zip']==[4,2,0] and x['orphan_reader_calls_during_internal']==0
 elif n.startswith('residual-'):
  assert x['before']==x['failed'] and x['bytes_unchanged'] and not x['pending_after_success'];assert x['after_success'][:4]==x['after_repeat'][:4];assert normalized_meta(x['after_success'])==normalized_meta(x['after_repeat'])
 elif n.startswith('r1-'):
  if 'before' in x:assert x['before']==x['after_failed_transaction'] and x['agent_bytes_unchanged'] and x['agent_inode_before']==x['agent_inode_after']
  else:assert x['after_success'][:4]==x['after_repeat'][:4] and x['pending_empty'];assert normalized_meta(x['after_success'])==normalized_meta(x['after_repeat'])
 elif n.startswith('r2-'):
  a=x['waiting'];b=x['resumed'];assert a['state']=='waiting_icloud' and a['uploaded_at'] is None and a['local_commit'];assert a['revision']==a['original_revision']==b['revision'];assert b['state']=='up_to_date' and b['uploaded_at'] and x['zip_downloads']==0
 else:raise AssertionError(n)
 checks.append({'file':n,'verified':True})
assert len(checks)==45,len(checks)
(p/'snapshot-verification.json').write_text(json.dumps({'total':len(checks),'new_r1_snapshots':15,'existing_regression_snapshots':30,'checks':checks},indent=2)+'\n');print('Verified 45 snapshots, including persisted pending timeline and all rollback invariants')
