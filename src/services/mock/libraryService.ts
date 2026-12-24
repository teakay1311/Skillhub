import type { AppState, InstallRecord, SkillItem } from '../../types/models';
import { norm } from '../validation';

export function getSkill(s: AppState, id: number | null | undefined): SkillItem | undefined {
  if (id == null) return undefined;
  return s.items.find((v) => v.id === id) || s.trash.find((v) => v.id === id);
}

export function getRecords(s: AppState, id: number): InstallRecord[] {
  return s.inst.filter((r) => r.id === id);
}

export function getInstalledAgents(s: AppState, id: number): string[] {
  return [...new Set(getRecords(s, id).map((r) => r.agent))];
}

export function syncInstallStatus(s: AppState): void {
  for (const v of [...s.items, ...s.trash]) {
    v.a = getInstalledAgents(s, v.id);
    const rs = getRecords(s, v.id);
    v.status = rs.some((r) => r.status === 'conflict')
      ? 'conflict'
      : rs.some((r) => r.status === 'update')
        ? 'update'
        : 'ok';
  }
}

export function getVisibleSkills(s: AppState): SkillItem[] {
  return s.items
    .filter(
      (v) =>
        (s.group === 'Tất cả' || v.g === s.group) &&
        norm(v.n + ' ' + v.d + ' ' + v.md).includes(norm(s.q)) &&
        (s.filter === 'all' ||
          (s.filter === 'installed'
            ? v.a.length > 0
            : s.filter === 'none'
              ? v.a.length === 0 && !s.inst.some(r => r.id === v.id && r.observationState === 'unknown')
              : v.status !== 'ok')),
    )
    .sort((a, b) => (s.sort === 'desc' ? -1 : 1) * a.n.localeCompare(b.n, 'vi'));
}

export function isEditorDirty(s: AppState): boolean {
  return Boolean(s.editor && (s.editor.savePending || s.editor.saveUnknown || (s.editor.mode === 'edit' && s.editor.text !== getSkill(s, s.editor.id)?.md)));
}

export function isEditorDiscardLocked(s: AppState): boolean {
  const operation = s.editorDiscard;
  return Boolean(operation && operation.root === s.library && operation.workspace === s.backendMeta?.workspaceUuid
    && operation.id === s.editor?.id && operation.skillUuid === s.editor?.skillUuid);
}
