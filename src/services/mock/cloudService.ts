import {canInstallAgent} from '../agentCapabilities';
import type {
  AppState,
  CloudDevice,
  CloudDeviceRecord,
  CloudMetaSnapshot,
  CloudProjectMapEntry,
  ModalDraft,
  PlanRow,
  SkillItem,
} from '../../types/models';
import { clone, cloudPath, generateUUID, scanPath } from '../validation';
import { getSkill, syncInstallStatus } from './libraryService';
import {
  SCAN_READY,
  SCAN_SAME,
  scanBlock,
  scanClassify,
  scanDest,
  scanOccupants,
} from './scanService';

export interface CloudPlanRow {
  key: string;
  b: SkillItem | null;
  l: SkillItem | null;
  r: SkillItem | null;
  lp: unknown;
  rp: unknown;
  bp: unknown;
  result?: SkillItem | null;
  signature?: string;
  choice?: 'keep' | 'local' | 'remote';
}

export function cloudKey(v: SkillItem): string {
  if (!v.cloudKey) v.cloudKey = 'skill:' + generateUUID();
  return v.cloudKey;
}

export function cloudCanonical(v: unknown): unknown {
  if (v === null || typeof v !== 'object') return v;
  if (Array.isArray(v)) return v.map(cloudCanonical);
  const obj = v as Record<string, unknown>;
  return Object.fromEntries(
    Object.keys(obj)
      .sort()
      .map((k) => [k, cloudCanonical(obj[k])]),
  );
}

export function cloudPayload(v: SkillItem | null | undefined): Record<string, unknown> | null {
  if (!v) return null;
  const keys: Array<keyof SkillItem> = ['n', 'd', 'g', 'md', 'source', 'files'];
  return cloudCanonical(
    Object.fromEntries(
      keys.filter((k) => v[k] !== undefined).map((k) => [k, clone(v[k])]),
    ),
  ) as Record<string, unknown>;
}

export function cloudEqual(a: unknown, b: unknown): boolean {
  return JSON.stringify(cloudCanonical(a ?? null)) === JSON.stringify(cloudCanonical(b ?? null));
}

export function cloudMatchInitial(s: AppState): void {
  for (const r of s.cloud.remote?.items || []) {
    if ([...s.items, ...s.trash].some((x) => x.cloudKey === r.cloudKey)) continue;
    const same = s.items.find(
      (x) => !x.cloudKey && cloudEqual(cloudPayload(x), cloudPayload(r)),
    );
    if (same) same.cloudKey = r.cloudKey;
  }
  for (const v of [...s.items, ...s.trash]) cloudKey(v);
}

export function cloudPlan(s: AppState): { rows: CloudPlanRow[]; conflicts: CloudPlanRow[] } {
  const c = s.cloud;
  cloudMatchInitial(s);
  const base = new Map(c.baseItems.map((v) => [v.cloudKey!, v]));
  const local = new Map(s.items.map((v) => [cloudKey(v), v]));
  const remote = new Map((c.remote?.items || []).map((v) => [v.cloudKey!, v]));
  const rows: CloudPlanRow[] = [];
  const conflicts: CloudPlanRow[] = [];

  for (const key of new Set([...base.keys(), ...local.keys(), ...remote.keys()])) {
    const b = base.get(key) || null;
    const l = local.get(key) || null;
    const r = remote.get(key) || null;
    const lp = cloudPayload(l);
    const rp = cloudPayload(r);
    const bp = cloudPayload(b);
    const lc = !cloudEqual(lp, bp);
    const rc = !cloudEqual(rp, bp);
    const row: CloudPlanRow = { key, b, l, r, lp, rp, bp };
    if (cloudEqual(lp, rp)) {
      row.result = l || r;
    } else if (!lc) {
      row.result = r;
    } else if (!rc) {
      row.result = l;
    } else {
      const signature = JSON.stringify([key, bp, lp, rp]);
      row.signature = signature;
      const dec = c.decisions.find((x) => x.signature === signature);
      if (dec) row.choice = dec.choice;
      else conflicts.push(row);
    }
    rows.push(row);
  }
  return { rows, conflicts };
}

export function cloudConflictDraft(
  row: CloudPlanRow,
  compare = false,
): { key: string; signature?: string; choice: 'keep' | 'local' | 'remote'; compare: boolean } {
  return { key: row.key, signature: row.signature, choice: 'keep', compare };
}

export function cloudSetMerge(base: string[], local: string[], remote: string[]): string[] {
  const b = new Set(base);
  const l = new Set(local);
  const r = new Set(remote);
  return [...new Set([...local, ...remote])].filter((x) =>
    b.has(x) ? l.has(x) && r.has(x) : l.has(x) || r.has(x),
  );
}

