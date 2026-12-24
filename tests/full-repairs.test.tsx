import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import { AppProvider, useApp, type AppActions } from '../src/state/AppContext';
import * as App from '../src/state/AppContext';
import { createInitialAppState } from '../src/data/fixtures';
import { tauriBackend, type AppBootstrapDto } from '../src/services/tauri/tauriBackend';
import { Button } from '../src/components/common/FormControls';
import { useCoreModalContent } from '../src/components/modals/CoreModals';
import { SkillDetailPane } from '../src/components/pages/SkillDetailPane';
import { AgentsPage } from '../src/components/pages/AgentsPage';
import { useMarketplaceModalContent } from '../src/components/modals/MarketplaceModals';

afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });
function deferred<T>() { let resolve!:(v:T)=>void; let reject!:(e:unknown)=>void; const promise=new Promise<T>((a,b)=>{resolve=a;reject=b;});return {promise,resolve,reject}; }
function provider() {
  vi.stubGlobal('window',{setTimeout:()=>1,clearTimeout:()=>{}});
  let actions!:AppActions;const Capture=()=>{actions=useApp();return null;};
  renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);
  const state=actions.getRawState();state.library='/qa/library';
  state.backendMeta={workspaceUuid:'qa-repairs'} as NonNullable<typeof state.backendMeta>;
  return {actions,state};
}

it('RR-01 an invalid optional owner is rejected before progress, busy notification or task admission', async () => {
  const { actions, state } = provider(); actions.openModal('result', { title: 'Keep this' });
  state.toast = 'Current notification'; const draft = state.draft; const before = JSON.stringify(state);
  const task = vi.fn(async () => 'value');
  expect(await actions.runBackend(task, { refresh: false, progressTitle: 'Old progress', isCurrent: () => false })).toBeNull();
  expect(task).not.toHaveBeenCalled(); expect(state.draft).toBe(draft); expect(JSON.stringify(state)).toBe(before);
  expect(await actions.runBackend(task, { refresh: false, isCurrent: () => true })).toBe('value');
});

it.each(['resolve', 'reject'] as const)('RR-01 late %s after owner loss only closes its own progress and publishes no callbacks or toast', async outcome => {
  const { actions, state } = provider(); const pending = deferred<string>(); let current = true;
  const onSuccess = vi.fn(), onError = vi.fn();
  const running = actions.runBackend(() => pending.promise, { refresh: false, progressTitle: 'Old progress', toast: 'Old success', onSuccess, onError, isCurrent: () => current });
  expect(state.modal).toBe('progress'); current = false; state.toast = 'Current notification';
  if (outcome === 'resolve') pending.resolve('native accepted'); else pending.reject({ message: 'Old failure' });
  expect(await running).toBeNull(); expect(state.modal).toBeNull(); expect(state.toast).toBe('Current notification');
  expect(onSuccess).not.toHaveBeenCalled(); expect(onError).not.toHaveBeenCalled();
});

it('RR-01 late success preserves a replacement dialog even with the same progress title', async () => {
  const { actions, state } = provider(); const pending = deferred<string>(); let current = true;
  const running = actions.runBackend(() => pending.promise, { refresh: false, progressTitle: 'Same title', toast: 'Old success', isCurrent: () => current });
  actions.openModal('result', { title: 'Same title' }); const draft = state.draft; current = false;
  pending.resolve('native accepted'); expect(await running).toBeNull();
  expect(state.modal).toBe('result'); expect(state.draft).toBe(draft); expect(state.toast).not.toBe('Old success');
});

it('RR-01 a stale result cannot start success refresh, and checks ownership after an already-started readback', async () => {
  const { actions, state } = provider(); state.productionMode = true;
  let current = true; const completion = deferred<string>();
  const readback = deferred<Awaited<ReturnType<typeof tauriBackend.appReadState>>>();
  const read = vi.spyOn(tauriBackend, 'appReadState').mockReturnValue(readback.promise);
  const success = vi.fn();
  const first = actions.runBackend(() => completion.promise, { isCurrent: () => current, onSuccess: success, toast: 'Old success', progressTitle: 'Old progress' });
  current = false; completion.resolve('native accepted'); await Promise.resolve();
  expect(read).not.toHaveBeenCalled(); await first; expect(success).not.toHaveBeenCalled(); expect(state.modal).toBeNull();
  current = true;
  const second = actions.runBackend(async () => 'native accepted', { isCurrent: () => current, onSuccess: success, toast: 'Old success', progressTitle: 'Old progress' });
  await vi.waitFor(() => expect(read).toHaveBeenCalledOnce()); current = false;
  actions.openModal('result', { title: 'Current dialog' }); const draft = state.draft;
  readback.resolve({ workspace_uuid: 'qa-repairs', storage_root: '/qa/library', dataset_generation: 0, request_id: read.mock.calls[0][1], data: dto() });
  expect(await second).toBeNull(); expect(success).not.toHaveBeenCalled();
  expect(actions.getRawState().modal).toBe('result'); expect(actions.getRawState().draft).toBe(draft);
  expect(actions.getRawState().toast).not.toBe('Old success');
});

