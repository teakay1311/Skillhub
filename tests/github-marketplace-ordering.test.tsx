import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {afterEach,expect,it,vi} from 'vitest';
const harness=vi.hoisted(()=>({refs:[] as Array<{current:unknown}>,cursor:0,effects:[] as Array<{fn:()=>unknown;deps:unknown[]|undefined}>}));
vi.mock('react',async original=>{const actual=await original<typeof import('react')>();return {...actual,useRef:(value:unknown)=>{const i=harness.cursor++;return harness.refs[i]??(harness.refs[i]={current:value});},useEffect:(fn:()=>unknown,deps?:unknown[])=>harness.effects.push({fn,deps})};});
import * as Context from '../src/state/AppContext';
import {AppProvider,type AppActions} from '../src/state/AppContext';
import {GitHubConnectionSettings} from '../src/components/pages/GitHubConnectionSettings';
import {MarketplacePage} from '../src/components/pages/MarketplacePage';
import {tauriBackend,type AppBootstrapDto,type GitHubConnectionStatus} from '../src/services/tauri/tauriBackend';
afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals();harness.refs=[];harness.effects=[];harness.cursor=0;});
const auth=(state:string,generation:number,message?:string):GitHubConnectionStatus=>({configured:true,state,generation,message});
function provider(){
 vi.stubGlobal('window',{setTimeout:()=>1,clearTimeout:()=>{},addEventListener:()=>{},removeEventListener:()=>{}});let app!:AppActions;
 function Capture(){app=React.useContext(Context.AppContext)!;return null;}
 const render=()=>{harness.cursor=0;renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);};render();
 vi.spyOn(Context,'useApp').mockImplementation(()=>({...app,state:app.getRawState()}));
 return {get app(){return app;},render};
}
function snapshot(github:GitHubConnectionStatus):AppBootstrapDto{return {
 workspace_uuid:'qa-review',storage_root:'/qa/review',lang:'vi',watch_enabled:false,groups:[],skills:[],trash:[],agents:[],installations:[],scan_roots:[],
 catalog_repos:[{repo_id:'qa-source',repo:'qa/catalog',enabled:true,state:'ready',count:1,needs_live_index:true}],catalog_entries:[],
 sync_connection:{connected:false,name:'',folder_path:'',state:'disconnected',status:'',auto_sync:false,paused:false,device_uuid:'qa-device',device_name:'QA',dataset_epoch:1,remote_skill_count:0,conflict_backup_count:0,needs_first_setup:false,workspace_switched_store:false},device_profiles:[],conflict_backups:[],logs:[],capabilities:{},github_connection:github,
};}
function data(get:()=>AppBootstrapDto){return vi.spyOn(tauriBackend,'appReadState').mockImplementation(async(_sections,id)=>{const dto=get();return {request_id:id,dataset_generation:1,workspace_uuid:dto.workspace_uuid,storage_root:dto.storage_root,data:dto};});}
it('review: an older same-generation snapshot must not turn confirmed native status into an auth-read error',async()=>{
 const p=provider(),native=auth('reconnect',2,'GitHub đã từ chối cấp quyền.');
 const status=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(native);await p.app.refreshGitHubStatus();
 p.app.getRawState().productionMode=true;data(()=>snapshot(auth('connecting',2)));
 await p.app.refreshFromBackend();p.render();const html=renderToStaticMarkup(<GitHubConnectionSettings/>);
 console.log('REVIEW_SAME_GENERATION',JSON.stringify({native,visible:p.app.getRawState().githubConnection,activityMessage:p.app.githubActivity.message,statusReads:status.mock.calls.length,showsNativeReason:html.includes(native.message!)}));
 expect(p.app.getRawState().githubConnection).toEqual(native);expect(p.app.githubActivity.message).toBe('');expect(html).toContain(native.message!);
});
it('review: auth readback must not trigger another automatic index refresh through the Marketplace effect',async()=>{
 const p=provider();let current=auth('connected',1);vi.spyOn(tauriBackend,'githubConnectionStatus').mockImplementation(async()=>current);
 await p.app.refreshGitHubStatus();p.app.getRawState().productionMode=true;data(()=>snapshot(current));await p.app.refreshFromBackend();
 const network=vi.spyOn(tauriBackend,'marketplaceRefreshIndex').mockResolvedValue([]);
 p.app.mpEnsureCatalog();await vi.waitFor(()=>{expect(network).toHaveBeenCalledTimes(1);expect(p.app.getRawState().mp.refreshing).toBe(false);});
 p.app.mpEnsureCatalog();await Promise.resolve();expect(network).toHaveBeenCalledTimes(1);
 function pageEffect(){harness.effects=[];renderToStaticMarkup(<MarketplacePage/>);const effect=harness.effects.find(e=>e.fn.toString().includes('mpEnsureCatalog'));expect(effect).toBeDefined();return effect!;}
 const before=pageEffect();current=auth('reconnect',2);await p.app.refreshFromBackend();p.render();const after=pageEffect();
 const changed=after.deps!.some((value,i)=>!Object.is(value,before.deps![i]));const afterReadback=network.mock.calls.length;
 if(changed){after.fn();await vi.waitFor(()=>expect(p.app.getRawState().mp.refreshing).toBe(false));}
 console.log('REVIEW_MOUNTED_REFRESH',JSON.stringify({effectDependenciesChanged:changed,requestsAfterInitialRefresh:1,requestsAfterReadback:afterReadback,requestsAfterPageEffect:network.mock.calls.length,auth:p.app.getRawState().githubConnection}));
 expect(network).toHaveBeenCalledTimes(1);
});
