from pathlib import Path
import json, shutil, hashlib

qa = Path(__file__).parent
scope = {'__file__': str(qa / 'verify_legacy.py')}
exec((qa / 'verify_legacy.py').read_text().split('# Create old-format single-operation plans')[0], scope)
scope['commands'] = json.loads((qa / 'legacy-commands.json').read_text())
current = Path('/private/tmp/skillhub-github-connection-refresh/src-tauri/target/debug/examples/repair_local_data')
run, logical, packages, links = (scope[name] for name in ['run', 'logical', 'packages', 'links'])
proof = {}

root = qa / 'legacy-fixtures/stale/library'
before, cas, references = logical(root), packages(root), links(root)
plan_path, receipt = qa / 'final-binary-plan.json', qa / 'final-binary-receipt.json'
run(current, 'final-binary-audit', 'audit', '--root', root, '--out', plan_path, '--name', 'legacy-a=Approved A')
plan = json.loads(plan_path.read_text());assert [c['kind'] for c in plan['changes']][:2] == ['repair_slug', 'rename']
run(current, 'final-binary-apply', 'apply', '--root', root, '--plan', plan_path, '--out', receipt)
with scope['db'](root) as conn:
    assert conn.execute("SELECT revision FROM skills WHERE skill_uuid='legacy-a'").fetchone()[0] == 5
run(current, 'final-binary-rollback', 'rollback', '--root', root, '--receipt', receipt)
assert logical(root) == before and packages(root) == cas and links(root) == references
proof['combined_apply_revision_3_to_5_and_rollback'] = True

root = qa / 'legacy-fixtures/legacy/library'
before, cas, references = logical(root), packages(root), links(root)
receipt = qa / 'final-legacy-receipt.json'
run(scope['LEGACY'], 'final-old-code-apply', 'apply', '--root', root, '--plan', root.parent / 'plan-old.json', '--out', receipt)
run(current, 'final-new-code-old-receipt-rollback', 'rollback', '--root', root, '--receipt', receipt)
assert logical(root) == before and packages(root) == cas and links(root) == references
proof['receipt_applied_by_old_binary_rolled_back_by_final_binary'] = True
proof['final_maintenance_sha256'] = hashlib.sha256(current.read_bytes()).hexdigest()
proof['earlier_pinned_maintenance_sha256'] = hashlib.sha256((qa / 'repair-current').read_bytes()).hexdigest()
proof['production_example_prefix_sha256'] = hashlib.sha256(Path('/private/tmp/skillhub-github-connection-refresh/src-tauri/examples/repair_local_data.rs').read_text().split('#[cfg(test)]\nmod tests')[0].encode()).hexdigest()
(qa / 'final-binary-validation.json').write_text(json.dumps(proof, indent=2))
print(json.dumps(proof, indent=2))
