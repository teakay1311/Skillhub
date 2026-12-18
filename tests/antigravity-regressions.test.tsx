import {canInstallAgent,canRestoreAgent} from '../src/services/agentCapabilities';
import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {setImmediate} from 'node:timers/promises';
import {afterEach,expect,it,vi} from 'vitest';
import {AppContext,AppProvider,useApp,type AppActions} from '../src/state/AppContext';
import {useCoreModalContent,type ModalContentResult} from '../src/components/modals/CoreModals';
import {useScanModalContent} from '../src/components/modals/ScanModals';
import {useCloudModalContent} from '../src/components/modals/CloudModals';
import {useMarketplaceModalContent} from '../src/components/modals/MarketplaceModals';
import {tauriBackend} from '../src/services/tauri/tauriBackend';
import {createCloudFixture} from '../src/data/fixtures';
import {cloudProjects} from '../src/services/mock/cloudService';
import type {ModalType} from '../src/types/models';
afterEach(()=>vi.restoreAllMocks());
function deferred<T>(){let resolve!:(v:T)=>void,reject!:(v:unknown)=>void;const promise=new Promise<T>((ok,fail)=>{resolve=ok;reject=fail;});return {promise,resolve,reject};}
function provider(){let actions!:AppActions;function Capture(){actions=useApp();return null;}renderToStaticMarkup(<AppProvider><Capture/></AppProvider>);const s=actions.getRawState();s.productionMode=true;s.library='/qa/library';s.backendMeta={...s.backendMeta,workspaceUuid:'qa'} as typeof s.backendMeta;return {actions,s};}
function elements(node:React.ReactNode):React.ReactElement<any>[]{return React.Children.toArray(node).flatMap(c=>React.isValidElement<Record<string,any>>(c)?[c,...elements(c.props.children)]:[]);}
function content(a:AppActions,hook:(m:ModalType)=>ModalContentResult|null){let result!:ModalContentResult;function Capture(){result=hook(a.getRawState().modal!)!;return null;}renderToStaticMarkup(<AppContext.Provider value={{...a,state:a.getRawState()}}><Capture/></AppContext.Provider>);return {result,button:(label:string)=>{const e=[...elements(result.body),...elements(result.foot)].find(e=>e.props.label===label);if(!e)throw Error(`Missing ${label}`);return e.props.onClick as ()=>void;}};}
it.each(['reject','late reject','late resolve','workspace change'] as const)('BUG-23 retains URL and ignores stale %s',async outcome=>{const {actions,s}=provider();s.modal='mpUrl';s.draft={url:'https://github.com/qa/skills/tree/main/demo'};const url=s.draft.url;const pending=deferred<any>();vi.spyOn(tauriBackend,'marketplaceInspectUrl').mockReturnValue(pending.promise);content(actions,useMarketplaceModalContent).button('Xem trước')();expect(s.modal).toBe('progress');if(outcome.startsWith('late')){s.modal='language';s.draft={value:'keep'};}if(outcome==='workspace change')s.library='/qa/other';const unrelated=s.draft;if(outcome==='late resolve')pending.resolve({});else pending.reject(Error('QA 404'));await setImmediate();if(outcome==='reject'){expect(s.modal).toBe('mpUrl');expect(s.draft).toMatchObject({url,err:'QA 404'});}else {expect(s.draft).toBe(unrelated);if(outcome.startsWith('late'))expect(s.modal).toBe('language');}});
it('BUG-22 shows project mapping for a configured Agent with no detected executable',()=>{const {s}=provider();const a=s.agents[0];a.found=false;a.installReady=true;a.supportsProject=true;a.uuid='qa-ready';s.cloud.remote=createCloudFixture(s);s.cloud.remote.devices=[{id:'qa-device',name:'QA',records:[{key:'qa-skill',name:'QA',agent:a.n,scope:'Project',project:'QA project',projectId:'qa-project'}]}];expect(cloudProjects(s,{device:'qa-device',keys:['qa-skill'],agents:[a.n]})).toHaveLength(1);a.installReady=false;expect(cloudProjects(s,{device:'qa-device',keys:['qa-skill'],agents:[a.n]})).toHaveLength(1);a.supportsProject=false;expect(cloudProjects(s,{device:'qa-device',keys:['qa-skill'],agents:[a.n]})).toHaveLength(0);});
it.each(['success','reject','workspace'] as const)('BUG-24 picker ignores stale %s and keeps unrelated modal',async outcome=>{const {actions,s}=provider();s.modal='storage';s.draft={path:'/qa/old'};const pending=deferred<string|null>();vi.spyOn(tauriBackend,'pickDirectory').mockReturnValue(pending.promise);const c=content(actions,useCoreModalContent);const button=[...elements(c.result.body)].find(e=>String(e.props.label).includes('Chọn thư mục'));expect(button).toBeDefined();button!.props.onClick();if(outcome==='workspace')s.library='/qa/moved';else {s.modal='language';s.draft={value:'keep'};}const draft=s.draft;if(outcome==='reject')pending.reject(Error('picker failed'));else pending.resolve('/qa/picked');await setImmediate();expect(s.draft).toBe(draft);expect(s.draft.path).not.toBe('/qa/picked');});
it('BUG-24 active picker reports failure in its own draft',async()=>{const {actions,s}=provider();s.modal='scanAddRoot';s.draft={path:'/qa/original'};vi.spyOn(tauriBackend,'pickDirectory').mockRejectedValue(Error('picker failed'));content(actions,useScanModalContent).button('Chọn thư mục...')();await setImmediate();expect(s.draft).toMatchObject({path:'/qa/original',err:'picker failed'});});
it('BUG-24 archived backups return to Settings while disconnected',()=>{const {actions,s}=provider();s.modal='cloudBackups';s.cloud.connected=false;content(actions,useCloudModalContent).button('Quay lại')();expect(s.modal).toBeNull();expect(s.page).toBe('settings');});