it.each([false, true])('RR-01 caller compatibility retains success callbacks, modal close, toast and return (predicate=%s)', async guarded => {
  const { actions, state } = provider(); const onSuccess = vi.fn();
  const value = await actions.runBackend(async () => 'acknowledged', { refresh: false, progressTitle: 'Valid progress', closeModal: true, toast: 'Saved', onSuccess, ...(guarded ? { isCurrent: () => true } : {}) });
  expect(value).toBe('acknowledged'); expect(onSuccess).toHaveBeenCalledExactlyOnceWith('acknowledged');
  expect(state.modal).toBeNull(); expect(state.toast).toBe('Saved');
});

it.each([false, true])('RR-01 caller compatibility preserves real error callbacks (predicate=%s)', async guarded => {
  const { actions, state } = provider(); const errors: unknown[] = [];
  const value = await actions.runBackend(async () => { throw { code: 'VALIDATION_FAILED', title: 'Invalid', message: 'Correct this field' }; }, {
    refresh: false, progressTitle: 'Valid progress', ...(guarded ? { isCurrent: () => true } : {}),
    onError: info => { errors.push(info); actions.openModal('error', info); },
  });
  expect(value).toBeNull(); expect(errors).toEqual([{ code: 'VALIDATION_FAILED', title: 'Invalid', message: 'Correct this field' }]);
  expect(state.modal).toBe('error'); expect(state.draft.message).toBe('Correct this field');
});
function findButton(node:React.ReactNode,label:string):React.ReactElement<{onClick:()=>void}>|undefined {
  for(const child of React.Children.toArray(node)) {
    if(!React.isValidElement<{label?:string;children?:React.ReactNode;onClick:()=>void}>(child))continue;
    if(child.type===Button&&child.props.label===label)return child;
    const found=findButton(child.props.children,label);if(found)return found;
  }
}

it('AG07 reset exits empty discovery and keeps the cached catalog and Library',()=>{
  const {actions,state}=provider();const catalog=state.mp.catalog;const items=state.items;
  Object.assign(state.mp,{discoveryActive:true,discovery:[],discoverySessionId:'old',q:'missing',selected:'old'});
  actions.mpResetFilter();expect(state.mp.discoveryActive).toBe(false);expect(state.mp.discoverySessionId).toBeUndefined();
  expect(state.mp.q).toBe('');expect(state.mp.catalog).toBe(catalog);expect(state.items).toBe(items);
});

it('AG08 Global root edit permits Project/unmanaged but blocks managed Global',()=>{
 for(const [scope,ownership,blocked] of [['Project','managed',false],['Global','unmanaged',false],['Global','managed',true]] as const) {
  const state=createInitialAppState();state.productionMode=true;const agent=state.agents[0];
  state.inst=[{...state.inst[0],agent:agent.n,scope,ownership}];state.draft={old:agent.n,name:agent.n,path:'/qa/new-root'};
  const runBackend=vi.fn();vi.spyOn(App,'useApp').mockReturnValue({state,update:(fn:(s:typeof state)=>void)=>fn(state),runBackend} as unknown as AppActions);
  let content:ReturnType<typeof useCoreModalContent>;const Shell=()=>{content=useCoreModalContent('agentEdit');return <>{content?.body}</>;};renderToStaticMarkup(<Shell/>);
  findButton(content!.foot,'Lưu')!.props.onClick();expect(runBackend).toHaveBeenCalledTimes(blocked?0:1);
  if(blocked)expect(state.draft.err).toContain('Gỡ các bản cài');
 }
});

it('LOW08 NOASSERTION preserves the update review gate in the UI',()=>{
 const state=createInitialAppState();state.productionMode=true;const p={...state.mp.catalog[0],risk:'none' as const,license:'NOASSERTION'};
 state.mp.catalog=[p];state.draft={key:p.key};
 vi.spyOn(App,'useApp').mockReturnValue({state,update:vi.fn()} as unknown as AppActions);
 const Shell=()=>{const content=useMarketplaceModalContent('mpUpdate');return <>{content?.body}{content?.foot}</>;};
 const html=renderToStaticMarkup(<Shell/>);expect(html).toContain('xem xét giấy phép');expect(html).toContain('disabled=""');
});

