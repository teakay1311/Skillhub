import type { AppState, EditorState } from '../../types/models';
import { generateUUID } from '../validation';
import { tauriBackend, writeDraft, isNativeDiscardError, type EditorContext, type EditorDraftDto, type EditorCommitResultDto } from './tauriBackend';

const sessions = new Map<string, EditorSession>();
const stale = () => ({kind:'cancelled',code:'CANCELLED',title:'Phiên đã thay đổi',message:'Bản nháp thuộc phiên editor khác; nội dung đang được giữ.'});

// One serializer per dataset/Skill; session tokens fence a later reopen of that Skill.
export class EditorSession {
  readonly context: EditorContext;
  readonly key: string;
  retired = false;
  generation = 0;
  private readonly editorId: number;
  private draft?: EditorDraftDto;
  private baseText?: string;
  private pending = false;
  private uncertain?: string;
  private journalRemoved = false;

  constructor(readonly editor: EditorState, readonly skillUuid: string, private getState: () => AppState, state: AppState) {
    editor.sessionId = generateUUID();
    this.editorId=editor.id;
    this.context={workspace_uuid:state.backendMeta!.workspaceUuid,storage_root:state.library,session_id:editor.sessionId};
    this.key=JSON.stringify([state.library,state.backendMeta!.workspaceUuid,skillUuid]);
  }

  current() {
    const state=this.getState();
    return !this.retired && sessions.get(this.key)===this && state.library===this.context.storage_root
      && state.backendMeta?.workspaceUuid===this.context.workspace_uuid && state.editor?.sessionId===this.context.session_id && state.editor.id===this.editorId
      && (!state.editor.skillUuid || state.editor.skillUuid===this.skillUuid);
  }
  private ctx(operation_id?:string):EditorContext {return {...this.context,expected_draft:this.draft,operation_id};}
  private async ensureOpen() {
    if (!this.current()) throw stale();
    if (this.draft) return;
    await writeDraft(this.skillUuid,async()=>{});
    if(!this.current())throw stale();
    const draft=await tauriBackend.editorOpen(this.skillUuid,this.ctx());
    if (!draft || (this.editor.mode==='edit' && this.editor.baseHash && this.editor.baseHash!==draft.base_hash)) throw stale();
    this.draft=draft;
    const item=this.getState().items.find(s=>s.uuid===this.skillUuid);
    if(item?.packageHash===draft.base_hash)this.baseText=item.md;
  }
  private async write(text:string,dirty=true) {
    if (!this.draft) throw stale();
    this.draft=await tauriBackend.editorSaveDraft(this.skillUuid,text,dirty,this.ctx());
    if (!this.draft) throw new Error('Chưa xác nhận được việc ghi bản nháp.');
  }
  private async reconcile():Promise<EditorCommitResultDto|null> {
    const snapshot=await tauriBackend.editorReadDraft(this.skillUuid,this.ctx(this.uncertain));
    if (this.uncertain) {
      const receipt=snapshot.receipt;
      if (receipt?.outcome==='saved' && receipt.skill && receipt.skill.skill_uuid!==this.skillUuid && !snapshot.draft) {
        this.journalRemoved=true;this.uncertain=undefined;return receipt;
      }
      if (receipt?.outcome==='conflict' && snapshot.draft && snapshot.draft.base_hash===receipt.base_hash) {
        this.draft=snapshot.draft;this.uncertain=undefined;return receipt;
      }
      if (!receipt || receipt.outcome==='conflict' || !receipt.skill || !snapshot.draft
          || snapshot.draft.base_hash!==receipt.skill.package_hash || snapshot.draft.base_revision!==receipt.skill.revision) {
        throw new Error('Chưa xác định được kết quả lưu. Bản nháp đang được giữ; chưa gửi lại lệnh lưu.');
      }
      this.draft=snapshot.draft;this.baseText=receipt.skill.skill_md;this.uncertain=undefined;
      return receipt;
    }
    if (!snapshot.draft || (this.draft && snapshot.draft.base_hash!==this.draft.base_hash)) throw stale();
    this.draft=snapshot.draft;return null;
  }

