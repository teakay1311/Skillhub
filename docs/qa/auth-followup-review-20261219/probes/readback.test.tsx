import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {expect,it,vi,afterEach} from 'vitest';
import {AppProvider,useApp,type AppActions} from '../src/state/AppContext';
import {tauriBackend,type AppBootstrapDto} from '../src/services/tauri/tauriBackend';
import {refreshMarketplaceCatalog} from '../src/services/tauri/catalogService';
afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals();});
it('review: CANCELLED catalog readback must reconcile a native reconnect even before its status event arrives',async()=>{
 vi.stubGlobal('window',{setTimeout:()=>1,clearTimeout:()=>{}});
 let app!:AppActions;function Capture(){app=useApp();return null;}
 renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);
 const connected={configured:true,state:'connected',generation:1,subject:42,login:'qa-user'};
 const status=vi.spyOn(tauriBackend,'githubConnectionStatus').mockResolvedValue(connected);
 if(app.refreshGitHubStatus)await app.refreshGitHubStatus();else app.getRawState().githubConnection=connected;
 const state=app.getRawState();state.productionMode=true;state.library='/qa/readback';state.backendMeta={workspaceUuid:'qa-readback'} as NonNullable<typeof state.backendMeta>;
 state.mp.repos=[{repo:'qa/catalog',repoId:'qa-source',enabled:true,state:'ready',count:1}];
 const native={configured:true,state:'reconnect',generation:2};status.mockResolvedValue(native);
 const dto={workspace_uuid:'qa-readback',storage_root:'/qa/readback',lang:'vi',watch_enabled:false,groups:[],skills:[],trash:[],agents:[],installations:[],scan_roots:[],catalog_repos:[],catalog_entries:[],sync_connection:{connected:false},device_profiles:[],conflict_backups:[],logs:[],capabilities:{},github_connection:native} as unknown as AppBootstrapDto;
 const readback=vi.spyOn(tauriBackend,'appReadState').mockImplementation(async(_sections,id)=>({request_id:id,dataset_generation:1,workspace_uuid:dto.workspace_uuid,storage_root:dto.storage_root,data:dto}));
 vi.spyOn(tauriBackend,'marketplaceRefreshIndex').mockRejectedValue({code:'CANCELLED',message:'native session invalidated'});
 const ref={get current(){return app.getRawState();}};
 await refreshMarketplaceCatalog(ref,()=>app.refreshFromBackend(),()=>{},()=>{},true);
 console.log('REVIEW_READBACK',JSON.stringify({native,visible:app.getRawState().githubConnection,nativeStatusReads:status.mock.calls.length,libraryReadbacks:readback.mock.calls.length}));
 expect(app.getRawState().githubConnection?.state).toBe('reconnect');expect(app.getRawState().githubConnection?.generation).toBe(2);
});
