import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
import { invoke } from '@tauri-apps/api/core';
import * as App from '../src/state/AppContext';
import { AppProvider, useApp, type AppActions } from '../src/state/AppContext';
import { SkillEditorView } from '../src/components/pages/SkillEditorView';
import { ModalHost } from '../src/components/modals/ModalHost';
import { tauriBackend } from '../src/services/tauri/tauriBackend';

afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
function deferred() { let resolve!:()=>void, reject!:(e:unknown)=>void;const promise=new Promise<void>((a,b)=>{resolve=a;reject=b;});return {promise,resolve,reject}; }
const nativeError = {kind:'internal',code:'INTERNAL_ERROR',title:'SQL failed',message:'busy'};
function setup() {
 vi.mocked(invoke).mockReset();
 const timers=new Map<number,{fn:()=>void;ms:number}>();let sequence=0;
 vi.stubGlobal('window',{setTimeout:(fn:()=>void,ms:number)=>{timers.set(++sequence,{fn,ms});return sequence;},clearTimeout:(id:number)=>timers.delete(id)});
 let actions!:AppActions;function Capture(){actions=useApp();return null;}
 renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);
 const state=actions.getRawState();state.productionMode=true;state.library='/qa/discard';state.backendMeta={workspaceUuid:'qa-discard'} as NonNullable<typeof state.backendMeta>;
 const item=state.items[0];item.uuid='discard-skill';state.editor={id:item.id,skillUuid:item.uuid,mode:'edit',text:'first unsaved text',baseHash:'base'};
 vi.spyOn(tauriBackend,'editorOpen').mockImplementation(async()=>({skill_uuid:actions.getRawState().editor?.skillUuid || 'discard-skill',base_hash:'base',base_revision:1,draft_text:actions.getRawState().editor?.text || '',dirty:true,updated_at:'qa'}));
 vi.spyOn(App,'useApp').mockImplementation(()=>({...actions,state:actions.getRawState()}));
 return {actions,state,timers};
}
function input() {
 let tree:React.ReactNode;function Editor(){tree=SkillEditorView({}) as React.ReactNode;return tree;}renderToStaticMarkup(<Editor/>);
 function find(node:React.ReactNode):React.ReactElement<{onChange:(e:{target:{value:string}})=>void}>|undefined {
  for(const child of React.Children.toArray(node)) {if(!React.isValidElement<{children?:React.ReactNode;onChange:(e:{target:{value:string}})=>void}>(child))continue;if(child.type==='textarea')return child;const nested=find(child.props.children);if(nested)return nested;}
 }
 return find(tree)!;
}

it('R1-01 pending discard blocks close/navigation/input and runs the original continuation once',async()=>{
 const {actions,state,timers}=setup();const pending=deferred();const next=vi.fn();const replacement=vi.fn();
 const discard=vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValue(pending.promise);
 const staleInput=input();actions.guard(next);actions.confirmDiscard();actions.confirmDiscard();
 await vi.waitFor(()=>expect(discard).toHaveBeenCalledTimes(1));
 actions.closeModal();actions.nav('marketplace');actions.openDetail(123);actions.openModal('error');actions.guard(replacement);
 expect(state.modal).toBe('discard');expect(state.page).toBe('library');expect(discard).toHaveBeenCalledTimes(1);
 staleInput.props.onChange({target:{value:'must not enter during discard'}});
 expect(state.editor?.text).toBe('first unsaved text');expect(timers.size).toBe(0);
 const html=renderToStaticMarkup(<ModalHost/>);expect(html).not.toContain('aria-label="Đóng hộp thoại"');
 expect(html).toMatch(/disabled=""[^>]*>Tiếp tục chỉnh sửa/);expect(renderToStaticMarkup(<SkillEditorView/>)).toContain('readOnly=""');
 // Advancing UI timers cannot establish that native DELETE has stopped.
 for(const timer of [...timers.values()])timer.fn();expect(state.modal).toBe('discard');
 pending.resolve();await vi.waitFor(()=>expect(next).toHaveBeenCalledTimes(1));
 expect(replacement).not.toHaveBeenCalled();expect(state.editor).toBeNull();expect(state.modal).toBeNull();expect(state.editorDiscard).toBeUndefined();
});

it('R1-02 a recognized native error unlocks only its owner and allows a single retry',async()=>{
 const {actions,state}=setup();const pending=deferred();const next=vi.fn();
 const discard=vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValueOnce(pending.promise).mockResolvedValue(undefined);
 actions.guard(next);actions.closeModal();expect(state.editor?.text).toBe('first unsaved text');expect(discard).not.toHaveBeenCalled();
 actions.guard(next);actions.confirmDiscard();pending.reject(nativeError);
 await vi.waitFor(()=>expect(state.toast).toBe('busy'));
 expect(state.editor?.text).toBe('first unsaved text');expect(state.editorDiscard).toBeUndefined();expect(state.modal).toBe('discard');
 actions.confirmDiscard();await vi.waitFor(()=>expect(next).toHaveBeenCalledTimes(1));expect(discard).toHaveBeenCalledTimes(2);
});