export function cloudMeta(s: AppState): CloudMetaSnapshot {
  return {
    groups: clone(s.groups),
    repos: clone(s.mp.repos),
    lang: s.lang,
  };
}

export function cloudMergeMeta(s: AppState): void {
  const c = s.cloud;
  const r = c.remote;
  if (!r) return;
  const b = c.baseMeta;
  if (!b) {
    s.groups = [...new Set([...s.groups, ...(r.groups || [])])];
    for (const repo of r.repos || []) {
      if (!s.mp.repos.some((x) => x.repo === repo.repo)) s.mp.repos.push(clone(repo));
    }
    return;
  }
  s.groups = cloudSetMerge(b.groups, s.groups, r.groups || []);
  const repos = cloudSetMerge(
    b.repos.map((x) => x.repo),
    s.mp.repos.map((x) => x.repo),
    (r.repos || []).map((x) => x.repo),
  );
  s.mp.repos = repos
    .map((k) => {
      const l = s.mp.repos.find((x) => x.repo === k);
      const r0 = r.repos.find((x) => x.repo === k);
      const b0 = b.repos.find((x) => x.repo === k);
      if (l && r0 && b0 && l.enabled === b0.enabled && r0.enabled !== b0.enabled) {
        return clone({ ...l, enabled: r0.enabled });
      }
      return clone(l || r0)!;
    })
    .filter(Boolean);
  if (s.lang === b.lang && r.lang) s.lang = r.lang;
}

export function cloudPut(s: AppState, key: string, v: SkillItem | Record<string, unknown> | null | undefined): void {
  const active = s.items.find((x) => x.cloudKey === key);
  const old = active || s.trash.find((x) => x.cloudKey === key);
  if (!v) {
    if (active) {
      s.items = s.items.filter((x) => x !== active);
      s.trash.push(active);
      s.selected = s.selected.filter((id) => id !== active.id);
      if (s.detail === active.id) s.detail = null;
    }
    return;
  }
  const payload = cloudPayload(v as SkillItem);
  if (!payload) return;
  if (old) {
    const changed = !cloudEqual(cloudPayload(old), payload);
    if (changed) {
      for (const k of ['n', 'd', 'g', 'md', 'source', 'files'] as const) {
        delete old[k];
      }
      Object.assign(old, clone(payload));
      for (const rec of s.inst.filter((x) => x.id === old.id)) {
        if (rec.status !== 'conflict') rec.status = 'update';
      }
    }
    if (!active) {
      s.trash = s.trash.filter((x) => x !== old);
      s.items.push(old);
    }
  } else {
    s.items.push({
      ...(clone(payload) as unknown as SkillItem),
      id: s.nextId++,
      cloudKey: key,
      a: [],
      status: 'ok',
    });
  }
}

export function cloudProjectName(raw: unknown): string {
  const x = String(raw || '')
    .trim()
    .replaceAll('\\', '/')
    .replace(/\/+$/, '');
  return (
    x
      .split('/')
      .filter(Boolean)
      .pop()
      ?.replace(/^[A-Za-z]:$/, '') || 'Dự án chưa xác định'
  );
}

export function cloudProjectIdentity(
  s: AppState,
  path: string,
  name?: string,
): CloudProjectMapEntry {
  const c = s.cloud;
  const k = cloudPath(path) || '';
  let p = c.projectMap.find((x) => x.path === k);
  if (!p) {
    p = { id: 'project:' + generateUUID(), path: k, name: cloudProjectName(name || k) };
    c.projectMap.push(p);
  }
  return p;
}

export function cloudCleanDevices(devices: CloudDevice[]): CloudDevice[] {
  return devices.map((d) => {
    const legacy = new Map<string, string>();
    return {
      id: d.id,
      name: d.name,
      records: (d.records || []).map((r) => {
        const out: CloudDeviceRecord = {
          key: r.key,
          name: r.name,
          agent: r.agent,
          scope: r.scope,
        };
        if (r.scope === 'Project') {
          const raw = String(r.projectId || r.project || 'unknown');
          const valid =
            Boolean(r.projectId && !/[\\/:]/.test(raw)) ||
            /^project:[0-9a-f-]+$/i.test(raw);
          if (!valid && !legacy.has(raw)) legacy.set(raw, 'project:' + generateUUID());
          out.projectId = valid ? raw : legacy.get(raw);
          out.project = cloudProjectName(r.project);
        }
        return out;
      }),
    };
  });
}

export function cloudFingerprint(s: AppState): string {
  return JSON.stringify(
    cloudCanonical({
      items: s.items.map((v) => [v.id, cloudPayload(v)]),
      groups: s.groups,
      repos: s.mp.repos,
      inst: s.inst,
      trash: s.trash.map((v) => v.id),
      device: s.cloud.device,
      lang: s.lang,
    }),
  );
}

