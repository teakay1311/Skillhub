from pathlib import Path
import hashlib, json, shutil, sqlite3, struct, subprocess

QA = Path(__file__).parent
FIXTURES = QA / 'legacy-fixtures'
CURRENT, LEGACY = QA / 'repair-current', QA / 'repair-legacy'
commands = []

def run(binary, name, *args, succeeds=True):
    result = subprocess.run([str(binary), *map(str, args)], capture_output=True, text=True)
    (QA / (name + '.log')).write_text(result.stdout + result.stderr)
    commands.append({'name': name, 'args': list(map(str, args)), 'exit': result.returncode})
    (QA / 'legacy-commands.json').write_text(json.dumps(commands, indent=2))
    assert (result.returncode == 0) == succeeds, (name, result.returncode, result.stdout, result.stderr)
    return result

def db(root):
    return sqlite3.connect(f'file:{root}/skill_manager.db?mode=ro', uri=True)

def logical(root):
    with db(root) as conn:
        # Same logical fingerprint as the tool; FTS storage segments are not user rows.
        digest = hashlib.sha256()
        def sized(value):
            digest.update(struct.pack('>Q', len(value)));digest.update(value)
        for name, sql in conn.execute("SELECT name,COALESCE(sql,'') FROM sqlite_master WHERE name NOT GLOB 'sqlite_*' AND name NOT GLOB 'skills_fts_*' ORDER BY type,name"):
            sized(name.encode());sized(sql.encode())
        tables = conn.execute("SELECT name,sql FROM sqlite_master WHERE type='table' AND name NOT GLOB 'sqlite_*' AND name NOT GLOB 'skills_fts_*' ORDER BY name").fetchall()
        for name, sql in tables:
            digest.update(sql.encode());quoted='"'+name.replace('"','""')+'"';columns=len(conn.execute('SELECT * FROM '+quoted+' LIMIT 0').description)
            for row in conn.execute('SELECT * FROM '+quoted+' ORDER BY '+','.join(str(i+1) for i in range(columns))):
                digest.update(b'\xff')
                for value in row:
                    if value is None: raw=b'\0'
                    elif isinstance(value,int):raw=b'\1'+struct.pack('>q',value)
                    elif isinstance(value,float):raw=b'\2'+struct.pack('>d',value)
                    elif isinstance(value,str):raw=b'\3'+value.encode()
                    else:raw=b'\4'+value
                    sized(raw)
        return digest.hexdigest()

def packages(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted((root / 'packages').rglob('*')) if p.is_file()}

def links(root):
    with db(root) as conn:
        return {table: conn.execute(f'SELECT * FROM {table} ORDER BY rowid').fetchall()
                for table in ['groups', 'agents', 'physical_installations', 'agent_consumers']}

def audit(root, name, *args, binary=CURRENT):
    out = QA / (name + '.json')
    run(binary, name, 'audit', '--root', root, '--out', out, *args)
    return json.loads(out.read_text())

# Create old-format single-operation plans with the pinned old executable.
single = []
for kind in ['rename', 'slug']:
    base = FIXTURES / ('single-proof-' + kind)
    root = base / 'library'
    shutil.copytree(FIXTURES / 'stale/library', root)
    if kind == 'rename':
        with sqlite3.connect(root / 'skill_manager.db') as conn:
            conn.execute("UPDATE skills SET slug=(SELECT slug FROM packages WHERE packages.package_hash=skills.package_hash)")
    args = ['--name', 'legacy-a=Approved A'] if kind == 'rename' else []
    plan = audit(root, 'old-plan-single-proof-' + kind, *args, binary=LEGACY)
    before, cas, references = logical(root), packages(root), links(root)
    receipt = base / 'receipt-new.json'
    run(CURRENT, 'apply-old-single-proof-' + kind, 'apply', '--root', root, '--plan', QA / ('old-plan-single-proof-' + kind + '.json'), '--out', receipt)
    run(CURRENT, 'rollback-single-proof-' + kind, 'rollback', '--root', root, '--receipt', receipt)
    assert before == logical(root) and cas == packages(root) and references == links(root)
    single.append({'kind': kind, 'old_plan_version': plan['version'], 'accepted': True, 'rollback_restored_logical_database': True, 'CAS_and_links_unchanged': True})