  open() {
    return writeDraft(this.key,async()=>{await this.ensureOpen();if(!this.current())throw stale();return this.draft!;});
  }
  autosave(text:string,dirty=true) {
    const generation=this.generation;
    return writeDraft(this.key,async()=>{
      if(generation!==this.generation || !this.current() || this.getState().editor?.text!==text || this.getState().editor?.saveUnknown)return;
      try {await this.ensureOpen();if(!this.current())return;await this.write(text,this.baseText===undefined?dirty:text!==this.baseText);}
      catch(error){if(this.current()){this.getState().editor!.saveUnknown=true;}throw error;}
    });
  }
  save(text:string,keepSeparate=false):Promise<EditorCommitResultDto> {
    if(this.pending || !this.current())return Promise.reject(stale());
    this.pending=true;this.getState().editor!.savePending=true;
    return writeDraft(this.key,async()=>{
      try {
        if(!this.current())throw stale();
        await this.ensureOpen();
        if(this.getState().editor?.saveUnknown){
          const receipt=await this.reconcile();
          if(this.journalRemoved && receipt){this.retired=true;return receipt;}
          if(this.current())this.getState().editor!.saveUnknown=false;
        }
        if(!this.current())throw stale();
        await this.write(text);
        if(!this.current())throw stale();
        const operation=generateUUID();let result:EditorCommitResultDto;
        try {
          result=await tauriBackend.editorCommit({skillUuid:this.skillUuid,draftText:text,baseHash:this.draft!.base_hash,keepSeparate,context:this.ctx(operation)});
        } catch(error) {
          if(isNativeDiscardError(error) && ['validation','revision_mismatch','conflict','cancelled','security_blocked','not_found','permission_denied'].includes(error.kind))throw error;
          this.uncertain=operation;
          if(this.current())this.getState().editor!.saveUnknown=true;
          result=(await this.reconcile())!;
        }
        if(result.outcome==='conflict') {
          if(!this.current())throw stale();
          if(this.current() && this.getState().editor!.text!==text)await this.write(this.getState().editor!.text);
          return result;
        }
        if(keepSeparate){this.journalRemoved=true;this.retired=true;return result;}
        // Keep the operation identity until the journal read is acknowledged too.
        this.uncertain=operation;
        if(this.current() && result.skill)this.getState().editor!.baseHash=result.skill.package_hash;
        // The read observes the exact journal version for the next CAS write.
        const snapshot=await tauriBackend.editorReadDraft(this.skillUuid,this.ctx(operation));
        if(!result.skill || !snapshot.draft || snapshot.draft.base_hash!==result.skill.package_hash
            || snapshot.draft.base_revision!==result.skill.revision)throw stale();
        this.draft=snapshot.draft;this.uncertain=undefined;
        if(!this.current())throw stale();
        if(this.current()) {
          const editor=this.getState().editor!;editor.baseHash=result.skill.package_hash;
          this.baseText=text;
          while(this.current()) {
            const latest=this.getState().editor!.text;
            if(this.draft.draft_text===latest && this.draft.dirty===(latest!==text))break;
            await this.write(latest,latest!==text);
          }
          if(this.current()) {
            const latest=this.getState().editor!;
            latest.mode=latest.text===text?'view':'edit';latest.saveUnknown=false;
          }
        }
        return result;
      } catch(error) {
        if(this.current() && !isNativeDiscardError(error))this.getState().editor!.saveUnknown=true;
        throw error;
      } finally {
        this.pending=false;
        const state=this.getState();if(state.editor?.sessionId===this.context.session_id)state.editor.savePending=false;
      }
    });
  }
  discard() {
    // Retire synchronously, before a queued autosave/timer can start.
    this.retired=true;
    this.generation++;
    return writeDraft(this.key,async()=>{
      const state=this.getState();
      if(state.library!==this.context.storage_root || state.backendMeta?.workspaceUuid!==this.context.workspace_uuid
          || state.editor?.sessionId!==this.context.session_id)throw stale();
      if(this.journalRemoved)return;
      if(!this.draft) {
        await writeDraft(this.skillUuid,async()=>{});
        // Opening only binds the native lease; it resumes an existing dirty journal.
        this.draft=await tauriBackend.editorOpen(this.skillUuid,this.ctx());
      }
      if(this.uncertain || this.getState().editor?.saveUnknown)await this.reconcile();
      return tauriBackend.editorDiscardDraft(this.skillUuid,this.context.workspace_uuid,this.ctx());
    }).catch(error=>{
      // A known failure permits the existing explicit discard retry, never an old timer.
      if(isNativeDiscardError(error))this.retired=false;
      throw error;
    });
  }
}

export function editorSession(state:AppState,getState:()=>AppState,skillUuid?:string):EditorSession {
  const editor=state.editor;const uuid=skillUuid ?? editor?.skillUuid;
  if(!editor || !uuid || !state.backendMeta?.workspaceUuid)throw stale();
  const key=JSON.stringify([state.library,state.backendMeta.workspaceUuid,uuid]);
  let session=sessions.get(key);
  if(!session || session.context.session_id!==editor.sessionId) {
    for(const old of sessions.values())old.retired=true;
    sessions.clear();
    session=new EditorSession(editor,uuid,getState,state);sessions.set(key,session);
  }
  return session;
}

export function discardEditorDraft(state:AppState,getState:()=>AppState) {
  try {return editorSession(state,getState).discard();}
  catch(error){return Promise.reject(error);}
}