export function cloudSave(s: AppState): void {
  const c = s.cloud;
  const devices = cloudCleanDevices(
    clone(c.remote?.devices || []).filter((d) => d.id !== 'current'),
  );
  devices.push({
    id: 'current',
    name: c.device,
    records: s.inst
      .filter((r) => s.items.some((v) => v.id === r.id))
      .map((r) => {
        const item = getSkill(s, r.id);
        const out: CloudDeviceRecord = {
          key: item ? cloudKey(item) : 'missing:' + r.id,
          name: r.name,
          agent: r.agent,
          scope: r.scope,
        };
        if (r.scope === 'Project') {
          const p = cloudProjectIdentity(s, r.project);
          out.project = p.name;
          out.projectId = p.id;
        }
        return out;
      }),
  });
  const old = new Map((c.remote?.items || []).map((v) => [v.cloudKey!, v]));
  c.remote = {
    items: s.items.map((v) => {
      const key = cloudKey(v);
      const prev = old.get(key);
      return {
        ...(clone(cloudPayload(v)) as unknown as SkillItem),
        id: v.id,
        a: [],
        status: 'ok',
        cloudKey: key,
        revision: Math.max(
          1,
          (prev?.revision || 0) +
            (prev && cloudEqual(cloudPayload(prev), cloudPayload(v)) ? 0 : 1),
        ),
      };
    }),
    ...cloudMeta(s),
    devices,
  };
  c.baseItems = clone(c.remote.items);
  c.baseMeta = cloudMeta(s);
  c.last = 'Vừa đồng bộ';
  c.conflict = false;
  c.decisions = [];
  c.baseline = cloudFingerprint(s);
}

export function cloudCommit(s: AppState, plan: { rows: CloudPlanRow[] }): void {
  const c = s.cloud;
  for (const row of plan.rows) {
    if (row.choice) {
      const { l, r, key, choice } = row;
      c.conflictBackups.push({
        key,
        local: l ? clone(l) : null,
        remote: r ? clone(r) : null,
        choice,
      });
      if (choice === 'keep') {
        cloudPut(s, key, l || r);
        if (l && r) {
          cloudPut(s, 'skill:' + generateUUID(), {
            ...cloudPayload(r),
            n: r.n + ' (bản khác)',
          });
        }
      } else {
        cloudPut(s, key, choice === 'local' ? l : r);
      }
    } else {
      cloudPut(s, row.key, row.result);
    }
  }
  cloudMergeMeta(s);
  for (const v of s.items) {
    if (!s.groups.includes(v.g)) s.groups.push(v.g);
  }
  if (!s.groups.includes('Chưa phân nhóm')) s.groups.push('Chưa phân nhóm');
  if (s.group !== 'Tất cả' && !s.groups.includes(s.group)) s.group = 'Tất cả';
  syncInstallStatus(s);
  cloudSave(s);
}

export function cloudMerge(s: AppState): boolean {
  const plan = cloudPlan(s);
  if (plan.conflicts.length) return false;
  for (const row of plan.rows) cloudPut(s, row.key, row.result);
  cloudMergeMeta(s);
  syncInstallStatus(s);
  return true;
}

export function cloudDevices(s: AppState): CloudDevice[] {
  return s.cloud.remote?.devices || [];
}

export function cloudRemoteChanged(s: AppState): boolean {
  const c = s.cloud;
  return (
    Boolean(c.remote) &&
    (!cloudEqual(
      c.baseItems.map((v) => [v.cloudKey, cloudPayload(v)]),
      c.remote!.items.map((v) => [v.cloudKey, cloudPayload(v)]),
    ) ||
      (Boolean(c.baseMeta) &&
        !cloudEqual(c.baseMeta, {
          groups: c.remote!.groups,
          repos: c.remote!.repos,
          lang: c.remote!.lang,
        })))
  );
}

export function cloudStatus(s: AppState): string {
  if (s.productionMode && s.cloud.backendStatus) return s.cloud.backendStatus;
  const c = s.cloud;
  if (c.paused) return 'Tạm dừng';
  if (c.net !== 'ready') return 'Cần kết nối lại';
  if (c.conflict) return 'Có xung đột';
  if (s.modal === 'progress' && /đồng bộ/i.test(String(s.draft.title || ''))) {
    return 'Đang đồng bộ';
  }
  if (!c.last) return 'Chưa đồng bộ';
  if (c.baseline !== cloudFingerprint(s) || cloudRemoteChanged(s)) return 'Có thay đổi';
  return 'Đã đồng bộ';
}

export function cloudProjectKey(r: CloudDeviceRecord): string {
  return String(r.projectId || r.project || 'unknown');
}

