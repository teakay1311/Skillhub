import type { AppState, MarketplaceSkill, SkillItem } from '../../types/models';
import { clone, norm } from '../validation';
import { scanExternalMP } from './scanService';

export function mpGet(s: AppState, key: string | null | undefined): MarketplaceSkill | undefined {
  if (!key) return undefined;
  return (s.mp.discoveryActive?s.mp.discovery:undefined)?.find(x=>x.key===key) ?? s.mp.catalog.find((x) => x.key === key);
}

export function mpIdentity(
  x: { source?: { repo: string; path: string } },
  p: { repo: string; path: string },
): boolean {
  return norm(x.source?.repo) === norm(p.repo) && x.source?.path === p.path;
}

export function mpLocal(s: AppState, p: MarketplaceSkill): SkillItem | undefined {
  if (s.productionMode && p.localSkillUuid) {
    const byUuid = s.items.find((x) => x.uuid === p.localSkillUuid);
    if (byUuid) return byUuid;
  }
  return s.items.find((x) => mpIdentity(x, p));
}

export function mpTrash(s: AppState, p: MarketplaceSkill): SkillItem | undefined {
  if (s.productionMode && p.localSkillUuid) {
    const byUuid = s.trash.find((x) => x.uuid === p.localSkillUuid);
    if (byUuid) return byUuid;
  }
  return s.trash.find((x) => mpIdentity(x, p));
}

export function mpStatus(s: AppState, p: MarketplaceSkill): string {
  const ephemeral=p.entryId?.startsWith('discovery:');
  if (s.productionMode && p.backendStatus && !ephemeral) return p.backendStatus;
  const local = mpLocal(s, p);
  if (local) {const same=p.commitSha&&local.source?.commitSha?p.commitSha===local.source.commitSha:local.source?.rev===p.rev;return p.risk==='blocked'||same?'Đã tải':'Có cập nhật';}
  if (mpTrash(s, p)) return 'Trong thùng rác';
  if (scanExternalMP(s, p)) return 'Có trên máy';
  if(ephemeral && p.risk==='blocked')return 'Bị chặn';
  if(ephemeral && p.backendStatus==='Có trên máy')return p.backendStatus;
  return 'Chưa tải';
}

export function mpVisible(s: AppState): MarketplaceSkill[] {
  const m = s.mp;
  const query = norm(m.q);
  const matches = s.productionMode && m.localQuery === query && m.localMatches ? new Set(m.localMatches) : null;
  const rows = (m.discoveryActive ? m.discovery || [] : m.catalog).filter(
    (p) =>
      (m.discoveryActive || m.repos.some((r) => r.repo === p.repo && r.enabled)) &&
      (m.category === 'Tất cả' || p.g === m.category) &&
      (m.status === 'Tất cả' || mpStatus(s, p) === m.status) &&
      (m.discoveryActive ? true : matches ? matches.has(p.key) : norm(p.n + ' ' + p.d + ' ' + p.repo + ' ' + p.md).includes(query)),
  );
  if (m.sort === 'Tên A–Z') {
    rows.sort((a, b) => a.n.localeCompare(b.n, 'vi'));
  } else if (m.sort === 'Mới cập nhật') {
    rows.sort((a, b) => b.date.localeCompare(a.date));
  } else if (query) {
    rows.sort((a, b) => Number(norm(b.n).includes(query)) - Number(norm(a.n).includes(query)));
  }
  return rows;
}

export function mpAdd(s: AppState, p: MarketplaceSkill, name = p.n): void {
  s.items.push({
    id: s.nextId++,
    n: name,
    d: p.d,
    g: 'Chưa phân nhóm',
    a: [],
    status: 'ok',
    md: p.md,
    source: {
      repo: p.repo,
      path: p.path,
      rev: p.rev,
      baseMD: p.md,
      key: p.key,
    },
    files: clone(p.files),
  });
}

export function mpRepoAdd(s: AppState, repo: string): boolean {
  if (s.mp.repos.some((r) => norm(r.repo) === norm(repo))) return false;
  s.mp.repos.push({ repo, enabled: true, count: 0, state: 'Chưa lập chỉ mục' });
  return true;
}
