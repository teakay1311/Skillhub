import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import * as App from '../src/state/AppContext';
import { AppProvider, useApp, type AppActions } from '../src/state/AppContext';
import { SkillEditorView } from '../src/components/pages/SkillEditorView';
import { useCoreModalContent } from '../src/components/modals/CoreModals';
import { Button } from '../src/components/common/FormControls';
import { editorSession } from '../src/services/tauri/editorSession';
import { tauriBackend, type EditorDraftDto, type EditorCommitResultDto, type SkillDto } from '../src/services/tauri/tauriBackend';

afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals();});
function deferred<T>() {let resolve!:(v:T)=>void,reject!:(e:unknown)=>void;const promise=new Promise<T>((a,b)=>{resolve=a;reject=b;});return {promise,resolve,reject};}
function find(node:React.ReactNode,predicate:(n:React.ReactElement<any>)=>boolean):any {
  for(const n of React.Children.toArray(node)){if(!React.isValidElement<any>(n))continue;if(predicate(n))return n;const child=find((n.props as {children?:React.ReactNode}).children,predicate);if(child)return child;}
}
function editorTree() {let tree:React.ReactNode;function Editor(){tree=SkillEditorView({}) as React.ReactNode;return tree;}renderToStaticMarkup(<Editor/>);return tree;}
function save(){find(editorTree(),n=>n.type===Button&&n.props.label==='Lưu').props.onClick();}
function type(text:string){find(editorTree(),n=>n.type==='textarea').props.onChange({target:{value:text}});}

function setup() {
  const timers=new Map<number,()=>void>();let timerId=0;
  vi.stubGlobal('window',{setTimeout:(f:()=>void)=>{timers.set(++timerId,f);return timerId;},clearTimeout:(id:number)=>timers.delete(id)});
  let actions!:AppActions;function Capture(){actions=useApp();return null;}renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);
  const state=actions.getRawState(),item=state.items[0];item.uuid='session-skill';item.md='BASE';item.packageHash='a'.repeat(64);
  state.productionMode=true;state.library='/qa/'+crypto.randomUUID();
  state.backendMeta={workspaceUuid:'editor-qa',idBySkillUuid:{'session-skill':item.id},skillUuidById:{[item.id]:'session-skill'},groupUuidByName:{},groupsByUuid:{}} as any;
  state.editor={id:item.id,skillUuid:item.uuid,baseHash:item.packageHash,mode:'edit',text:'A'};
  vi.spyOn(App,'useApp').mockImplementation(()=>({...actions,state:actions.getRawState()}));
  let skill={skill_uuid:item.uuid,display_name:item.n,description:item.d,group_uuid:'group',group_name:'Chưa phân nhóm',slug:'session-skill',package_hash:item.packageHash,skill_md:'BASE',files:['SKILL.md','resource.txt'],installed_agents:[],status:'ok',revision:1,state:'active',safety_status:'valid',byte_size:4,file_count:2,created_at:'2026-12-21T00:00:00Z',updated_at:'2026-12-21T00:00:00Z'} as SkillDto;
  let journal:EditorDraftDto={skill_uuid:item.uuid,base_hash:item.packageHash,base_revision:1,draft_text:'BASE',dirty:false,updated_at:'0'};
  let revision=0;let receipt:EditorCommitResultDto|null=null;
  const gate=deferred<EditorCommitResultDto>();
  vi.spyOn(tauriBackend,'editorOpen').mockImplementation(async()=>({...journal}));
  const write=vi.spyOn(tauriBackend,'editorSaveDraft').mockImplementation(async(_id,text,dirty)=>{journal={...journal,draft_text:text,dirty:dirty??true,updated_at:String(++revision)};return {...journal};});
  const complete=(result:EditorCommitResultDto)=>{
    if(result.skill){skill=result.skill;journal={...journal,base_hash:skill.package_hash,base_revision:skill.revision,draft_text:skill.skill_md,dirty:false,updated_at:String(++revision)};}
    receipt=result;return result;
  };
  const commit=vi.spyOn(tauriBackend,'editorCommit').mockImplementation(async()=>complete(await gate.promise));
  const read=vi.spyOn(tauriBackend,'editorReadDraft').mockImplementation(async()=>({skill,draft:{...journal},receipt}));
  vi.spyOn(tauriBackend,'editorDiscardDraft').mockResolvedValue(undefined);
  const connection={configured:false,state:'anonymous',generation:0};vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(connection);
  vi.spyOn(tauriBackend,'appReadState').mockImplementation(async(_sections,id)=>({workspace_uuid:'editor-qa',storage_root:state.library,dataset_generation:0,request_id:id,data:{workspace_uuid:'editor-qa',storage_root:state.library,lang:'Tiếng Việt',watch_enabled:false,groups:[],skills:[skill],trash:[],agents:[],installations:[],scan_roots:[],last_scan:null,catalog_repos:[],catalog_entries:[],sync_connection:{connected:false,name:'',folder_path:'',state:'disconnected',status:'Disconnected',auto_sync:false,paused:true,device_uuid:'qa',device_name:'QA',dataset_epoch:1,remote_skill_count:0,conflict_backup_count:0,needs_first_setup:false,workspace_switched_store:false},device_profiles:[],conflict_backups:[],pending_draft:journal.dirty?journal:null,logs:[],capabilities:{},github_connection:connection}} as any));
  return {actions,state,timers,gate,commit,write,read,complete,getJournal:()=>journal,result:(text='A')=>({outcome:'saved',skill:{...skill,skill_md:text,package_hash:(text==='A'?'b':'c').repeat(64),revision:skill.revision+1}} as EditorCommitResultDto)};
}

