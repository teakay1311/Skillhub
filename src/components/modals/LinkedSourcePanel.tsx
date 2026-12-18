import React,{useEffect,useState} from 'react';
import {useApp} from '../../state/AppContext';
import {tauriBackend,extractErrorMessage,type SourceRequest,type SourcePreview} from '../../services/tauri/tauriBackend';
import {Button,Muted,Note,Para} from '../common/FormControls';

/** A preview is informational until an explicit, content-bound confirmation is applied. */
export const LinkedSourcePanel:React.FC<{physicalKey:string;agentUuid?:string}> = ({physicalKey,agentUuid})=>{
  const {state:s,runBackend,notify,closeModal,nav,openDetail,getRawState}=useApp();
  const [preview,setPreview]=useState<SourcePreview>();const [error,setError]=useState('');
  const [action,setAction]=useState<SourceRequest['action']>('adopt');const [entry,setEntry]=useState('');const [busy,setBusy]=useState(false);
  const workspace=s.backendMeta?.workspaceUuid||'';
  useEffect(()=>{
    let live=true;setPreview(undefined);setError('');
    const request:SourceRequest={workspace_uuid:workspace,physical_key:physicalKey,action,source_entry_id:entry||undefined};
    // Updates always use the current active owner saved in Library, never a stale editor draft.
    request.skill_uuid=s.inst.find(r=>r.physicalKey===physicalKey)?.ownerSkillUuid||undefined;
    void tauriBackend.sourcePreview(request).then(p=>{if(live)setPreview(p);}).catch(e=>{if(live)setError(extractErrorMessage(e).message);});
    return()=>{live=false;};
  },[workspace,s.library,physicalKey,action,entry,s.items,s.inst]);
  const allowed=preview && (action==='adopt'?preview.can_adopt:action==='update'?preview.can_update:preview.can_unlink);
  return <>
    <Note>Lưu vào Thư viện để sửa và phân nhóm. Sau khi lưu, xem lại và xác nhận cập nhật đích thật. Gỡ liên kết chỉ xóa symlink đã chọn.</Note>
    <label>Thao tác <select value={action} onChange={e=>{setEntry('');setAction(e.target.value as SourceRequest['action']);}} disabled={busy}>
      <option value="adopt">Lưu / mở trong Thư viện</option><option value="update">Cập nhật đích từ Thư viện</option><option value="unlink_alias">Gỡ riêng liên kết Agent</option>
    </select></label>
    {error?<Para>{error}</Para>:!preview?<Para>Đang xác minh nguồn…</Para>:<>
      <Para>Đích thật: {preview.target}</Para><Muted>Agent dùng chung: {preview.affected_agents.join(' · ')||'Không có'}</Muted>
      <Muted>Nội dung hiện tại: {preview.old_hash}</Muted>{action==='update'?<Muted>Nội dung Thư viện: {preview.new_hash||'Chưa có'}</Muted>:null}
      {action==='unlink_alias'?<label>Liên kết cần gỡ <select value={entry} disabled={busy} onChange={e=>setEntry(e.target.value)}>
        <option value="">Chọn chính xác một liên kết</option>{preview.entries.filter(e=>e.is_symlink && (!agentUuid || e.agent_uuid===agentUuid)).map(e=><option key={e.source_entry_id} value={e.source_entry_id}>{e.agent}: {e.path}</option>)}
      </select></label>:null}
      {preview.entries.map(e=><Muted key={e.source_entry_id}>{e.agent} · {e.is_symlink?'Liên kết':'Trực tiếp'} · {e.path}</Muted>)}
      {preview.blocked_reason && action!=='unlink_alias'?<Note>{preview.blocked_reason}</Note>:null}
      {action==='unlink_alias'&&entry?<Note>{preview.can_unlink?(preview.selected_agent_still_available?'Agent đã chọn vẫn còn đường dẫn khác tới Skill.':'Agent đã chọn sẽ ngừng dùng Skill qua liên kết này.'):'Không thể gỡ: Agent khác còn phụ thuộc hoặc nguồn chưa được cấp quyền.'} Đích thật và các liên kết khác được giữ.</Note>:null}
      {action==='update'?<Note>Đã lưu bản chỉnh sửa vào Thư viện trước khi xác nhận. Thao tác này sao lưu và cập nhật một đích vật lý, ảnh hưởng mọi Agent dùng chung.</Note>:null}
      <Button label={busy?'Đang xử lý…':action==='adopt'?'Xác nhận lưu / mở Thư viện':action==='update'?'Xác nhận cập nhật đích':'Xác nhận gỡ liên kết'} className="primary" disabled={!allowed||busy} onClick={()=>{
        if(!preview)return;setBusy(true);const origin=s.draft;const root=s.library;const owned=()=>getRawState().modal==='scanSource'&&getRawState().draft===origin&&getRawState().library===root&&getRawState().backendMeta?.workspaceUuid===workspace;
        void runBackend(()=>tauriBackend.sourceApply(preview.request,preview.plan_id),{onSuccess:result=>{
          if(!owned())return;
          if(result.error_count){setError(result.message||'Cập nhật chưa hoàn tất.');return;}
          closeModal();notify(action==='update'?'Đã cập nhật đích liên kết.':action==='unlink_alias'?'Đã gỡ riêng liên kết.':'Đã lưu nguồn vào Thư viện.');
          if(result.skill_uuid){nav('library');const item=getRawState().items.find(i=>i.uuid===result.skill_uuid);if(item)openDetail(item.id);}
        },onError:info=>{if(owned())setError(info.message);}}).finally(()=>setBusy(false));
      }}/>
    </>}
  </>;
};
