import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {afterEach,expect,it,vi} from 'vitest';
const lifecycle=vi.hoisted(()=>({effects:[] as Array<()=>unknown>,refs:[] as Array<{current:unknown}>,cursor:0,retain:false}));
vi.mock('react',async original=>{
 const actual=await original<typeof import('react')>();
 return {...actual,useEffect:(fn:()=>unknown)=>lifecycle.effects.push(fn),useRef:(initial:unknown)=>{
  if(!lifecycle.retain)return actual.useRef(initial);
  const id=lifecycle.cursor++;return lifecycle.refs[id]??(lifecycle.refs[id]={current:initial});
 }};
});
vi.mock('@tauri-apps/api/webview',()=>({getCurrentWebview:()=>({onDragDropEvent:async()=>()=>{}})}));
import * as Context from '../src/state/AppContext';
import {AppProvider,type AppActions} from '../src/state/AppContext';
import {GitHubConnectionSettings} from '../src/components/pages/GitHubConnectionSettings';
import {tauriBackend,type GitHubConnectionStatus} from '../src/services/tauri/tauriBackend';
import {refreshMarketplaceCatalog} from '../src/services/tauri/catalogService';
import type {AppBootstrapDto} from '../src/services/tauri/tauriBackend';

afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals();lifecycle.refs=[];lifecycle.effects=[];lifecycle.retain=false;});
const status=(state='anonymous',generation=1):GitHubConnectionStatus=>({configured:true,state,generation});
let rerenderProvider!:()=>void;
function setup(){
 lifecycle.refs=[];lifecycle.effects=[];
 vi.stubGlobal('window',{setTimeout:()=>1,clearTimeout:()=>{}});
 let app!:AppActions;function Capture(){app=React.useContext(Context.AppContext)!;return null;}
 rerenderProvider=()=>{lifecycle.cursor=0;lifecycle.retain=true;renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);lifecycle.retain=false;};rerenderProvider();
 vi.spyOn(Context,'useApp').mockImplementation(()=>({...app,state:app.getRawState()}));return app;
}
async function boot(app:AppActions,initial?:AppBootstrapDto,reconcile=true){
 vi.stubGlobal('window',{__TAURI_INTERNALS__:{},location:{search:''},setTimeout:()=>1,clearTimeout:()=>{}});
 vi.spyOn(tauriBackend,'appReadState').mockImplementation(async(_sections,id)=>{
  const snapshot=initial??dto(app.getRawState().githubConnection??status());
  return {request_id:id,dataset_generation:1,workspace_uuid:snapshot.workspace_uuid,storage_root:snapshot.storage_root,data:snapshot};
 });
 let handlers!:Parameters<typeof tauriBackend.subscribeEvents>[0];
 vi.spyOn(tauriBackend,'subscribeEvents').mockImplementation(async value=>{handlers=value;return [];});
 const effect=lifecycle.effects.find(fn=>fn.toString().includes('subscribeEvents'));expect(effect).toBeDefined();
 const cleanup=effect!() as ()=>void;
 await vi.waitFor(()=>expect(handlers).toBeDefined());if(reconcile)await app.refreshGitHubStatus();
 return {handlers,cleanup};
}
function deferred<T>() {let resolve!:(v:T)=>void,reject!:(e:unknown)=>void;const promise=new Promise<T>((a,b)=>{resolve=a;reject=b;});return {promise,resolve,reject};}
function dto(github:GitHubConnectionStatus,root='/qa/auth-library'):AppBootstrapDto {
 return {workspace_uuid:root,storage_root:root,lang:'vi',watch_enabled:false,groups:[],skills:[],trash:[],agents:[],installations:[],scan_roots:[],catalog_repos:[],catalog_entries:[],sync_connection:{connected:false,name:'',folder_path:'',state:'disconnected',status:'',auto_sync:false,paused:false,device_uuid:'qa-device',device_name:'QA',dataset_epoch:1,remote_skill_count:0,conflict_backup_count:0,needs_first_setup:false,workspace_switched_store:false},device_profiles:[],conflict_backups:[],logs:[],capabilities:{},github_connection:github};
}
it('GH-01 remounting settings with native connecting preserves the cancel control',()=>{
 const app=setup();app.getRawState().githubConnection=status('connecting');
 const first=renderToStaticMarkup(<GitHubConnectionSettings/>);
 const remounted=renderToStaticMarkup(<GitHubConnectionSettings/>);
 expect(first).toContain('Hủy đăng nhập');expect(remounted).toContain('Hủy đăng nhập');
 expect(remounted).not.toMatch(/>Kết nối GitHub<\/button>/);
});