it.each([false,true])('F01 saves the submitted snapshot and preserves later typing=%s',async typing=>{
  const q=setup();save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());
  if(typing){type('B');for(const f of [...q.timers.values()])f();}
  expect(q.commit.mock.calls[0][0].draftText).toBe('A');expect(q.write).toHaveBeenCalledTimes(1);
  q.gate.resolve(q.result());await vi.waitFor(()=>expect(q.actions.getRawState().editor?.savePending).toBe(false));
  const e=q.actions.getRawState().editor!;
  expect(e.text).toBe(typing?'B':'A');expect(e.mode).toBe(typing?'edit':'view');expect(e.baseHash).toBe('b'.repeat(64));
  expect(q.getJournal()).toMatchObject({draft_text:typing?'B':'A',dirty:typing,base_hash:'b'.repeat(64)});
  if(typing){q.actions.guard(()=>q.actions.nav('marketplace'));expect(q.actions.getRawState().modal).toBe('discard');}
});
it('F01 the next save uses the acknowledged base and retains UUID, group and resources',async()=>{
  const q=setup();save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());type('B');q.gate.resolve(q.result());
  await vi.waitFor(()=>expect(q.actions.getRawState().editor?.savePending).toBe(false));
  q.commit.mockImplementationOnce(async args=>{expect(args.baseHash).toBe('b'.repeat(64));const result=q.result('B');q.read.mockResolvedValueOnce({skill:result.skill!,draft:{...q.getJournal(),draft_text:'B',dirty:false,base_hash:result.skill!.package_hash,base_revision:result.skill!.revision},receipt:result});return result;});
  save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledTimes(2));await vi.waitFor(()=>expect(q.actions.getRawState().editor?.mode).toBe('view'));
  expect(q.commit.mock.calls[1][0]).toMatchObject({skillUuid:'session-skill',draftText:'B',baseHash:'b'.repeat(64)});
});
it('F01 a successful commit is applied before a failed UI readback',async()=>{
  const q=setup();vi.mocked(tauriBackend.appReadState).mockRejectedValue(new Error('readback failed'));
  save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());type('B');q.gate.resolve(q.result());
  await vi.waitFor(()=>expect(q.actions.getRawState().modal).toBe('error'));
  expect(q.actions.getRawState().editor).toMatchObject({text:'B',mode:'edit',baseHash:'b'.repeat(64)});
  expect(q.getJournal()).toMatchObject({draft_text:'B',dirty:true,base_hash:'b'.repeat(64)});expect(q.commit).toHaveBeenCalledOnce();
});
it('F01 a failed journal read after acknowledged commit is reconciled before the next save',async()=>{
  const q=setup();q.read.mockRejectedValueOnce(new Error('journal reply lost'));
  save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());type('B');q.gate.resolve(q.result());
  await vi.waitFor(()=>expect(q.actions.getRawState().editor?.savePending).toBe(false));
  expect(q.actions.getRawState().editor).toMatchObject({text:'B',mode:'edit',baseHash:'b'.repeat(64),saveUnknown:true});
  q.commit.mockImplementationOnce(async args=>{expect(args.baseHash).toBe('b'.repeat(64));return q.complete(q.result('B'));});
  const session=editorSession(q.actions.getRawState(),q.actions.getRawState);
  await session.save('B');expect(q.commit).toHaveBeenCalledTimes(2);
  expect(q.getJournal()).toMatchObject({draft_text:'B',dirty:false,base_hash:'c'.repeat(64)});
});
it('F01 an unknown commit without its receipt keeps the draft and never retries blindly',async()=>{
  const q=setup();save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());type('B');q.gate.reject(new Error('IPC reply lost'));
  await vi.waitFor(()=>expect(q.actions.getRawState().editor?.saveUnknown).toBe(true));
  await vi.waitFor(()=>expect(q.actions.getRawState().editor?.savePending).toBe(false));
  expect(q.actions.getRawState().editor).toMatchObject({text:'B',mode:'edit'});
  const session=editorSession(q.actions.getRawState(),q.actions.getRawState);
  await expect(session.save('B')).rejects.toThrow('Chưa xác định');expect(q.commit).toHaveBeenCalledOnce();
});
it('F01 discard drains an in-flight commit and prevents queued timers from resurrecting a journal',async()=>{
  const q=setup();save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());type('B');const timers=[...q.timers.values()];
  q.actions.guard(()=>q.actions.nav('marketplace'));q.actions.confirmDiscard();
  q.gate.resolve(q.result());await vi.waitFor(()=>expect(q.actions.getRawState().editor).toBeNull());
  const writes=q.write.mock.calls.length;for(const f of timers)f();await Promise.resolve();await Promise.resolve();
  expect(q.write).toHaveBeenCalledTimes(writes);expect(tauriBackend.editorDiscardDraft).toHaveBeenCalledOnce();expect(q.actions.getRawState().page).toBe('marketplace');
});
it('F01 an old workspace completion cannot change a replacement editor',async()=>{
  const q=setup();save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());
  q.actions.replaceState({...q.state,library:'/qa/replacement',editor:{id:99,skillUuid:'other',mode:'edit',text:'NEW OWNER'}},false);
  q.gate.resolve(q.result());await Promise.resolve();await Promise.resolve();await Promise.resolve();
  expect(q.actions.getRawState().editor).toMatchObject({id:99,text:'NEW OWNER',mode:'edit'});
});
it('F01 a lost reply is reconciled using its matching native receipt, without recommitting',async()=>{
  const q=setup();q.commit.mockImplementationOnce(async()=>{q.complete(await q.gate.promise);throw new Error('reply lost after commit');});
  save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());type('B');q.gate.resolve(q.result());
  await vi.waitFor(()=>expect(q.actions.getRawState().editor?.savePending).toBe(false));
  expect(q.commit).toHaveBeenCalledOnce();expect(q.read.mock.calls[0][1].operation_id).toBe(q.commit.mock.calls[0][0].context?.operation_id);
  expect(q.actions.getRawState().editor).toMatchObject({text:'B',baseHash:'b'.repeat(64),mode:'edit',saveUnknown:false});
  expect(q.getJournal()).toMatchObject({draft_text:'B',dirty:true,base_hash:'b'.repeat(64)});
});
it('F01 typing C while B is being journaled preserves the latest text and base',async()=>{
  const q=setup();save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());
  const nativeWrite=q.write.getMockImplementation()!,journalGate=deferred<void>();
  q.write.mockImplementationOnce(async(...args)=>{await journalGate.promise;return nativeWrite(...args);});
  type('B');q.gate.resolve(q.result());await vi.waitFor(()=>expect(q.write).toHaveBeenCalledTimes(2));
  type('C');journalGate.resolve();await vi.waitFor(()=>expect(q.actions.getRawState().editor?.savePending).toBe(false));
  expect(q.getJournal()).toMatchObject({draft_text:'C',dirty:true,base_hash:'b'.repeat(64)});
  expect(q.actions.getRawState().editor).toMatchObject({text:'C',mode:'edit'});
});
it('F01 conflict presents the newest text and preserves the original pinned base',async()=>{
  const q=setup();save();await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());type('B');
  q.gate.resolve({outcome:'conflict',base_hash:'a'.repeat(64),current_hash:'d'.repeat(64),reason:'writer changed'});
  await vi.waitFor(()=>expect(q.actions.getRawState().draft.caller).toBe('editor'));
  expect(q.actions.getRawState().draft).toMatchObject({editorDraftText:'B',editorBaseHash:'a'.repeat(64)});
  expect(q.getJournal()).toMatchObject({draft_text:'B',dirty:true,base_hash:'a'.repeat(64)});
});

