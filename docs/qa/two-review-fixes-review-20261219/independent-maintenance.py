from pathlib import Path
import hashlib,json,shutil,sqlite3,subprocess
Q=Path(__file__).parent
OLD=Path('/private/tmp/skillhub-two-fixes-implementation-20261219/repair-legacy')
NEW=Path('/private/tmp/skillhub-github-connection-refresh/src-tauri/target/debug/examples/repair_local_data')
SEEDS=Path('/private/tmp/skillhub-two-fixes-implementation-20261219/legacy-fixtures')
commands=[];proof={}
def run(tool,name,*args,ok=True):
 r=subprocess.run([str(tool),*map(str,args)],text=True,capture_output=True)
 (Q/(name+'.log')).write_text(r.stdout+r.stderr)
 commands.append(dict(name=name,command=[str(tool),*map(str,args)],exit=r.returncode))
 assert (r.returncode==0)==ok,(name,r.stderr)
def audit(tool,root,name,*args):
 out=Q/(name+'.json');run(tool,name,'audit','--root',root,'--out',out,*args);return out,json.loads(out.read_text())
def copy(kind,seed):
 root=Q/'maintenance-probes'/kind/'library';shutil.copytree(SEEDS/seed/'library',root);return root
def invariant(root):
 with sqlite3.connect(root/'skill_manager.db') as c:
  rows={t:c.execute('SELECT * FROM '+t+' ORDER BY rowid').fetchall() for t in ['groups','agents','physical_installations','agent_consumers','packages']}
  rows['identity']=c.execute('SELECT skill_uuid,group_uuid,state,package_hash,description_override FROM skills ORDER BY skill_uuid').fetchall()
 files={str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in (root/'packages').rglob('*') if p.is_file()}
 return rows,files
root=copy('legacy-receipt','legacy');before_path,before=audit(OLD,root,'ind-old-audit','--name','legacy-a=Approved A');fixed=invariant(root)
receipt=Q/'ind-old-receipt.json';run(OLD,'ind-old-apply','apply','--root',root,'--plan',before_path,'--out',receipt)
applied_path,applied=audit(NEW,root,'ind-after-old-apply');assert applied['fingerprint']!=before['fingerprint']
backup=Path(json.loads(receipt.read_text())['backup']);original=backup.read_bytes()
backup.write_bytes(b'corrupt QA snapshot')
try:run(NEW,'ind-corrupt-rollback','rollback','--root',root,'--receipt',receipt,ok=False)
finally:backup.write_bytes(original)
assert audit(NEW,root,'ind-corrupt-no-change')[1]['fingerprint']==applied['fingerprint']
with sqlite3.connect(root/'skill_manager.db') as c:c.execute("UPDATE skills SET revision=revision+1 WHERE skill_uuid='legacy-a'")
newer=audit(NEW,root,'ind-newer-before')[1]['fingerprint'];run(NEW,'ind-newer-rollback','rollback','--root',root,'--receipt',receipt,ok=False)
assert audit(NEW,root,'ind-newer-after')[1]['fingerprint']==newer
with sqlite3.connect(root/'skill_manager.db') as c:c.execute("UPDATE skills SET revision=revision-1 WHERE skill_uuid='legacy-a'")
run(NEW,'ind-legacy-rollback','rollback','--root',root,'--receipt',receipt)
assert audit(NEW,root,'ind-legacy-restored')[1]['fingerprint']==before['fingerprint'];assert invariant(root)==fixed
proof['old_binary_receipt_compatible']=True;proof['bad_snapshot_and_newer_data_rejected_without_mutation']=True
root=copy('combined','stale');p,old=audit(OLD,root,'ind-old-combined','--name','legacy-a=Approved A');fixed=invariant(root)
out=Q/'ind-rejected-receipt.json';run(NEW,'ind-reject-old-combined','apply','--root',root,'--plan',p,'--out',out,ok=False)
assert not out.exists() and not out.with_suffix('.before.sqlite').exists()
p,new=audit(NEW,root,'ind-new-combined','--name','legacy-a=Approved A');assert new['fingerprint']==old['fingerprint'];assert [c['kind'] for c in new['changes']][:2]==['repair_slug','rename']
out=Q/'ind-combined-receipt.json';run(NEW,'ind-combined-apply','apply','--root',root,'--plan',p,'--out',out)
with sqlite3.connect(root/'skill_manager.db') as c:
 assert c.execute("SELECT display_name,slug,revision FROM skills WHERE skill_uuid='legacy-a'").fetchone()==('Approved A','legacy-a',5)
 assert c.execute('PRAGMA integrity_check').fetchall()==[('ok',)] and c.execute('PRAGMA foreign_key_check').fetchall()==[]
assert invariant(root)==fixed
run(NEW,'ind-combined-rollback','rollback','--root',root,'--receipt',out)
assert audit(NEW,root,'ind-combined-restored')[1]['fingerprint']==old['fingerprint'];assert invariant(root)==fixed
proof['combined_revision_3_to_5_rollback_exact']=True;proof['old_combined_plan_rejected_before_write']=True;proof['CAS_package_identity_and_links_preserved']=True
proof['binary_sha256']={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in [OLD,NEW]}
(Q/'independent-maintenance-commands.json').write_text(json.dumps(commands,indent=2));(Q/'independent-maintenance-proof.json').write_text(json.dumps(proof,indent=2));print(json.dumps(proof,indent=2))