it.each(['resolve','reject'] as const)('BUG-24 closing cloudConnect invalidates a delayed picker %s',async outcome=>{const {actions,s}=provider();s.modal='cloudConnect';s.draft={};const pending=deferred<string|null>();vi.spyOn(tauriBackend,'pickDirectory').mockReturnValue(pending.promise);const connect=vi.spyOn(tauriBackend,'syncFolderConnect');actions.cloudConnect(false);actions.closeModal();expect(s.modal).toBeNull();if(outcome==='resolve')pending.resolve('/qa/folder');else pending.reject(Error('late picker'));await setImmediate();expect(connect).not.toHaveBeenCalled();expect(s.modal).toBeNull();});

it('residual readiness keeps Project available when Global is protected and revalidates scope choices',()=>{
 const {actions,s}=provider();const a=s.agents[0];a.installReady=false;a.supportsProject=true;
 expect(canInstallAgent(s,a,'Global')).toBe(false);expect(canInstallAgent(s,a,'Project')).toBe(true);
 s.modal='install';s.draft={ids:[s.items[0].id],scope:'Project',targets:[a.n],project:'/qa/project'};
 let c=content(actions,useCoreModalContent);const option=elements(c.result.body).find(e=>e.props.label===a.n)!;expect(option.props.disabled).toBe(false);expect(option.props.extra).toBe('Kiểm tra đích khi xem trước');
 c.button('Global')();expect(s.draft.targets).toEqual([]);c=content(actions,useCoreModalContent);expect(elements(c.result.body).find(e=>e.props.label===a.n)!.props.disabled).toBe(true);
 a.supportsProject=false;expect(canInstallAgent(s,a,'Project')).toBe(false);
});
it('residual mixed restore preserves both scopes and Project mapping without promoting Global readiness',()=>{
 const {actions,s}=provider();const a=s.agents[0];a.uuid='local-agent';a.adapterKey='claude-code';a.installReady=false;a.supportsProject=true;
 const records=[{key:'qa',name:'QA',agent:a.n,adapterKey:a.adapterKey,scope:'Global' as const},{key:'qa',name:'QA',agent:a.n,adapterKey:a.adapterKey,scope:'Project' as const,project:'Old',projectId:'project-qa'}];
 expect(canRestoreAgent(s,a,records)).toBe(true);expect(canRestoreAgent(s,a,[records[0]])).toBe(false);
 s.cloud.remote=createCloudFixture(s);s.cloud.remote.devices=[{id:'old-device',name:'Old',records}];
 s.modal='cloudRestore';s.draft={stage:'agents',device:'old-device',keys:['qa'],agents:[a.n],projects:{'project-qa':'/qa/project'}};
 const c=content(actions,useCloudModalContent);expect(elements(c.result.body).find(e=>e.props.label===a.n)!.props.disabled).toBe(false);expect(cloudProjects(s,s.draft)).toHaveLength(1);
 expect(s.cloud.remote.devices[0].records).toEqual(records);expect(a.installReady).toBe(false);
});