it('F01 keep-separate reconciles a lost receipt without creating a second Skill',async()=>{
  const q=setup();const result=q.result('B');result.skill!.skill_uuid='independent-skill';
  q.commit.mockImplementationOnce(async()=>{throw new Error('reply lost');});
  q.read.mockResolvedValue({draft:null,skill:null,receipt:result});
  const session=editorSession(q.actions.getRawState(),q.actions.getRawState);
  expect(await session.save('B',true)).toEqual(result);
  expect(q.commit).toHaveBeenCalledOnce();
  await session.discard();expect(tauriBackend.editorDiscardDraft).not.toHaveBeenCalled();
});

it('F01 keep-separate closes the original editor before failed readback',async()=>{
  const q=setup();q.state.draft={caller:'editor',editorSkillUuid:'session-skill',choice:2,stage:'conflict'};
  vi.mocked(tauriBackend.appReadState).mockRejectedValue(new Error('readback failed'));
  let foot:React.ReactNode;function Modal(){foot=useCoreModalContent('import')?.foot;return null;}
  renderToStaticMarkup(<Modal/>);find(foot,n=>n.type===Button&&n.props.label==='Xác nhận').props.onClick();
  await vi.waitFor(()=>expect(q.commit).toHaveBeenCalledOnce());
  const result=q.result();result.skill!.skill_uuid='independent-skill';q.gate.resolve(result);
  await vi.waitFor(()=>expect(q.actions.getRawState().modal).toBe('error'));
  expect(q.actions.getRawState().editor).toBeNull();expect(q.commit).toHaveBeenCalledOnce();
});