it('AG10 failed discard retains editor and recovery ownership; retry advances only once',async()=>{
  const {actions,state}=provider();state.productionMode=true;
  state.editor={id:state.items[0].id,skillUuid:'skill-qa',mode:'edit',text:'unsaved'};
  vi.spyOn(tauriBackend,'editorOpen').mockResolvedValue({skill_uuid:'skill-qa',base_hash:'base',base_revision:1,draft_text:'unsaved',dirty:true,updated_at:'qa'});
  const editor=state.editor;const next=vi.fn();actions.guard(next);
  const pending=deferred<void>();const discard=vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValueOnce(pending.promise).mockResolvedValue(undefined);
  actions.confirmDiscard();actions.confirmDiscard();await vi.waitFor(()=>expect(discard).toHaveBeenCalledTimes(1));
  pending.reject({kind:'conflict',code:'LIBRARY_BUSY',title:'Busy',message:'busy'});await vi.waitFor(()=>expect(state.toast).toBe('busy'));
  expect(state.editor).toBe(editor);expect(state.modal).toBe('discard');expect(next).not.toHaveBeenCalled();
  actions.confirmDiscard();await vi.waitFor(()=>expect(next).toHaveBeenCalledTimes(1));
  expect(state.editor).toBeNull();expect(discard).toHaveBeenCalledWith('skill-qa','qa-repairs',expect.objectContaining({workspace_uuid:'qa-repairs',storage_root:'/qa/library',session_id:expect.any(String)}));
});

it('AG09/10 a readback replacing AppState preserves the same discard owner, not a newer editor',async()=>{
  const {actions,state}=provider();state.productionMode=true;
  state.editor={id:state.items[0].id,skillUuid:'old',mode:'edit',text:'dirty'};
  const next=vi.fn();actions.guard(next);
  vi.spyOn(tauriBackend,'editorOpen').mockResolvedValue({skill_uuid:'old',base_hash:'base',base_revision:1,draft_text:'dirty',dirty:true,updated_at:'qa'});
  const replacement={...state,editor:{...state.editor}};actions.replaceState(replacement,false);
  const discard=vi.spyOn(tauriBackend,'editorDiscardDraft').mockResolvedValue(undefined);
  actions.confirmDiscard();await vi.waitFor(()=>expect(next).toHaveBeenCalledTimes(1));expect(replacement.editor).toBeNull();
  replacement.editor={id:state.items[0].id,skillUuid:'old',mode:'edit',text:'dirty'};actions.guard(next);
  replacement.editor={id:999,skillUuid:'new',mode:'edit',text:'new draft'};
  actions.confirmDiscard();expect(discard).toHaveBeenCalledTimes(1);expect(replacement.editor.skillUuid).toBe('new');
});

it('AG12 independent rows run, duplicate resource is visible and executes once',async()=>{
  const {actions,state}=provider();const first=deferred<string>();const second=deferred<string>();
  const a=vi.fn(()=>first.promise);const b=vi.fn(()=>second.promise);
  const one=actions.runBackend(a,{refresh:false,actionKey:'row:a'});
  const duplicate=actions.runBackend(a,{refresh:false,actionKey:'row:a'});
  const two=actions.runBackend(b,{refresh:false,actionKey:'row:b'});
  expect(a).toHaveBeenCalledTimes(1);expect(b).toHaveBeenCalledTimes(1);expect(state.toast).toContain('đang được xử lý');
  first.resolve('a');second.resolve('b');expect(await one).toBe('a');expect(await two).toBe('b');expect(await duplicate).toBeNull();
});

it('AG12 a late row failure never replaces a newly opened modal',async()=>{
  const {actions,state}=provider();const pending=deferred<void>();
  const task=actions.runBackend(()=>pending.promise,{refresh:false,actionKey:'row:a'});
  actions.openModal('result',{title:'New modal'});const draft=state.draft;
  pending.reject({message:'old failure'});await task;
  expect(state.modal).toBe('result');expect(state.draft).toBe(draft);
});

it('AG12 completing an independent row does not unlock an unfinished modal action',async()=>{
 const {actions}=provider();const modal=deferred<void>();const row=deferred<void>();
 const task=vi.fn(()=>modal.promise);const first=actions.runBackend(task,{refresh:false});
 const other=actions.runBackend(()=>row.promise,{refresh:false,actionKey:'independent'});
 row.resolve();await other;
 expect(await actions.runBackend(task,{refresh:false})).toBeNull();expect(task).toHaveBeenCalledTimes(1);
 modal.resolve();await first;
});