it('R1-03 advancing the clock never unlocks an unresolved or unknown discard',async()=>{
 const {actions,state}=setup();vi.useFakeTimers();
 vi.stubGlobal('window',{setTimeout:globalThis.setTimeout.bind(globalThis),clearTimeout:globalThis.clearTimeout.bind(globalThis)});
 const pending=deferred();const discard=vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValue(pending.promise);
 actions.guard(vi.fn());actions.confirmDiscard();await vi.advanceTimersByTimeAsync(120_000);
 expect(state.editorDiscard?.phase).toBe('pending');actions.closeModal();expect(state.modal).toBe('discard');
 pending.reject(new Error('lost reply'));await vi.advanceTimersByTimeAsync(0);expect(state.editorDiscard?.phase).toBe('unknown');
 await vi.advanceTimersByTimeAsync(120_000);actions.closeModal();actions.confirmDiscard();
 expect(state.modal).toBe('discard');expect(state.editorDiscard?.phase).toBe('unknown');expect(discard).toHaveBeenCalledTimes(1);
});

it.each([new Error('transport disconnected'),'transport disconnected',{message:'busy'},{kind:'made_up',code:'x',title:'x',message:'x'}])('R1-03 unknown IPC outcome stays locked without retry or journal probing: %s',async error=>{
 const {actions,state,timers}=setup();const pending=deferred();const discard=vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValue(pending.promise);const open=vi.spyOn(tauriBackend,'editorOpen');
 actions.guard(vi.fn());actions.confirmDiscard();pending.reject(error);
 await vi.waitFor(()=>expect(state.editorDiscard?.phase).toBe('unknown'));
 for(const timer of [...timers.values()])timer.fn();actions.closeModal();actions.confirmDiscard();input().props.onChange({target:{value:'blocked'}});
 expect(state.modal).toBe('discard');expect(state.editor?.text).toBe('first unsaved text');expect(discard).toHaveBeenCalledTimes(1);expect(open).toHaveBeenCalledTimes(1);
});

it.each(['resolve','native-error','unknown'] as const)('R1-04 late %s cannot close or unlock a new workspace operation',async outcome=>{
 const {actions,state}=setup();const first=deferred(),second=deferred();const oldNext=vi.fn(),newNext=vi.fn();
 const discard=vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
 actions.guard(oldNext);actions.confirmDiscard();
 await vi.waitFor(()=>expect(discard).toHaveBeenCalledTimes(1));
 const replacement={...state,library:'/qa/new-library',backendMeta:{...state.backendMeta!,workspaceUuid:'new-workspace'},editor:{...state.editor!,skillUuid:'new-skill',text:'new dirty text'},modal:null,draft:{}};
 actions.replaceState(replacement,false);actions.guard(newNext);actions.confirmDiscard();const operation=replacement.editorDiscard;
 if(outcome==='resolve')first.resolve();else first.reject(outcome==='native-error'?nativeError:new Error('transport'));
 await Promise.resolve();await Promise.resolve();await Promise.resolve();
 expect(replacement.editorDiscard).toBe(operation);expect(operation?.phase).toBe('pending');expect(replacement.modal).toBe('discard');expect(replacement.editor?.text).toBe('new dirty text');expect(oldNext).not.toHaveBeenCalled();
 second.resolve();await vi.waitFor(()=>expect(newNext).toHaveBeenCalledTimes(1));expect(discard).toHaveBeenCalledTimes(2);
});

it('R1-05 the existing draft queue drains before discard; a newly opened editor can save again',async()=>{
 const {actions,state}=setup();const pending=deferred();const order:string[]=[];
 vi.mocked(tauriBackend.editorOpen).mockRestore();
 vi.mocked(invoke).mockImplementation((command)=>{
  order.push(command);
  if(command==='editor_save_draft'&&order.length===1)return pending.promise;
  if(command==='editor_open')return Promise.resolve({skill_uuid:'discard-skill',draft_text:'base',base_hash:'base',base_revision:1,dirty:false,updated_at:'qa'});
  return Promise.resolve(undefined);
 });
 const queued=tauriBackend.editorSaveDraft('discard-skill','first unsaved text');actions.guard(vi.fn());actions.confirmDiscard();
 await vi.waitFor(()=>expect(order).toEqual(['editor_save_draft']));pending.resolve();await queued;
 await vi.waitFor(()=>expect(state.editor).toBeNull());
 const fresh=await tauriBackend.editorOpen('discard-skill');state.editor={id:state.items[0].id,skillUuid:fresh.skill_uuid,mode:'edit',text:'new text',baseHash:fresh.base_hash};
 await tauriBackend.editorSaveDraft('discard-skill','new text');
 expect(order).toEqual(['editor_save_draft','editor_open','editor_discard_draft','editor_open','editor_save_draft']);
});

it.each(['workspace','text'] as const)('R1-05 a timer from the old %s cannot overwrite the current draft',async change=>{
 const {actions,state,timers}=setup();const save=vi.spyOn(tauriBackend,'editorSaveDraft').mockResolvedValue({skill_uuid:'discard-skill',base_hash:'base',base_revision:1,draft_text:'base',dirty:false,updated_at:'qa'});
 input().props.onChange({target:{value:'old timer text'}});
 const timer=[...timers.values()].find(t=>t.ms===400)!;
 if(change==='workspace')actions.replaceState({...state,library:'/qa/other',backendMeta:{...state.backendMeta!,workspaceUuid:'other'}},false);
 else state.editor!.text='newer editor text';
 timer.fn();await Promise.resolve();expect(save).not.toHaveBeenCalled();
});