it('GH-04/08 coalesces hints and drops an old same-generation read',async()=>{
 const app=setup(),old=deferred<GitHubConnectionStatus>(),fresh=deferred<GitHubConnectionStatus>();
 app.getRawState().githubConnection=status('connecting',3);
 const read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockReturnValueOnce(old.promise).mockReturnValueOnce(fresh.promise);
 const first=app.refreshGitHubStatus();for(let i=0;i<12;i++)void app.refreshGitHubStatus();
 expect(read).toHaveBeenCalledTimes(1);old.resolve(status('connecting',3));
 await vi.waitFor(()=>expect(read).toHaveBeenCalledTimes(2));expect(app.getRawState().githubConnection?.state).toBe('connecting');
 fresh.resolve(status('reconnect',3));await first;expect(read).toHaveBeenCalledTimes(2);expect(app.getRawState().githubConnection?.state).toBe('reconnect');
});

it('GH-03/08 a read failure retains confirmed status and does not retry itself',async()=>{
 const app=setup();const read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValueOnce(status('connecting',4)).mockRejectedValueOnce(new Error('IPC lost'));
 await app.refreshGitHubStatus();await app.refreshGitHubStatus();await Promise.resolve();
 expect(read).toHaveBeenCalledTimes(2);expect(app.getRawState().githubConnection?.state).toBe('connecting');
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('Hủy đăng nhập');
});

it.each(['reconnect','connected','anonymous'])('GH-02 command completion reconciles native %s instead of its stale payload',async terminal=>{
 const app=setup(),connect=deferred<GitHubConnectionStatus>();
 const read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('anonymous',2));await app.refreshGitHubStatus();
 read.mockResolvedValueOnce(status('connecting',2)).mockResolvedValue(status(terminal,2));
 const start=vi.spyOn(tauriBackend,'githubConnect').mockReturnValue(connect.promise);
 const request=app.runGitHubAction('connect');await app.refreshGitHubStatus();
 await app.runGitHubAction('connect');expect(start).toHaveBeenCalledTimes(1);
 connect.resolve(status('connecting',2));await request;expect(app.getRawState().githubConnection?.state).toBe(terminal);
});

it.each([false,true])('GH-03 cancel after remount handles acknowledgement/error=%s without claiming unknown success',async fails=>{
 const app=setup();app.getRawState().githubConnection=status('connecting',2);
 const cancel=vi.spyOn(tauriBackend,'githubCancelConnect');
 if(fails)cancel.mockRejectedValue(new Error('cancel IPC lost'));else cancel.mockResolvedValue(undefined);
 vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status(fails?'connecting':'anonymous',fails?2:3));
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('Hủy đăng nhập');
 await app.runGitHubAction('cancel');expect(cancel).toHaveBeenCalledTimes(1);expect(app.getRawState().githubConnection?.state).toBe(fails?'connecting':'anonymous');
});

it('GH-07/08 canonical auth is applied before bridge derivations during a Library swap',async()=>{
 const app=setup();const s=app.getRawState();s.productionMode=true;
 vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connected',9));
 await app.refreshGitHubStatus();const snapshot=dto(status('reconnect',1),'/qa/other-library');
 vi.spyOn(tauriBackend,'appReadState').mockImplementation(async(_sections,id)=>({request_id:id,dataset_generation:1,workspace_uuid:snapshot.workspace_uuid,storage_root:snapshot.storage_root,data:snapshot}));
 await app.refreshFromBackend();expect(app.getRawState().library).toBe('/qa/other-library');expect(app.getRawState().githubConnection).toEqual(status('connected',9));
 app.getRawState().mp.networkError={code:'RATE_LIMITED',message:'preserve current auth warning'};
 await app.refreshFromBackend();
 expect(app.getRawState().mp.networkError?.message).toBe('preserve current auth warning');
});

