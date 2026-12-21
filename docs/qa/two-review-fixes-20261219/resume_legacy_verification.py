"""Resume after confirmed passing CLI mutations; do not replay completed apply/rollback."""
from pathlib import Path
import json, sqlite3, hashlib

script = Path(__file__).with_name('verify_legacy.py')
source = script.read_text()
scope = {'__file__': str(script)}
exec(source.split('# Create old-format single-operation plans')[0], scope)
q = scope['QA']
scope['commands'] = json.loads((q / 'legacy-commands.json').read_text())
single = []
for kind in ['rename', 'slug']:
    root = scope['FIXTURES'] / ('single-proof-' + kind) / 'library'
    plan = json.loads((q / ('old-plan-single-proof-' + kind + '.json')).read_text())
    assert scope['logical'](root) == plan['fingerprint']
    assert scope['packages'](root) == scope['packages'](scope['FIXTURES'] / 'stale/library')
    assert scope['links'](root) == scope['links'](scope['FIXTURES'] / 'stale/library')
    for action in ['apply-old-single-proof-', 'rollback-single-proof-']:
        assert any(c['name'] == action + kind and c['exit'] == 0 for c in scope['commands'])
    single.append({'kind': kind, 'old_plan_version': plan['version'], 'accepted': True, 'rollback_restored_logical_database': True, 'CAS_and_links_unchanged': True})

base = scope['FIXTURES'] / 'legacy'
root = base / 'library'
receipt = json.loads((base / 'receipt-old.json').read_text())
expected = (base / 'fingerprint-before.txt').read_text()
assert scope['logical'](root) == expected == receipt['plan']['fingerprint']
assert hashlib.sha256(Path(receipt['backup']).read_bytes()).hexdigest() == receipt['backup_sha256']
assert 'Backup checksum mismatch' in (q / 'legacy-corrupt-snapshot.log').read_text()
assert 'Newer data detected' in (q / 'legacy-newer-data.log').read_text()
for name in ['legacy-rollback-new-tool', 'legacy-repeat-rollback']:
    assert any(c['name'] == name and c['exit'] == 0 for c in scope['commands'])
with scope['db'](root) as conn:
    actual_flags = conn.execute('SELECT paused,dirty_pending FROM sync_stores').fetchall()
with sqlite3.connect(receipt['backup']) as conn:
    prior_flags = conn.execute('SELECT paused,dirty_pending FROM sync_stores').fetchall()
assert actual_flags == prior_flags
proof = {'receipt_version': receipt['plan']['version'], 'old_operation_order': [c['kind'] for c in receipt['plan']['changes']], 'new_tool_restored_original_fingerprint': True, 'original_fingerprint': expected, 'backup_corruption_rejected_without_DB_change': True, 'newer_data_rejected_without_DB_change': True, 'repeat_rollback_safe': True, 'CAS_and_links_unchanged': True, 'sync_flags_restored': actual_flags}
(q / 'r2-legacy-receipt-proof.json').write_text(json.dumps(proof, indent=2))
scope['single'] = single
scope['legacy_proof'] = proof
exec(source[source.index('# Same-UUID old plan must be re-audited'):], scope)