# This receipt was successfully applied by the old code, with two different UUIDs.
base = FIXTURES / 'legacy'
root, receipt_path = base / 'library', base / 'receipt-old.json'
receipt = json.loads(receipt_path.read_text())
before, cas, references = logical(root), packages(root), links(root)
backup = Path(receipt['backup'])
original = backup.read_bytes()
try:
    backup.write_bytes(b'QA tampered snapshot')
    run(CURRENT, 'legacy-corrupt-snapshot', 'rollback', '--root', root, '--receipt', receipt_path, succeeds=False)
    assert before == logical(root)
finally:
    backup.write_bytes(original)
with sqlite3.connect(root / 'skill_manager.db') as conn:
    conn.execute("UPDATE skills SET revision=revision+1 WHERE skill_uuid='legacy-a'")
newer = logical(root)
run(CURRENT, 'legacy-newer-data', 'rollback', '--root', root, '--receipt', receipt_path, succeeds=False)
assert newer == logical(root)
with sqlite3.connect(root / 'skill_manager.db') as conn:
    conn.execute("UPDATE skills SET revision=revision-1 WHERE skill_uuid='legacy-a'")
assert before == logical(root)
run(CURRENT, 'legacy-rollback-new-tool', 'rollback', '--root', root, '--receipt', receipt_path)
after = audit(root, 'legacy-after-rollback')
expected = (base / 'fingerprint-before.txt').read_text()
assert after['fingerprint'] == expected == receipt['plan']['fingerprint']
assert cas == packages(root) and references == links(root)
run(CURRENT, 'legacy-repeat-rollback', 'rollback', '--root', root, '--receipt', receipt_path)
with db(root) as conn:
    sync_flags = conn.execute('SELECT paused,dirty_pending FROM sync_stores').fetchall()
with sqlite3.connect(receipt['backup']) as conn:
    original_sync_flags = conn.execute('SELECT paused,dirty_pending FROM sync_stores').fetchall()
assert sync_flags == original_sync_flags
legacy_proof = {'receipt_version': receipt['plan']['version'], 'old_operation_order': [c['kind'] for c in receipt['plan']['changes']], 'new_tool_restored_original_fingerprint': True, 'original_fingerprint': expected, 'backup_corruption_rejected_without_DB_change': True, 'newer_data_rejected_without_DB_change': True, 'repeat_rollback_safe': True, 'CAS_and_links_unchanged': True, 'sync_flags_restored': sync_flags}
(QA / 'r2-legacy-receipt-proof.json').write_text(json.dumps(legacy_proof, indent=2))

# Same-UUID old plan must be re-audited, while the database stays unchanged.
base = FIXTURES / 'stale'
root = base / 'library'
before, cas, references = logical(root), packages(root), links(root)
out = base / 'rejected-receipt.json'
run(CURRENT, 'old-combined-plan-rejected', 'apply', '--root', root, '--plan', base / 'plan-old.json', '--out', out, succeeds=False)
assert before == logical(root) and not out.exists() and not out.with_suffix('.before.sqlite').exists()
new_plan = audit(root, 'combined-reaudit', '--name', 'legacy-a=Approved A')
assert [c['kind'] for c in new_plan['changes']][:2] == ['repair_slug', 'rename']
new_receipt = base / 'receipt-current.json'
run(CURRENT, 'combined-reaudit-apply', 'apply', '--root', root, '--plan', QA / 'combined-reaudit.json', '--out', new_receipt)
with db(root) as conn:
    values = conn.execute("SELECT display_name,slug,revision FROM skills WHERE skill_uuid='legacy-a'").fetchone()
    assert values == ('Approved A', 'legacy-a', 5)
    assert conn.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
    assert conn.execute('PRAGMA foreign_key_check').fetchall() == []
assert cas == packages(root) and references == links(root)
run(CURRENT, 'combined-reaudit-rollback', 'rollback', '--root', root, '--receipt', new_receipt)
assert logical(root) == before and packages(root) == cas and links(root) == references
proof = {'old_same_uuid_plan_rejected_before_DB_or_artifact_write': True, 'reaudited_operation_order': [c['kind'] for c in new_plan['changes']], 'revision_3_to_5': True, 'integrity_check': 'ok', 'foreign_key_errors': 0, 'CAS_and_links_unchanged': True, 'rollback_restored_original_logical_database': True, 'single_operation_old_plans': single}
(QA / 'r2-order-and-compatibility.json').write_text(json.dumps(proof, indent=2))
print(json.dumps({'legacy_receipt': legacy_proof, 'old_plan_and_reaudit': proof}, indent=2))
