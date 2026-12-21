import React, { useRef } from 'react';
import { useApp } from '../../state/AppContext';
import { getRecords, getSkill, isEditorDiscardLocked, syncInstallStatus } from '../../services/mock/libraryService';
import { tauriBackend } from '../../services/tauri/tauriBackend';
import { validateMD } from '../../services/validation';
import { Button, IconButton, Spacer } from '../common/FormControls';

export const SkillEditorView: React.FC = () => {
  const { state: s, update, guard, openModal, notify, runBackend, getRawState } = useApp();
  const draftTimerRef = useRef<number | null>(null);
  const e = s.editor;
  const clearPending = () => {
    if (draftTimerRef.current !== null) window.clearTimeout(draftTimerRef.current);
    draftTimerRef.current = null;
  };
  React.useEffect(() => clearPending, [e?.id, e?.mode]);
  if (!e) return null;
  const v = getSkill(s, e.id) ?? (s.productionMode && e.skillUuid
    ? {id:e.id, uuid:e.skillUuid, n:'Bản nháp đã khôi phục', md:''} : undefined);
  if (!v) return null;

  const handleToggleOrSave = () => {
    if (isEditorDiscardLocked(getRawState())) return;
    if (e.mode === 'view') {
      if (s.productionMode && v.uuid) {
        void runBackend(() => tauriBackend.editorOpen(v.uuid!), {
          refresh: false,
          onSuccess: draft => update(st => {
            if (st.editor?.id === e.id && st.editor.mode === 'view') {
              Object.assign(st.editor, { mode: 'edit', text: draft.draft_text, baseHash: draft.base_hash, skillUuid: draft.skill_uuid });
            }
          }),
        });
        return;
      }
      update((st) => {
        if (st.editor) st.editor.mode = 'edit';
      });
      return;
    }
    const err = s.productionMode ? '' : validateMD(e.text);
    if (err) {
      openModal('error', { title: 'Skill không hợp lệ', message: err });
      return;
    }
    if (s.productionMode && v.uuid) {
      const baseHash = e.baseHash;
      if (!baseHash) return notify('Không xác minh được bản gốc. Vui lòng mở lại trình soạn thảo.');
      clearPending();
      void runBackend(
        async () => {
          await tauriBackend.editorSaveDraft(v.uuid!, e.text, true);
          return tauriBackend.editorCommit({
            skillUuid: v.uuid!,
            draftText: e.text,
            baseHash,
            keepSeparate: false,
          }); },
        {
          onSuccess: (res) => {
            if (res.outcome === 'conflict') {
              // §22.1: Reuse import-conflict modal with caller='editor' (Replace disabled, Keep Separate saves new UUID)
              openModal('import', {
                stage: 'conflict',
                caller: 'editor',
                choice: 2,
                editorSkillUuid: v.uuid,
                editorBaseHash: res.base_hash || baseHash,
                editorDraftText: e.text,
                editorSkillName: v.n,
                editorReason: res.reason,
              });
              return;
            }
            update((st) => {
              if (st.editor) st.editor.mode = 'view';
            });
            notify(res.outcome === 'unchanged' ? 'Nội dung chưa có thay đổi.' : 'Đã lưu SKILL.md vào kho cục bộ.');
          },
        },
      );
      return;
    }
    update((st) => {
      const target = getSkill(st, e.id);
      if (target && target.md !== e.text) {
        target.md = e.text;
        getRecords(st, target.id).forEach((r) => {
          if (r.status !== 'conflict') r.status = 'update';
        });
        syncInstallStatus(st);
      }
      if (st.editor) st.editor.mode = 'view';
    });
    notify('Đã lưu nội dung mẫu.');
  };

  return (
    <section className="editor">
      <div className="toolbar">
        <IconButton
          icon="arrow"
          label="Quay lại chi tiết"
          onClick={() =>
            guard(() => {
              update((st) => {
                st.editor = null;
              });
            })
          }
        />
        <span className="strong ellipsis">{v.n} / SKILL.md</span>
        <Spacer />
        <Button
          label={e.mode === 'edit' ? 'Lưu' : 'Chỉnh sửa'}
          disabled={isEditorDiscardLocked(s)}
          className="primary"
          onClick={handleToggleOrSave}
        />
      </div>

      {e.mode === 'edit' ? (
        <textarea
          id="field-md"
          data-field="md"
          aria-label="Nội dung chỉnh sửa"
          spellCheck={false}
          readOnly={isEditorDiscardLocked(s)}
          value={e.text}
          onChange={(ev) => {
            if (isEditorDiscardLocked(getRawState())) return;
            const nextText = ev.target.value;
            update((st) => {
              if (st.editor) st.editor.text = nextText;
            });
            if (s.productionMode && v.uuid) {
              if (draftTimerRef.current !== null) window.clearTimeout(draftTimerRef.current);
              const uid = v.uuid;
              const workspace = s.backendMeta?.workspaceUuid, root = s.library;
              if (nextText === v.md && 'packageHash' in v && e.baseHash === v.packageHash) {
                void tauriBackend
                  .editorSaveDraft(uid, nextText, false)
                  .catch(() => notify('Không thể cập nhật bản nháp.'));
                return;
              }
              draftTimerRef.current = window.setTimeout(() => {
                const latest = getRawState();
                if (latest.library !== root || latest.backendMeta?.workspaceUuid !== workspace || latest.editor?.id !== e.id || latest.editor?.skillUuid !== e.skillUuid || latest.editor?.text !== nextText) return;
                void tauriBackend.editorSaveDraft(uid, nextText, true).catch(() => {});
              }, 400);
            }
          }}
        />
      ) : (
        <div className="scroll" data-scroll="markdown">
          <pre className="markdown">{e.text}</pre>
        </div>
      )}
    </section>
  );
};