// R02 observes the real runner promises: the button handler itself returns void.
async function r02Bounded<T>(promise: Promise<T>, phase: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([promise, new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error(`R02 timeout: ${phase}`)), 2000);
    })]);
  } finally { clearTimeout(timer); }
}
function r02Setup() {
  const q = setup();
  q.state.editor!.mode = 'view'; q.state.editor!.text = 'BASE';
  const flights: Promise<unknown>[] = [];
  const events: string[] = [];
  const releases: (() => void)[] = [() => q.gate.resolve(q.result())];
  const runBackend: AppActions['runBackend'] = (task, opts) => {
    const id = flights.length; let admitted = false;
    const job = q.actions.runBackend(() => {
      admitted = true; events.push(`runner-${id}:admitted`); return task();
    }, opts);
    if (!admitted) events.push(`runner-${id}:denied`);
    void job.then(() => events.push(`runner-${id}:completed`), () => events.push(`runner-${id}:rejected`));
    flights.push(job); return job;
  };
  vi.mocked(App.useApp).mockImplementation(() => ({...q.actions, state:q.actions.getRawState(), runBackend}));
  const open = vi.mocked(tauriBackend.editorOpen);
  function delayOpen() {
    const gate = deferred<EditorDraftDto>();
    let pending = true;
    const resolve = (value: EditorDraftDto) => { if (pending) { pending=false; events.push('native:resolve'); gate.resolve(value); } };
    const reject = (error: unknown) => { if (pending) { pending=false; events.push('native:reject'); gate.reject(error); } };
    // Observe rejection before the controlled error is released; the real task still handles it.
    void gate.promise.catch(() => {});
    releases.push(() => resolve({...q.getJournal()}));
    open.mockImplementationOnce(() => { events.push('native:pending'); return gate.promise; });
    return {promise:gate.promise, resolve, reject};
  }
  function holdRunner() {
    const gate = deferred<void>(); releases.push(() => gate.resolve());
    void runBackend(() => gate.promise, {refresh:false}); return gate;
  }
  const drain = () => r02Bounded(Promise.all(flights), 'runner completion');
  function click() {
    const button = find(editorTree(), n => n.type === Button && n.props.label === 'Chỉnh sửa');
    expect(button.props.disabled).toBeFalsy(); events.push('ui:click'); button.props.onClick();
  }
  const ready = () => vi.waitFor(() => expect(open).toHaveBeenCalledOnce(), {timeout:2000, interval:10});
  const data = () => JSON.stringify({items:q.actions.getRawState().items, installs:q.actions.getRawState().inst, journal:q.getJournal()});
  function noWrites() {
    expect(q.write).not.toHaveBeenCalled(); expect(q.commit).not.toHaveBeenCalled();
    expect(tauriBackend.editorDiscardDraft).not.toHaveBeenCalled();
  }
  async function cleanup() {
    try { for (const release of releases) release(); await drain(); }
    finally { q.timers.clear(); console.log('R02-TRACE', JSON.stringify(events)); }
  }
  return {...q, open, delayOpen, holdRunner, drain, click, ready, data, noWrites, cleanup, note:(event:string)=>events.push(event)};
}
async function withR02(run: (q: ReturnType<typeof r02Setup>) => Promise<void>) {
  const q = r02Setup();
  try { await run(q); } finally { await q.cleanup(); }
}

