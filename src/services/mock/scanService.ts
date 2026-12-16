import type {
  AppState,
  InstallRecord,
  InstallScope,
  MarketplaceSkill,
  ObservedLocation,
  ObservedSkill,
  PlanRow,
  ScanStateCode,
  SkillItem,
} from '../../types/models';
import { createScanSeed } from '../../data/fixtures';
import { clone, cloudPath, generateUUID, norm, scanPath } from '../validation';
import { getSkill, syncInstallStatus } from './libraryService';
import { mpIdentity } from './marketplaceService';

export const SCAN_READY = 'Sẵn sàng';
export const SCAN_SAME = 'Đã có cùng nội dung';
export const SCAN_SHARED = 'Dùng chung vị trí';
export const SCAN_CONFLICT = 'Khác nội dung — cần xử lý';

export const SCAN_LABELS: Record<ScanStateCode, string> = {
  new: 'Chưa quản lý',
  matched: 'Đã liên kết',
  conflict: 'Khác nội dung',
  readonly: 'Chỉ đọc',
  invalid: 'Không hợp lệ',
  sensitive: 'Cần xem xét',
  missing: 'Không còn thấy',
  unknown: 'Chưa xác minh',
};

export function scanSlug(v: { md?: string; n?: string } | null | undefined): string {
  return norm(
    v?.md?.match(/^name:\s*([^\r\n]+)/m)?.[1] || v?.n?.replaceAll(' ', '-') || '',
  ).replace(/^['"]|['"]$/g, '');
}

export function scanContent(v: {
  md?: string;
  files?: string[];
  fixtureResources?: unknown;
}): string {
  return JSON.stringify([
    v.md || '',
    (v.files || ['SKILL.md']).slice().sort(),
    v.fixtureResources || null,
  ]);
}

export function scanMatch(
  s: AppState,
  o: ObservedSkill,
): { same: SkillItem | undefined; other: SkillItem | undefined } {
  if (s.productionMode && o.matchedSkillUuid) {
    const item = s.items.find((v) => v.uuid === o.matchedSkillUuid);
    return o.backendStateCode === 'matched'
      ? { same: item, other: undefined }
      : { same: undefined, other: item };
  }
  const same = s.items.find(
    (v) => scanSlug(v) === scanSlug(o) && scanContent(v) === scanContent(o),
  );
  const other = s.items.find(
    (v) =>
      scanSlug(v) === scanSlug(o) ||
      Boolean(o.source && v.source && mpIdentity(v, o.source)),
  );
  return { same, other };
}

export function scanState(s: AppState, o: ObservedSkill): ScanStateCode {
  if (s.productionMode && o.backendStateCode) return o.backendStateCode;
  if (o.locations.every((l) => l.state === 'missing')) return 'missing';
  if (o.locations.every((l) => l.state !== 'present')) return 'unknown';
  if (o.invalid) return 'invalid';
  if (o.sensitive) return 'sensitive';
  if (o.locations.every((l) => l.type !== 'personal')) return 'readonly';
  const { same, other } = scanMatch(s, o);
  return same ? 'matched' : other ? 'conflict' : 'new';
}

export function scanTracked(s: AppState, l: ObservedLocation): boolean {
  if (s.productionMode) {
    return l.tracked !== false;
  }
  return (
    l.scope !== 'Project' ||
    s.scan.roots.some(
      (r) =>
        r.scope === 'Project' &&
        scanPath(r.path) === scanPath(l.project) &&
        l.agents.includes(r.agent),
    )
  );
}

export function scanInScope(
  s: AppState,
  l: ObservedLocation,
  agents: string[],
  projects: boolean,
): boolean {
  return (
    l.agents.some((a) => agents.includes(a)) &&
    (l.scope !== 'Project' || (projects && scanTracked(s, l)))
  );
}

export function scanLatest(s: AppState): ObservedSkill[] {
  const keys = s.scan.latestPaths;
  return s.scan.observed
    .map((o) => ({
      ...o,
      locations: o.locations.filter(
        (l) => (!keys || keys.includes(scanPath(l.path))) && scanTracked(s, l),
      ),
    }))
    .filter((o) => o.locations.length > 0);
}

export function scanDest(
  s: AppState,
  v: SkillItem | undefined,
  agent: string,
  scope: InstallScope,
  project: string,
): string {
  const a = s.agents.find((x) => x.n === agent);
  const slug = scanSlug(v);
  const projectSubdir: Record<string, string> = {
    'Claude Code': '.claude/skills',
    Codex: '.agents/skills',
    OpenCode: '.opencode/skills',
    'Gemini CLI': '.gemini/skills',
  };
  const prefix =
    scope === 'Global' ? a?.path : project + '/' + (projectSubdir[agent] || '.agents/skills');
  return String(prefix || '').replace(/\/+$/, '') + '/' + slug;
}

export function scanRecordPath(s: AppState, r: InstallRecord): string {
  const v = getSkill(s, r.id);
  return scanPath(r.physical || (v ? scanDest(s, v, r.agent, r.scope, r.project || '') : ''));
}

export function scanOccupants(s: AppState, path: string): InstallRecord[] {
  const target = scanPath(path);
  return s.inst.filter((r) => scanRecordPath(s, r) === target);
}

export function scanRecord(
  s: AppState,
  o: ObservedSkill,
  v: SkillItem,
  allowUntracked = false,
): void {
  for (const l of o.locations.filter(
    (loc) =>
      loc.state === 'present' &&
      loc.type === 'personal' &&
      (allowUntracked || scanTracked(s, loc)),
  )) {
    const path = scanPath(l.path);
    s.inst = s.inst.filter((r) => !(scanRecordPath(s, r) === path && r.id !== v.id));
    for (const agent of l.agents) {
      const matches = s.inst.filter(
        (r) =>
          r.id === v.id &&
          r.agent === agent &&
          r.scope === l.scope &&
          scanPath(r.project) === scanPath(l.project) &&
          (!r.physical || scanPath(r.physical) === path),
      );
      let r = matches[0];
      if (!r) {
        r = {
          id: v.id,
          agent,
          scope: l.scope,
          project: l.project,
          name: v.n,
          desc: v.d,
          status: 'ok',
        };
        s.inst.push(r);
      }
      s.inst = s.inst.filter((x) => !matches.slice(1).includes(x));
      Object.assign(r, {
        observed: true,
        physical: l.path,
        observedKey: o.key,
        observationState: scanTracked(s, l) ? 'present' : 'untracked',
        status: scanContent(v) === scanContent(o) ? 'ok' : 'conflict',
      });
    }
  }
  syncInstallStatus(s);
}

export function scanReconcile(s: AppState): void {
  for (const o of s.scan.observed) {
    const { same } = scanMatch(s, o);
    if (scanState(s, o) === 'matched' && same) {
      for (const l of o.locations) {
        const owner = scanOccupants(s, l.path)
          .map((r) => getSkill(s, r.id))
          .find(
            (v): v is SkillItem =>
              Boolean(v) &&
              s.items.includes(v!) &&
              scanSlug(v) === scanSlug(o) &&
              scanContent(v!) === scanContent(o),
          );
        scanRecord(s, { ...o, locations: [l] }, owner || same);
      }
    }
    for (const r of s.inst.filter((rec) => rec.observedKey === o.key)) {
      const l = o.locations.find((loc) => scanPath(loc.path) === scanPath(r.physical));
      if (l && !scanTracked(s, l)) {
        r.observationState = 'untracked';
        continue;
      }
      if (l?.state === 'missing' && scanTracked(s, l)) {
        s.inst = s.inst.filter((x) => x !== r);
      } else if (l?.state === 'present' && getSkill(s, r.id)) {
        r.status = scanContent(getSkill(s, r.id)!) === scanContent(o) ? 'ok' : 'conflict';
        r.observationState = scanTracked(s, l) ? 'present' : 'untracked';
      } else if (l) {
        r.observationState = scanTracked(s, l) ? 'unknown' : 'untracked';
      }
    }
  }
  syncInstallStatus(s);
}

export function scanLoad(
  s: AppState,
  mode = 'normal',
  agents = s.agents.filter((a) => a.found).map((a) => a.n),
  projects = true,
): void {
  if (!s.scan.fixture) s.scan.fixture = createScanSeed(s.mp.catalog);
  const fresh = mode === 'empty' ? [] : clone(s.scan.fixture);
  const latest: string[] = [];
  const inScope = (l: ObservedLocation) => scanInScope(s, l, agents, projects);
  const byPath = new Map<string, { o: ObservedSkill; l: ObservedLocation }>(
    fresh.flatMap((o) => o.locations.filter(inScope).map((l) => [scanPath(l.path), { o, l }])),
  );

  for (const o of s.scan.observed) {
    for (const l of o.locations) {
      if (!scanTracked(s, l)) {
        l.tracked = false;
        continue;
      }
      if (!inScope(l)) continue;
      l.tracked = true;
      const hit = byPath.get(scanPath(l.path));
      if (!hit) {
        l.state = mode === 'permission' ? 'unknown' : 'missing';
        latest.push(scanPath(l.path));
      }
    }
  }

  for (const [path, { o, l }] of byPath) {
    latest.push(path);
    let prev = s.scan.observed.find(
      (x) => x.key === o.key && scanContent(x) === scanContent(o),
    );
    if (!prev) {
      const old = s.scan.observed.find((x) => x.key === o.key);
      prev = {
        ...clone(o),
        key: old ? o.key + '-' + generateUUID() : o.key,
        locations: [],
      };
      s.scan.observed.push(prev);
    }
    for (const other of s.scan.observed) {
      if (other !== prev) {
        other.locations = other.locations.filter((x) => scanPath(x.path) !== path);
      }
    }
    const existing = prev.locations.find((x) => scanPath(x.path) === path);
    if (existing) Object.assign(existing, clone(l), { tracked: true });
    else prev.locations.push({ ...clone(l), tracked: true });
    for (const r of s.inst.filter((x) => x.physical && scanPath(x.physical) === path)) {
      r.observedKey = prev.key;
    }
  }

  s.scan.observed = s.scan.observed.filter((o) => o.locations.length > 0);
  s.scan.latestPaths = [...new Set(latest)];
  s.scan.scope = { agents: [...agents], projects };
  s.scan.last = 'Vừa quét (mẫu)';
  s.scan.first = false;
  s.scan.errors =
    mode === 'permission'
      ? [{ path: '~/Projects/private/.agents/skills', reason: 'Không có quyền truy cập' }]
      : [];
  scanReconcile(s);
}

export function scanImport(s: AppState, o: ObservedSkill, force = false): boolean {
  const st = scanState(s, o);
  if (st !== 'new' && !(force && st === 'conflict')) return false;
  const v: SkillItem = {
    id: s.nextId++,
    n: o.n + (force ? ' (bản trên máy)' : ''),
    d: o.d,
    g: 'Chưa phân nhóm',
    a: [],
    status: 'ok',
    md: o.md,
    files: clone(o.files),
  };
  if (o.source && !force) v.source = clone(o.source);
  if (o.fixtureResources) v.fixtureResources = clone(o.fixtureResources);
  s.items.push(v);
  scanRecord(s, o, v);
  return true;
}

export function scanAt(
  s: AppState,
  v: SkillItem | undefined,
  agent: string,
  scope: InstallScope,
  project: string,
): { o: ObservedSkill; l: ObservedLocation } | null {
  if (!v) return null;
  const path = scanPath(scanDest(s, v, agent, scope, project));
  const observed = s.scan.observed.flatMap((o) => o.locations.map((l) => ({ o, l })));
  const fixture = (s.scan.fixture || createScanSeed(s.mp.catalog)).flatMap((o) =>
    o.locations.map((l) => ({ o, l })),
  );
  const known = new Set(observed.map((x) => scanPath(x.l.path)));
  const all = [...observed, ...fixture.filter((x) => !known.has(scanPath(x.l.path)))];
  return (
    all.find(({ l }) => scanPath(l.path) === path) ||
    all.find(
      ({ o, l }) =>
        l.state !== 'missing' &&
        scanSlug(o) === scanSlug(v) &&
        l.agents.includes(agent) &&
        l.scope === scope &&
        scanPath(l.project) === scanPath(project),
    ) ||
    null
  );
}

export function scanBlock(
  s: AppState,
  v: SkillItem | undefined,
  agent: string,
  scope: InstallScope,
  project: string,
): string {
  if (
    !v ||
    !s.agents.some((a) => a.n === agent && a.found) ||
    !['Global', 'Project'].includes(scope) ||
    (scope === 'Project' && !cloudPath(project))
  ) {
    return 'Vị trí / Agent không hợp lệ';
  }
  const path = scanPath(scanDest(s, v, agent, scope, project));
  const hit = scanAt(s, v, agent, scope, project);
  const rs = scanOccupants(s, path);

  if (
    (scope === 'Global' && !cloudPath(s.agents.find((a) => a.n === agent)?.path)) ||
    !cloudPath(path) ||
    !scanSlug(v) ||
    /[\/\\]/.test(scanSlug(v)) ||
    ['.', '..'].includes(scanSlug(v))
  ) {
    return 'Vị trí / Agent không hợp lệ';
  }
  if (rs.some((r) => r.observationState === 'unknown' || r.observationState === 'untracked')) {
    return 'Chưa xác minh vị trí';
  }
  if (
    new Set(rs.map((r) => r.id)).size > 1 ||
    rs.some(
      (r) =>
        r.id !== v.id &&
        (!getSkill(s, r.id) ||
          r.status !== 'ok' ||
          scanContent(getSkill(s, r.id)!) !== scanContent(v)),
    )
  ) {
    return SCAN_CONFLICT;
  }
  if (hit && hit.l.state !== 'missing') {
    const { o, l } = hit;
    if (!scanTracked(s, l) || l.state !== 'present') return 'Chưa xác minh vị trí';
    if (l.type !== 'personal' || o.invalid || o.sensitive) {
      return 'Vị trí được bảo vệ / cần xem xét';
    }
    return scanContent(v) === scanContent(o) ? SCAN_SAME : SCAN_CONFLICT;
  }
  if (rs.length) {
    if (hit?.l.state === 'missing') return 'Chưa xác minh vị trí';
    return rs.every(
      (r) => r.status === 'ok' && getSkill(s, r.id) && scanContent(getSkill(s, r.id)!) === scanContent(v),
    )
      ? SCAN_SAME
      : 'Cần xử lý bản cài hiện tại';
  }
  return '';
}

export function scanClassify(rows: PlanRow[]): PlanRow[] {
  const byPath = new Map<string, PlanRow[]>();
  for (const r of rows) {
    if (r.reason !== SCAN_READY) continue;
    const p = scanPath(r.path);
    if (!byPath.has(p)) byPath.set(p, []);
    byPath.get(p)!.push(r);
  }
  for (const list of byPath.values()) {
    if (new Set(list.map((r) => scanContent(r.v || {}))).size > 1) {
      for (const r of list) r.reason = SCAN_CONFLICT + ' (cùng đích trong lượt cài)';
    } else {
      for (const r of list.slice(1)) {
        r.reason = r.id === list[0].id ? SCAN_SHARED : SCAN_SAME;
      }
    }
  }
  return rows;
}

export function scanPlan(
  s: AppState,
  ids: number[],
  targets: string[],
  scope: InstallScope,
  project: string,
): PlanRow[] {
  const rows: PlanRow[] = [...new Set(ids)].flatMap((id) =>
    [...new Set(targets)].map((agent) => {
      const v = getSkill(s, id);
      const path = scanDest(s, v, agent, scope, project);
      return {
        id,
        v,
        agent,
        scope,
        project,
        path,
        reason: scanBlock(s, v, agent, scope, project) || SCAN_READY,
      };
    }),
  );
  return scanClassify(rows);
}

export function scanRememberInstall(
  s: AppState,
  v: SkillItem,
  agent: string,
  scope: InstallScope,
  project: string,
): void {
  const path = scanPath(scanDest(s, v, agent, scope, project));
  if (!s.scan.fixture) s.scan.fixture = createScanSeed(s.mp.catalog);
  let o = s.scan.observed.find(
    (x) => scanSlug(x) === scanSlug(v) && scanContent(x) === scanContent(v),
  );
  if (!o) {
    o = {
      key: 'installed-' + generateUUID(),
      n: v.n,
      d: v.d,
      md: v.md,
      files: clone(v.files || ['SKILL.md']),
      locations: [],
    };
    if (v.fixtureResources) o.fixtureResources = clone(v.fixtureResources);
    s.scan.observed.push(o);
  }
  const owners = scanOccupants(s, path);
  let l = o.locations.find((x) => scanPath(x.path) === path);
  if (!l) {
    l = { path, agents: [], scope, project, type: 'personal', state: 'present' };
    o.locations.push(l);
  }
  l.state = 'present';
  l.agents = [
    ...new Set([
      ...l.agents,
      ...owners.filter((r) => r.id === v.id).map((r) => r.agent),
      agent,
    ]),
  ];

  for (const other of s.scan.observed) {
    if (other !== o) {
      other.locations = other.locations.filter((x) => scanPath(x.path) !== path);
    }
  }
  s.scan.observed = s.scan.observed.filter((x) => x.locations.length > 0);

  for (const f of s.scan.fixture) {
    f.locations = f.locations.filter((x) => scanPath(x.path) !== path);
  }
  s.scan.fixture = s.scan.fixture.filter((f) => f.locations.length > 0);
  s.scan.fixture.push({ ...clone(o), locations: [clone(l)] });
  scanRecord(s, { ...o, locations: [l] }, v, true);
}

export function scanCommitInstall(s: AppState, r: PlanRow): string {
  const v = getSkill(s, r.id);
  const { agent, scope, project } = r;
  if (!v) return 'Không còn Skill';
  const block = scanBlock(s, v, agent, scope, project);
  if (block) {
    if (block === SCAN_SAME) {
      const path = scanPath(scanDest(s, v, agent, scope, project));
      const owners = scanOccupants(s, path);
      const hit = scanAt(s, v, agent, scope, project);
      if (
        owners.length &&
        owners.every((x) => x.id === v.id) &&
        !owners.some(
          (x) =>
            x.agent === agent &&
            x.scope === scope &&
            scanPath(x.project) === scanPath(project),
        ) &&
        (!hit || scanPath(hit.l.path) === path)
      ) {
        scanRememberInstall(s, v, agent, scope, project);
        return 'Đã liên kết vị trí dùng chung';
      }
    }
    return block;
  }
  if (r.reason !== SCAN_READY) return r.reason;
  scanRememberInstall(s, v, agent, scope, project);
  return 'Đã cài mẫu';
}

export function scanExternalMP(s: AppState, p: MarketplaceSkill): ObservedSkill | undefined {
  return s.scan.observed.find(
    (o) =>
      (s.productionMode && p.packageHash
        ? o.packageHash === p.packageHash
        : scanSlug(o) === scanSlug(p)) && o.locations.some((l) => l.state === 'present'),
  );
}

export function canSafelyReplaceInstall(
  s: AppState,
  v: SkillItem | undefined,
  rs: InstallRecord[],
  hit: { o: ObservedSkill; l: ObservedLocation } | null,
  path: string,
): boolean {
  return Boolean(
    v &&
      rs.length &&
      rs.every((x) => x.id === v.id) &&
      rs.some((x) => x.status !== 'ok') &&
      rs.every((x) => !['unknown', 'untracked'].includes(x.observationState || '')) &&
      (!hit ||
        (scanPath(hit.l.path) === scanPath(path) &&
          hit.l.state === 'present' &&
          scanTracked(s, hit.l) &&
          hit.l.type === 'personal' &&
          !hit.o.invalid &&
          !hit.o.sensitive)),
  );
}
