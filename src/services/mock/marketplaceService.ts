import type { AppState, MarketplaceSkill, SkillItem } from '../../types/models';
import { clone, norm } from '../validation';
import { scanExternalMP } from './scanService';

export function mpGet(s: AppState, key: string | null | undefined): MarketplaceSkill | undefined {
  if (!key) return undefined;
  return s.mp.catalog.find((x) => x.key === key);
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
  if (s.productionMode && p.backendStatus) return p.backendStatus;
  const local = mpLocal(s, p);
  if (local) return local.source?.rev === p.rev ? 'Đã tải' : 'Có cập nhật';
  if (mpTrash(s, p)) return 'Trong thùng rác';
  if (scanExternalMP(s, p)) return 'Có trên máy';
  return 'Chưa tải';
}

export function mpVisible(s: AppState): MarketplaceSkill[] {
  const m = s.mp;
  const query = norm(m.q);
  const rows = m.catalog.filter(
    (p) =>
      m.repos.some((r) => r.repo === p.repo && r.enabled) &&
      (m.category === 'Tất cả' || p.g === m.category) &&
      (m.status === 'Tất cả' || mpStatus(s, p) === m.status) &&
      norm(p.n + ' ' + p.d + ' ' + p.repo + ' ' + p.md).includes(query),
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