it('GH-08 status-only refresh preserves discovery/cache and issues no catalog read',async()=>{
 const app=setup();const s=app.getRawState();s.productionMode=true;s.githubConnection=status('anonymous',3);s.mp.discoveryActive=true;s.mp.discoverySessionId='keep-session';
 const catalog=vi.spyOn(tauriBackend,'appReadState');vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connecting',3));
 await app.refreshGitHubStatus();expect(catalog).not.toHaveBeenCalled();expect(s.mp.discoveryActive).toBe(true);expect(s.mp.discoverySessionId).toBe('keep-session');
});

it('GH-01/07 provider intent and native start hint preserve Cancel across settings lifecycles',async()=>{
 const app=setup();const read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status());
 const {handlers,cleanup}=await boot(app);const connect=deferred<GitHubConnectionStatus>();vi.spyOn(tauriBackend,'githubConnect').mockReturnValue(connect.promise);
 const pending=app.runGitHubAction('connect');await app.refreshGitHubStatus();rerenderProvider();
 // A new component instance must see the provider intent even before native starts.
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('Hủy đăng nhập');
 read.mockResolvedValue(status('connecting'));handlers.onGitHubChanged?.(status('connecting'));await app.refreshGitHubStatus();rerenderProvider();
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('Hủy đăng nhập');
 read.mockResolvedValue(status('reconnect'));connect.reject({code:'GITHUB_AUTH_DENIED',message:'Denied'});await pending;rerenderProvider();
 const html=renderToStaticMarkup(<GitHubConnectionSettings/>);expect(html).not.toContain('>Hủy đăng nhập</button>');expect(html).toContain('Denied');cleanup();
});

it('GH-04 a delayed event payload is a hint and cannot resurrect connecting with the same generation',async()=>{
 const app=setup();vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('reconnect',8));
 const {handlers,cleanup}=await boot(app);handlers.onGitHubChanged?.(status('connecting',8));await app.refreshGitHubStatus();
 expect(app.getRawState().githubConnection?.state).toBe('reconnect');cleanup();
});

it('GH-02 old provider completions cannot change a disposed provider or leave Cancel pending',async()=>{
 const app=setup();const read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status());
 const {cleanup}=await boot(app);const late=deferred<GitHubConnectionStatus>();vi.spyOn(tauriBackend,'githubConnect').mockReturnValue(late.promise);
 const request=app.runGitHubAction('connect');await app.refreshGitHubStatus();cleanup();
 const saved=app.getRawState().githubConnection;read.mockResolvedValue(status('connected',99));late.resolve(status('connected',99));await request;
 expect(app.getRawState().githubConnection).toBe(saved);
});

it('GH-01 the disconnect title and control are distinct from login',async()=>{
 const app=setup(),logout=deferred<GitHubConnectionStatus>();app.getRawState().githubConnection=status('reconnect',7);
 vi.spyOn(tauriBackend,'githubDisconnect').mockReturnValue(logout.promise);vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('reconnect',7));
 const request=app.runGitHubAction('disconnect');rerenderProvider();
 const html=renderToStaticMarkup(<GitHubConnectionSettings/>);expect(html).toContain('Đang ngắt kết nối GitHub');expect(html).not.toContain('Đang chờ đăng nhập');
 logout.resolve(status('anonymous',8));await request;
});

it.each([false,true])('GH-06 cancel keeps the original login intent through finalization; first cancel fails=%s',async fails=>{
 const app=setup(),login=deferred<GitHubConnectionStatus>();
 vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('anonymous',2));
 const connect=vi.spyOn(tauriBackend,'githubConnect').mockReturnValue(login.promise);
 const stop=vi.spyOn(tauriBackend,'githubCancelConnect').mockResolvedValue(undefined);
 if(fails)stop.mockRejectedValueOnce(new Error('cancel signal lost'));
 await app.refreshGitHubStatus(); // This case cancels a dispatched native login, not local preparation.
 const first=app.runGitHubAction('connect');let cancel=app.runGitHubAction('cancel');
 if(fails){await cancel;rerenderProvider();expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('Hủy đăng nhập');cancel=app.runGitHubAction('cancel');}
 await app.refreshGitHubStatus();await Promise.resolve();await Promise.resolve();rerenderProvider();
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('Đang hủy đăng nhập');
 await app.runGitHubAction('connect');expect(connect).toHaveBeenCalledTimes(1);
 login.reject({code:'CANCELLED',message:'cancelled'});await first;await cancel;rerenderProvider();
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).not.toContain('Đang hủy đăng nhập');
 const intent=connect.mock.calls[0][0];expect(intent?.expectedGeneration).toBe(2);expect(intent?.intentId).toBeTruthy();
 for(const call of stop.mock.calls)expect(call[0]).toEqual(intent);
});