it('LOW09 validation text does not block resubmitting corrected existing form data',()=>{
 const state=createInitialAppState();state.productionMode=true;
 state.backendMeta={workspaceUuid:'form-qa'} as NonNullable<typeof state.backendMeta>;
 state.draft={mode:'add',name:'',workspaceUuid:'form-qa'};const runBackend=vi.fn();
 vi.spyOn(App,'useApp').mockReturnValue({state,runBackend,update:(fn:(s:typeof state)=>void)=>fn(state)} as unknown as AppActions);
 let content:ReturnType<typeof useCoreModalContent>;const Shell=()=>{content=useCoreModalContent('group');return <>{content?.body}</>;};renderToStaticMarkup(<Shell/>);
 findButton(content!.foot,'Lưu')!.props.onClick();expect(state.draft.err).toContain('Tên nhóm trống');
 state.draft.name='Corrected QA group';renderToStaticMarkup(<Shell/>);
 findButton(content!.foot,'Lưu')!.props.onClick();expect(runBackend).toHaveBeenCalledOnce();
});

function dto():AppBootstrapDto {
 return {workspace_uuid:'qa-repairs',storage_root:'/qa/library',lang:'Tiếng Việt',watch_enabled:false,groups:[],skills:[],trash:[],agents:[],installations:[],scan_roots:[],last_scan:null,catalog_repos:[],catalog_entries:[],sync_connection:{connected:false,name:'',folder_path:'',state:'disconnected',status:'Disconnected',auto_sync:false,paused:true,device_uuid:'qa-device',device_name:'QA',dataset_epoch:1,remote_skill_count:0,conflict_backup_count:0,needs_first_setup:false,workspace_switched_store:false},device_profiles:[],conflict_backups:[],pending_draft:null,logs:[],capabilities:{}};
}
it('AG11 closing connect during readback does not reopen cloudFirst',async()=>{
 const {actions,state}=provider();state.productionMode=true;actions.openModal('cloudConnect');
 vi.spyOn(tauriBackend,'pickDirectory').mockResolvedValue('/qa/sync');
 vi.spyOn(tauriBackend,'syncFolderConnect').mockResolvedValue(dto().sync_connection);
 const pending=deferred<Awaited<ReturnType<typeof tauriBackend.appReadState>>>();
 const read=vi.spyOn(tauriBackend,'appReadState').mockReturnValue(pending.promise);
 actions.cloudConnect(false);await vi.waitFor(()=>expect(read).toHaveBeenCalledOnce());
 actions.closeModal();actions.openModal('result',{title:'Keep this'});
 pending.resolve({workspace_uuid:'qa-repairs',storage_root:'/qa/library',dataset_generation:0,request_id:read.mock.calls[0][1],data:dto()});
 await new Promise(resolve=>setTimeout(resolve,10));
 expect(actions.getRawState().modal).toBe('result');
});

it('LOW07 ignores an old file preview after selecting a different skill',async()=>{
 const state=createInitialAppState();state.productionMode=true;state.detail=state.items[0].id;
 state.items[0].uuid='qa-file';state.items[0].files=['tool.py'];
 const openModal=vi.fn();const pending=deferred<Awaited<ReturnType<typeof tauriBackend.skillReadFilePreview>>>();
 vi.spyOn(tauriBackend,'skillReadFilePreview').mockReturnValue(pending.promise);
 vi.spyOn(App,'useApp').mockReturnValue({state,getRawState:()=>state,openModal,update:vi.fn()} as unknown as AppActions);
 let tree:React.ReactNode;const Shell=()=>{tree=SkillDetailPane({}) as React.ReactNode;return tree;};renderToStaticMarkup(<Shell/>);
 findButton(tree,'tool.py')!.props.onClick();state.detail=state.items[1].id;
 pending.resolve({content:'old file',is_binary:false,truncated:false,redacted:false} as Awaited<ReturnType<typeof tauriBackend.skillReadFilePreview>>);
 await Promise.resolve();await Promise.resolve();expect(openModal).not.toHaveBeenCalled();
});

it('LOW06 reports discovery failure using the existing notification flow',async()=>{
 const state=createInitialAppState();state.productionMode=true;state.agent=null;
 const notify=vi.fn();vi.spyOn(tauriBackend,'agentsDiscover').mockRejectedValue({message:'Discovery failed'});
 vi.spyOn(App,'useApp').mockReturnValue({state,notify,update:vi.fn()} as unknown as AppActions);
 let tree:React.ReactNode;const Shell=()=>{tree=AgentsPage({}) as React.ReactNode;return tree;};renderToStaticMarkup(<Shell/>);
 findButton(tree,'Phát hiện ứng dụng')!.props.onClick();await vi.waitFor(()=>expect(notify).toHaveBeenCalledWith('Discovery failed'));
});