it.each([1,2,3])('R02-01 %s clicks during pending open retain one admitted session', async clicks => {
  await withR02(async q => {
    const gate = q.delayOpen(), before = q.data();
    q.click(); await q.ready(); const token = q.actions.getRawState().editor!.sessionId;
    for (let i=1; i<clicks; i++) q.click();
    const pendingToken = q.actions.getRawState().editor!.sessionId;
    gate.resolve({...q.getJournal()}); await q.drain();
    console.log('R02-01', JSON.stringify({clicks, nativeCalls:q.open.mock.calls.length, token, pendingToken, mode:q.actions.getRawState().editor?.mode, modal:q.actions.getRawState().modal}));
    expect(pendingToken).toBe(token); expect(q.open).toHaveBeenCalledOnce();
    expect(q.actions.getRawState().editor?.mode).toBe('edit');
    expect(q.actions.getRawState().modal).not.toBe('error'); expect(q.data()).toBe(before); q.noWrites();
  });
}, 10000);

it('R02-02 denied same-origin open never changes a token and can open after the owner finishes', async () => {
  await withR02(async q => {
    const blocker = q.holdRunner(), before = q.data(), token = q.actions.getRawState().editor!.sessionId;
    q.click(); expect(q.open).not.toHaveBeenCalled();
    expect(q.actions.getRawState().editor!.sessionId).toBe(token);
    blocker.resolve(); await q.drain();
    const gate = q.delayOpen(); q.click(); await q.ready(); gate.resolve({...q.getJournal()}); await q.drain();
    expect(q.actions.getRawState().editor?.mode).toBe('edit'); expect(q.data()).toBe(before); q.noWrites();
  });
}, 10000);