it.each(['CANCELLED','GITHUB_RECONNECT'])('R2 readback reconciles native reconnect after %s without an event through the real provider',async code=>{
 const app=setup();const native=status('connected',1);const read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(native);await app.refreshGitHubStatus();
 const s=app.getRawState();s.productionMode=true;s.library='/qa/readback';s.backendMeta={workspaceUuid:'qa-readback'} as NonNullable<typeof s.backendMeta>;s.mp.repos=[{repo:'qa/catalog',repoId:'qa-source',enabled:true,state:'ready',count:1}];
 const reconnect=status('reconnect',2);read.mockResolvedValue(reconnect);const snapshot={...dto(reconnect,'/qa/readback'),workspace_uuid:'qa-readback'};
 const reads=vi.spyOn(tauriBackend,'appReadState').mockImplementation(async(_sections,id)=>({request_id:id,dataset_generation:1,workspace_uuid:snapshot.workspace_uuid,storage_root:snapshot.storage_root,data:snapshot}));
 vi.spyOn(tauriBackend,'marketplaceRefreshIndex').mockRejectedValue({code,message:'native session invalidated'});
 const ref={get current(){return app.getRawState();}};await refreshMarketplaceCatalog(ref,()=>app.refreshFromBackend(),()=>{},()=>{},true);
 console.log('R2_READBACK',JSON.stringify({native:reconnect,visible:app.getRawState().githubConnection,statusReads:read.mock.calls.length,dataReads:reads.mock.calls.length}));
 expect(app.getRawState().githubConnection).toEqual(reconnect);
});

it('R1 cancelling local preparation never dispatches Connect or Cancel IPC',async()=>{
 const app=setup(),metadata=deferred<GitHubConnectionStatus>();
 vi.spyOn(tauriBackend,'githubConnectionStatus').mockReturnValueOnce(metadata.promise).mockResolvedValue(status('anonymous',0));
 const start=vi.spyOn(tauriBackend,'githubConnect'),stop=vi.spyOn(tauriBackend,'githubCancelConnect');
 const connecting=app.runGitHubAction('connect'),cancel=app.runGitHubAction('cancel');
 metadata.resolve(status('anonymous',0));await connecting;await cancel;rerenderProvider();
 expect(start).not.toHaveBeenCalled();expect(stop).not.toHaveBeenCalled();
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).not.toContain('Đang hủy đăng nhập');
});

it('R1 IPC wrappers preserve optional argument casing and legacy calls',async()=>{
 const invoke=vi.fn().mockResolvedValue(undefined);vi.stubGlobal('window',{__TAURI_INTERNALS__:{invoke}});
 const intent={intentId:'00000000-0000-4000-8000-000000000001',expectedGeneration:0};
 await tauriBackend.githubConnect(intent);await tauriBackend.githubCancelConnect(intent);await tauriBackend.githubCancelConnect();
 expect(invoke.mock.calls).toEqual([['github_connect',intent,undefined],['github_cancel_connect',intent,undefined],['github_cancel_connect',{},undefined]]);
});

function publicCatalogSnapshot(auth=status(),root='/qa/auth-library'){
 const snapshot=dto(auth,root);
 snapshot.groups=[{group_uuid:'qa-group',name:'QA Data',sort_order:1,is_system:false,revision:1,count:0}];
 snapshot.catalog_repos=[{repo_id:'qa-repo',repo:'qa/catalog',enabled:true,state:'ready',count:1,data_origin:'cache'}];
 snapshot.catalog_entries=[{entry_id:'qa-entry',key:'qa/catalog:skill',name:'Cached QA Skill',description:'public',repo:'qa/catalog',category:'QA',path:'skill',commit_sha:'a'.repeat(40),rev:'main',date:'qa',license:'MIT',requirements:'',risk:'none',files:['SKILL.md'],skill_md:'QA body',status:'available'}];
 return snapshot;
}
// Vitest 4 reuses an existing spy; each snapshot phase measures only its own reads.
function mockSnapshot(snapshot:AppBootstrapDto){return vi.spyOn(tauriBackend,'appReadState').mockReset().mockImplementation(async(_sections,id)=>({request_id:id,dataset_generation:1,workspace_uuid:snapshot.workspace_uuid,storage_root:snapshot.storage_root,data:snapshot}));}

