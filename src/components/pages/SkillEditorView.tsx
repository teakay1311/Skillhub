import React, { useRef } from 'react';
import { useApp } from '../../state/AppContext';
import { getRecords, getSkill, isEditorDiscardLocked, syncInstallStatus } from '../../services/mock/libraryService';
import { editorSession } from '../../services/tauri/editorSession';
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
        const ownerRoot=s.library, ownerWorkspace=s.backendMeta?.workspaceUuid;
        void runBackend(async () => {
          const current=getRawState();
          if(current.library!==ownerRoot || current.backendMeta?.workspaceUuid!==ownerWorkspace
              || current.editor!==e || current.editor.mode!=='view')return null;
          // A rejected duplicate must not invalidate the open already admitted by the runner.
          current.editor.sessionId=undefined;
          const session=editorSession(current,getRawState,v.uuid);
          try {return {session,draft:await session.open()};}
          catch(error){if(!session.current())return null;throw error;}
        }, {
          refresh: false,
          onSuccess: result => update(st => {
            if (!result)return;
            const {session,draft}=result;
            if (session.current() && st.editor?.mode === 'view') {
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
      if(e.savePending)return;
      clearPending();
      const session=editorSession(getRawState(),getRawState,v.uuid);
      const text=e.text;
      void runBackend(async () => {
        const saved=session.save(text);
        update(()=>{});
        return saved;
      }, {
        onSuccess: res => {
          if(!session.current())return;
          if(res.outcome==='conflict') {
            const current=getRawState().editor!;
            openModal('import', {stage:'conflict',caller:'editor',choice:2,editorSkillUuid:v.uuid,
              editorBaseHash:res.base_hash || baseHash,editorDraftText:current.text,editorSkillName:v.n,editorReason:res.reason});
            return;
          }
          notify(getRawState().editor?.mode==='edit' ? 'Đã lưu phiên bản đã gửi; nội dung mới vẫn là bản nháp.'
            : res.outcome==='unchanged' ? 'Nội dung chưa có thay đổi.' : 'Đã lưu SKILL.md vào kho cục bộ.');
        },
      });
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
          disabled={isEditorDiscardLocked(s) || Boolean(e.savePending)}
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
              clearPending();
              const session=editorSession(getRawState(),getRawState,v.uuid);
              const generation=session.generation;
              draftTimerRef.current=window.setTimeout(()=>{
                if(generation!==session.generation || !session.current() || getRawState().editor?.text!==nextText)return;
                void session.autosave(nextText).catch(()=>{
                  if(session.current())notify('Chưa xác nhận ghi bản nháp. Nội dung đang được giữ; hãy thử lưu để kiểm tra lại.');
                });
              },400);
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