it.each(['native','transport'])('R02-03 current-owner %s open failure remains visible and permits retry', async kind => {
  await withR02(async q => {
    const before = q.data(), gate = q.delayOpen(); q.click(); await q.ready();
    gate.reject(kind === 'native' ? {kind:'permission_denied',code:'QA_DENIED',title:'QA open error',message:'QA open failed'} : new Error('QA open failed'));
    await q.drain();
    expect(q.actions.getRawState().modal).toBe('error');
    expect(q.actions.getRawState().draft.message).toContain('QA open failed');
    expect(q.actions.getRawState().editor).toMatchObject({mode:'view',text:'BASE'});
    q.actions.closeModal(); q.open.mockResolvedValueOnce({...q.getJournal()}); q.click(); await q.drain();
    expect(q.open).toHaveBeenCalledTimes(2); expect(q.actions.getRawState().editor?.mode).toBe('edit');
    expect(q.actions.getRawState().modal).not.toBe('error'); expect(q.data()).toBe(before); q.noWrites();
  });
}, 10000);

const r02Owners = ['skill','root','workspace','closed','reopened'].flatMap(change => ['resolve','reject'].map(outcome => [change,outcome] as const));
it.each(r02Owners)('R02-04 old %s owner %s completion cannot alter or report errors on a replacement', async (change,outcome) => {
  await withR02(async q => {
    const gate = q.delayOpen(), before = q.data(); q.click(); await q.ready();
    const current = q.actions.getRawState();
    const next = {...current, editor:current.editor ? {...current.editor,text:'NEW OWNER'} : null};
    if (change === 'skill') next.editor = {...next.editor!,id:999,skillUuid:'other',sessionId:crypto.randomUUID()};
    if (change === 'root') next.library = '/qa/replacement-'+crypto.randomUUID();
    if (change === 'workspace') next.backendMeta = {...next.backendMeta!,workspaceUuid:'other-workspace'};
    if (change === 'closed') next.editor = null;
    if (change === 'reopened') next.editor = {...next.editor!,sessionId:undefined};
    q.actions.replaceState(next,false);
    q.note(`owner:changed-${change}`);
    const owner = JSON.stringify(q.actions.getRawState().editor);
    if (outcome === 'resolve') gate.resolve({...q.getJournal()}); else gate.reject(new Error('OLD OWNER ERROR'));
    await q.drain();
    expect(JSON.stringify(q.actions.getRawState().editor)).toBe(owner);
    expect(q.actions.getRawState().modal).not.toBe('error'); expect(q.data()).toBe(before); q.noWrites();
    console.log('R02-04', JSON.stringify({change,outcome,nativeCalls:q.open.mock.calls.length,ownerUnchanged:true,modal:q.actions.getRawState().modal}));
  });
}, 10000);

it('R02-05 a refreshed state object preserving the active token and draft origin receives completion', async () => {
  await withR02(async q => {
    const gate = q.delayOpen(), before = q.data(); q.click(); await q.ready();
    const current = q.actions.getRawState(), old = current.editor;
    q.actions.replaceState({...current,editor:{...current.editor!}},false);
    q.note('owner:valid-refresh');
    expect(q.actions.getRawState().editor).not.toBe(old);
    gate.resolve({...q.getJournal()}); await q.drain();
    expect(q.actions.getRawState().editor).toMatchObject({mode:'edit',sessionId:old!.sessionId});
    expect(q.actions.getRawState().modal).not.toBe('error'); expect(q.data()).toBe(before); q.noWrites();
  });
}, 10000);

it('R02-06 dirty recovery retains its text and base without rebasing or writing through duplicate opens', async () => {
  await withR02(async q => {
    Object.assign(q.getJournal(), {draft_text:'RECOVERED B',base_hash:'d'.repeat(64),base_revision:7,dirty:true});
    const gate = q.delayOpen(), before = q.data(); q.click(); await q.ready(); q.click(); q.click();
    gate.resolve({...q.getJournal()}); await q.drain();
    expect(q.actions.getRawState().editor).toMatchObject({mode:'edit',text:'RECOVERED B',baseHash:'d'.repeat(64)});
    expect(q.getJournal()).toMatchObject({draft_text:'RECOVERED B',base_revision:7,dirty:true});
    expect(q.open).toHaveBeenCalledOnce(); expect(q.actions.getRawState().modal).not.toBe('error');
    expect(q.data()).toBe(before); q.noWrites();
  });
}, 10000);