it('R2 bootstrap with failed status keeps public data, unknown auth and no self retry or error modal',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockRejectedValue(new Error('status unavailable'));
 const snapshot=publicCatalogSnapshot(status('connected',7));const {cleanup}=await boot(app,snapshot,false);rerenderProvider();
 expect(read).toHaveBeenCalledTimes(1);expect(app.getRawState().githubConnection).toBeUndefined();
 expect(app.getRawState().mp.catalog[0].n).toBe('Cached QA Skill');expect(app.getRawState().groups).toContain('QA Data');
 expect(app.getRawState().modal).not.toBe('error');expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('status unavailable');
 for(let i=0;i<6;i++)await Promise.resolve();expect(read).toHaveBeenCalledTimes(1);cleanup();
});

it('R2 queued identical failed hints share one status attempt and retain confirmed auth',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connected',1));await app.refreshGitHubStatus();
 app.getRawState().productionMode=true;
 const initial=publicCatalogSnapshot(status('connected',1));mockSnapshot(initial);await app.refreshFromBackend();
 const pending=deferred<GitHubConnectionStatus>();read.mockClear();read.mockReturnValue(pending.promise);
 const reads=mockSnapshot(publicCatalogSnapshot(status('reconnect',2)));
 const first=app.refreshFromBackend();await vi.waitFor(()=>expect(read).toHaveBeenCalledTimes(1));
 const queued=app.refreshFromBackend();pending.reject(new Error('metadata IPC unavailable'));await first;await queued;rerenderProvider();
 expect(read).toHaveBeenCalledTimes(1);expect(reads).toHaveBeenCalledTimes(2);expect(app.getRawState().githubConnection).toEqual(status('connected',1));
 expect(app.getRawState().mp.catalog[0].n).toBe('Cached QA Skill');expect(app.getRawState().modal).not.toBe('error');
 expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('metadata IPC unavailable');
});

it('R2 successful catalog data remains updated when auth-status IPC fails',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connected',1));await app.refreshGitHubStatus();
 app.getRawState().productionMode=true;mockSnapshot(publicCatalogSnapshot(status('connected',1)));await app.refreshFromBackend();
 read.mockRejectedValue(new Error('status failure'));mockSnapshot(publicCatalogSnapshot(status('reconnect',2)));
 vi.spyOn(tauriBackend,'marketplaceRefreshIndex').mockResolvedValue([]);
 const ref={get current(){return app.getRawState();}};
 const result=await refreshMarketplaceCatalog(ref,()=>app.refreshFromBackend(),()=>{},()=>{},true);
 expect(result).toBe('updated');expect(app.getRawState().githubConnection).toEqual(status('connected',1));
 expect(app.getRawState().mp.catalog[0].n).toBe('Cached QA Skill');expect(app.getRawState().modal).not.toBe('error');expect(app.getRawState().mp.networkError).toBeUndefined();
});

it('R2 confirmed auth change converges with at most one extra data read and no network refresh',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connected',1));await app.refreshGitHubStatus();
 app.getRawState().productionMode=true;mockSnapshot(publicCatalogSnapshot(status('connected',1)));await app.refreshFromBackend();
 const before=app.getRawState();before.mp.discoveryActive=true;before.mp.discoverySessionId='old-session';before.mp.networkError={code:'RATE_LIMITED',message:'old-auth'};
 read.mockClear();read.mockResolvedValue(status('reconnect',2));const reads=mockSnapshot(publicCatalogSnapshot(status('reconnect',2)));
 const network=vi.spyOn(tauriBackend,'marketplaceRefreshIndex');await app.refreshFromBackend();
 expect(read).toHaveBeenCalledTimes(1);expect(reads).toHaveBeenCalledTimes(2);expect(network).not.toHaveBeenCalled();
 expect(app.getRawState().githubConnection).toEqual(status('reconnect',2));expect(app.getRawState().mp.discoveryActive).toBe(false);expect(app.getRawState().mp.networkError).toBeUndefined();
 console.log('R2_BUDGET',JSON.stringify({statusReads:read.mock.calls.length,dataReads:reads.mock.calls.length,networkRefreshes:network.mock.calls.length}));
});