export function cloudProjects(
  s: AppState,
  d: ModalDraft,
): Array<{ key: string; name: string; records: CloudDeviceRecord[] }> {
  const p = cloudDevices(s).find((x) => x.id === d.device);
  const map = new Map<string, { key: string; name: string; records: CloudDeviceRecord[] }>();
  for (const r of p?.records || []) {
    if (
      r.scope !== 'Project' ||
      !(d.keys || []).includes(r.key) ||
      !s.agents.some(a=>canInstallAgent(s,a,r.scope) && (r.adapterKey && d.agentMappings?.[r.adapterKey]
        ? a.uuid===d.agentMappings[r.adapterKey] : a.n===r.agent && (d.agents || []).includes(r.agent)))
    ) {
      continue;
    }
    const k = cloudProjectKey(r);
    if (!map.has(k)) map.set(k, { key: k, name: cloudProjectName(r.project), records: [] });
    map.get(k)!.records.push(r);
  }
  return [...map.values()];
}

export function cloudProjectErrors(s: AppState, d: ModalDraft): string[] {
  const seen = new Map<string, string>();
  const errors: string[] = [];
  for (const p of cloudProjects(s, d)) {
    const raw = d.projects?.[p.key] || '';
    const path = cloudPath(raw);
    if (path === null) {
      errors.push('Đường dẫn không hợp lệ: ' + p.name);
    } else if (path) {
      if (seen.has(path)) {
        errors.push('Hai dự án đang dùng chung đường dẫn: ' + seen.get(path) + ' và ' + p.name);
      } else {
        seen.set(path, p.name);
      }
    }
  }
  return errors;
}

function cloudInstallKey(r: {
  id?: number;
  v?: SkillItem;
  agent: string;
  scope: string;
  project: string;
}): string {
  return JSON.stringify([
    r.id || r.v?.id,
    r.agent,
    r.scope,
    r.scope === 'Project' ? cloudPath(r.project) : '',
  ]);
}

export function cloudRows(s: AppState, d: ModalDraft): PlanRow[] {
  const p = cloudDevices(s).find((x) => x.id === d.device);
  const seen = new Set<string>();
  const errors = cloudProjectErrors(s, d);
  const rows: PlanRow[] = (p?.records || [])
    .filter((r) => (d.keys || []).includes(r.key))
    .map((r) => {
      const v = s.items.find((x) => cloudKey(x) === r.key);
      const a = s.agents.find((x) => x.n === r.agent && x.found);
      const project =
        r.scope === 'Project' ? cloudPath(d.projects?.[cloudProjectKey(r)]) || '' : '';
      const id = v?.id;
      const path = v ? scanDest(s, v, r.agent, r.scope, project) : '';
      const key = cloudInstallKey({ ...r, id, project });
      let reason = !v
        ? 'Chưa có trong thư viện'
        : !a
          ? 'Agent chưa nhận diện'
          : !(d.agents || []).includes(r.agent)
            ? 'Không được chọn'
            : r.scope === 'Project' && errors.length
              ? 'Cần sửa ánh xạ dự án'
              : r.scope === 'Project' && !project
                ? 'Chưa chọn dự án mới'
                : scanBlock(s, v, r.agent, r.scope, project) || SCAN_READY;

      if (
        reason === SCAN_SAME &&
        scanOccupants(s, path).some(
          (x) =>
            x.id === id &&
            x.agent === r.agent &&
            x.scope === r.scope &&
            scanPath(x.project) === scanPath(project),
        )
      ) {
        reason = 'Đã có bản cài / trùng vị trí';
      }
      if (reason === SCAN_READY && seen.has(key)) reason = 'Đã có bản cài / trùng vị trí';
      if (reason === SCAN_READY) seen.add(key);

      return {
        ...r,
        id,
        v,
        path,
        projectName: cloudProjectName(r.project),
        project,
        reason,
      };
    });
  return scanClassify(rows);
}

export function cloudCompareLines(
  s: AppState,
  key: string,
): { localLines: string[]; remoteLines: string[]; length: number } {
  const row = cloudPlan(s).rows.find((x) => x.key === key);
  const display = (v: SkillItem | null | undefined): string[] =>
    v
      ? [
          `Tên: ${v.n}`,
          `Mô tả: ${v.d}`,
          `Nhóm: ${v.g}`,
          `Nguồn: ${v.source ? JSON.stringify(v.source) : 'Không khai báo'}`,
          `Tệp: ${(v.files || []).join(', ')}`,
          '',
          ...String(v.md || '').split('\n'),
        ]
      : ['Đã xóa khỏi thư viện'];
  const localLines = display(row?.l);
  const remoteLines = display(row?.r);
  return {
    localLines,
    remoteLines,
    length: Math.max(localLines.length, remoteLines.length),
  };
}
