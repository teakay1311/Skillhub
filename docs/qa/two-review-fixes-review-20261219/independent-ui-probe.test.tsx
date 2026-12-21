import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {expect,it,vi,afterEach} from 'vitest';
const hooks=vi.hoisted(()=>({effects:[] as Array<()=>unknown>}));
vi.mock('react',async original=>{const actual=await original<typeof import('react')>();return {...actual,useEffect:(fn:()=>unknown)=>hooks.effects.push(fn)};});
import {AppProvider,useApp,type AppActions} from '../src/state/AppContext';
import {tauriBackend,type AppBootstrapDto} from '../src/services/tauri/tauriBackend';
afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals();hooks.effects=[];});
function pending(){let resolve!:()=>void;const promise=new Promise<void>(r=>resolve=r);return {promise,resolve};}
function setup(){
 hooks.effects=[];const listeners=new Map<string,Function>();
 vi.stubGlobal('window',{setTimeout:()=>1,clearTimeout:()=>{}});
 vi.stubGlobal('document',{getElementById:()=>({}),addEventListener:(key:string,fn:Function)=>listeners.set(key,fn),removeEventListener:()=>{}});
 let app!:AppActions;function Capture(){app=useApp();return null;}
 renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);
 const s=app.getRawState();s.productionMode=true;s.library='/qa/review';s.backendMeta={workspaceUuid:'review-workspace'} as NonNullable<typeof s.backendMeta>;
 s.items[0].uuid='review-skill';s.editor={id:s.items[0].id,skillUuid:'review-skill',mode:'edit',text:'unsaved-review',baseHash:'base'};
 const keyboard=hooks.effects.find(fn=>fn.toString().includes('keydown'));expect(keyboard).toBeDefined();keyboard!();
 return {app,s,press:(key:string,metaKey=false)=>listeners.get('keydown')!({key,metaKey,preventDefault:()=>{}})};
}
it('independent shortcut probe: Escape and Cmd+K cannot replace pending/unknown discard',async()=>{
 const {app,s,press}=setup();const d=pending(),next=vi.fn();vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValue(d.promise);
 app.guard(next);app.confirmDiscard();const operation=s.editorDiscard;
 press('Escape');press('k',true);expect(s.editorDiscard).toBe(operation);expect(s.modal).toBe('discard');expect(s.editor?.text).toBe('unsaved-review');
 d.resolve();await vi.waitFor(()=>expect(next).toHaveBeenCalledTimes(1));expect(s.modal).toBeNull();
 console.log('REVIEW_SHORTCUTS escape_blocked=true cmd_k_blocked=true continuation_count=1');
});
it('independent same-workspace readback keeps the actual operation and completes once',async()=>{
 const {app,s}=setup();const d=pending(),next=vi.fn();vi.spyOn(tauriBackend,'editorDiscardDraft').mockReturnValue(d.promise);
 app.guard(next);app.confirmDiscard();const operation=s.editorDiscard;
 const dto={workspace_uuid:'review-workspace',storage_root:'/qa/review',lang:'vi',watch_enabled:false,groups:[],skills:[],trash:[],agents:[],installations:[],scan_roots:[],catalog_repos:[],catalog_entries:[],sync_connection:{connected:false},device_profiles:[],conflict_backups:[],logs:[],capabilities:{}} as unknown as AppBootstrapDto;
 vi.spyOn(tauriBackend,'appReadState').mockImplementation(async(_sections,id)=>({request_id:id,workspace_uuid:dto.workspace_uuid,storage_root:dto.storage_root,data:dto}) as any);
 await app.refreshFromBackend();const readback=app.getRawState();expect(readback).not.toBe(s);expect(readback.editorDiscard).toBe(operation);expect(readback.editor?.text).toBe('unsaved-review');expect(readback.modal).toBe('discard');
 const background=vi.fn(async()=>123);expect(await app.runBackend(background,{refresh:false})).toBe(123);expect(background).toHaveBeenCalledTimes(1);
 d.resolve();await vi.waitFor(()=>expect(next).toHaveBeenCalledTimes(1));expect(app.getRawState().editorDiscard).toBeUndefined();expect(app.getRawState().modal).toBeNull();
 console.log('REVIEW_READBACK state_replaced=true operation_preserved=true background_completed=true continuation_count=1');
});