it('R2 same-generation status readback preserves discovery and creates no extra catalog read',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('anonymous',3));await app.refreshGitHubStatus();
 app.getRawState().productionMode=true;mockSnapshot(publicCatalogSnapshot(status('anonymous',3)));await app.refreshFromBackend();
 app.getRawState().mp.discoveryActive=true;app.getRawState().mp.discoverySessionId='keep';
 read.mockClear();read.mockResolvedValue(status('connecting',3));const reads=mockSnapshot(publicCatalogSnapshot(status('connecting',3)));
 await app.refreshFromBackend();expect(read).toHaveBeenCalledTimes(1);expect(reads).toHaveBeenCalledTimes(1);
 expect(app.getRawState().mp.discoverySessionId).toBe('keep');expect(app.getRawState().mp.discoveryActive).toBe(true);
});

it('R2 a status older than the hint is not a reason to poll or accept the hint',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connected',1));await app.refreshGitHubStatus();
 app.getRawState().productionMode=true;const reads=mockSnapshot(publicCatalogSnapshot(status('reconnect',2)));read.mockClear();
 await app.refreshFromBackend();rerenderProvider();expect(read).toHaveBeenCalledTimes(1);expect(reads).toHaveBeenCalledTimes(1);
 expect(app.getRawState().githubConnection).toEqual(status('connected',1));expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).toContain('Chưa xác nhận được trạng thái GitHub mới');
});

it('R2 unmount while awaiting auth drops the readback without rendering old data',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connected',1));const {cleanup}=await boot(app);
 const count=read.mock.calls.length;
 const pending=deferred<GitHubConnectionStatus>();read.mockReturnValue(pending.promise);mockSnapshot(publicCatalogSnapshot(status('reconnect',2),'/qa/stale'));
 const first=app.refreshFromBackend();await vi.waitFor(()=>expect(read).toHaveBeenCalledTimes(count+1));
 const saved=app.getRawState();cleanup();pending.resolve(status('reconnect',2));await first;
 expect(app.getRawState()).toBe(saved);expect(app.getRawState().library).not.toBe('/qa/stale');
});

it('R2 a queued Library change survives an old readback waiting for auth',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(status('connected',1));await app.refreshGitHubStatus();
 app.getRawState().productionMode=true;mockSnapshot(publicCatalogSnapshot(status('connected',1),'/qa/old'));await app.refreshFromBackend();
 const pending=deferred<GitHubConnectionStatus>();read.mockClear();read.mockReturnValue(pending.promise);
 const reads=mockSnapshot(publicCatalogSnapshot(status('reconnect',2),'/qa/old'));
 const first=app.refreshFromBackend();await vi.waitFor(()=>expect(read).toHaveBeenCalledTimes(1));
 const s=app.getRawState();s.library='/qa/new';s.backendMeta={...s.backendMeta!,workspaceUuid:'/qa/new'};
 reads.mockImplementation(async(_sections,id)=>{const next=publicCatalogSnapshot(status('reconnect',2),'/qa/new');return {request_id:id,dataset_generation:2,workspace_uuid:next.workspace_uuid,storage_root:next.storage_root,data:next};});
 const queued=app.refreshFromBackend();pending.resolve(status('reconnect',2));await first;await queued;
 expect(app.getRawState().library).toBe('/qa/new');expect(app.getRawState().backendMeta?.workspaceUuid).toBe('/qa/new');expect(app.getRawState().githubConnection).toEqual(status('reconnect',2));
 expect(read).toHaveBeenCalledTimes(1);expect(reads).toHaveBeenCalledTimes(2);
});

it('R2 an explicit fresh hint recovers failed bootstrap auth and clears unknown-session warnings',async()=>{
 const app=setup(),read=vi.spyOn(tauriBackend,'githubConnectionStatus').mockRejectedValue(new Error('status unavailable'));
 const snapshot=publicCatalogSnapshot(status('connected',4));const {cleanup}=await boot(app,snapshot,false);
 expect(read).toHaveBeenCalledTimes(1);app.getRawState().mp.networkError={code:'RATE_LIMITED',message:'unknown session'};
 read.mockResolvedValue(status('connected',4));await app.refreshGitHubStatus();
 await vi.waitFor(()=>expect(app.getRawState().githubConnection).toEqual(status('connected',4)));rerenderProvider();
 expect(app.getRawState().mp.networkError).toBeUndefined();expect(renderToStaticMarkup(<GitHubConnectionSettings/>)).not.toContain('status unavailable');cleanup();
});
