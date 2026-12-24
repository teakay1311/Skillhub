import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import * as App from '../src/state/AppContext';
import { bootstrapDtoToAppState, agentUuidForName, selectedAgentUuids } from '../src/services/tauri/stateBridge';
import { tauriBackend, type AppBootstrapDto } from '../src/services/tauri/tauriBackend';
import { useCoreModalContent } from '../src/components/modals/CoreModals';
import { useScanModalContent } from '../src/components/modals/ScanModals';
import { Button } from '../src/components/common/FormControls';

afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });
const uuid = '11111111-1111-4111-8111-111111111111';
function dto(name: string): AppBootstrapDto {
  return {
    workspace_uuid:'agents-qa', storage_root:'/qa/agents', lang:'Tiếng Việt', watch_enabled:false,
    groups:[], skills:[], trash:[], installations:[], scan_roots:[], last_scan:null,
    agents:[{agent_uuid:uuid, adapter_key:'custom-qa', display_name:name, global_root:'/qa/agent',
      is_custom:true, detected:true, ready:true, supports_project:true, installed_count:0}],
    catalog_repos:[], catalog_entries:[], pending_draft:null, logs:[], device_profiles:[], conflict_backups:[],
    sync_connection:{connected:false,name:'',folder_path:'',state:'disconnected',status:'Disconnected',auto_sync:false,
      paused:true,device_uuid:'qa',device_name:'QA',dataset_epoch:1,remote_skill_count:0,conflict_backup_count:0,
      needs_first_setup:false,workspace_switched_store:false}, capabilities:{},
  } as AppBootstrapDto;
}
function setup(name: string) {
  vi.stubGlobal('window',{setTimeout:()=>1,clearTimeout:()=>{}});
  let actions!:App.AppActions;
  function Capture(){actions=App.useApp();return null;}
  renderToStaticMarkup(<App.AppProvider><Capture/></App.AppProvider>);
  actions.replaceState(bootstrapDtoToAppState(dto(name)),false);
  vi.spyOn(App,'useApp').mockImplementation(()=>({...actions,state:actions.getRawState()}));
  const state=actions.getRawState();state.backendMeta!.skillUuidById[1]='skill-qa';
  const scan=vi.spyOn(tauriBackend,'scanStart').mockReturnValue(new Promise(()=>{}));
  const plan=vi.spyOn(tauriBackend,'installPlan').mockReturnValue(new Promise(()=>{}));
  const apply=vi.spyOn(tauriBackend,'installApply').mockReturnValue(new Promise(()=>{}));
  const add=vi.spyOn(tauriBackend,'scanRootAdd').mockReturnValue(new Promise(()=>{}));
  return {actions,state,scan,plan,apply,add};
}
function button(node:React.ReactNode,label:string):React.ReactElement<any>|undefined {
  for(const n of React.Children.toArray(node)) {
    if(!React.isValidElement<any>(n))continue;
    const props=n.props as {label?:string;children?:React.ReactNode};
    if(n.type===Button && props.label===label)return n;
    const hit=button(props.children,label);if(hit)return hit;
  }
}
function click(modal:'install'|'scanAddRoot',label:string) {
  let foot:React.ReactNode;
  function Shell(){foot=(modal==='install'?useCoreModalContent(modal):useScanModalContent(modal))?.foot;return null;}
  renderToStaticMarkup(<Shell/>);button(foot,label)!.props.onClick();
}

it.each(['QA Agent','__proto__','constructor','toString'])('F02 routes %s through scan, install and root registration using its UUID',name=>{
  const q=setup(name);
  expect(Object.getPrototypeOf(q.state.backendMeta!.agentUuidByName)).toBeNull();
  // App state also goes through JSON cloning during normal UI updates.
  q.state.backendMeta=JSON.parse(JSON.stringify(q.state.backendMeta));
  expect(agentUuidForName(q.state.backendMeta,name)).toBe(uuid);
  q.actions.scanStart({agents:[name],projects:false});
  expect(JSON.parse(JSON.stringify(q.scan.mock.calls[0][0]))).toEqual({agent_uuids:[uuid],include_projects:false});
  for(const scope of ['Global','Project'] as const) {
    q.state.modal=null;
    q.state.draft={ids:[1],targets:[name],scope,project:'/qa/project'};
    click('install','Tiếp tục');
    expect(q.plan).toHaveBeenLastCalledWith({skill_uuids:['skill-qa'],targets:[{agent_uuid:uuid,scope,project_path:scope==='Project'?'/qa/project':null}]});
    q.state.draft={};
    q.actions.applyInstall([1],[name],scope,'/qa/project');
    expect(q.apply.mock.calls.at(-1)![0].targets).toEqual([{agent_uuid:uuid,scope,project_path:scope==='Project'?'/qa/project':null}]);
    q.state.modal=null;
    q.state.draft={agent:name,scope,path:'/qa/extra'};
    click('scanAddRoot','Thêm');
    expect(q.add).toHaveBeenLastCalledWith('/qa/extra',scope,uuid);
  }
});
it('F02 rejects missing, inherited or stale selected identities before IPC and preserves the explicit scan-all path',()=>{
  const q=setup('QA Agent');
  q.state.backendMeta=JSON.parse(JSON.stringify(q.state.backendMeta));
  for(const name of ['__proto__','constructor','toString','missing']) {
    expect(agentUuidForName(q.state.backendMeta,name)).toBeUndefined();
    q.actions.scanStart({agents:['QA Agent',name]});
    q.actions.applyInstall([1],['QA Agent',name],'Global','');
    q.state.draft={agent:name,scope:'Global',path:'/qa/extra'};click('scanAddRoot','Thêm');
  }
  q.state.agents[0].uuid='stale';
  expect(selectedAgentUuids(q.state,['QA Agent'])).toBeUndefined();
  q.state.draft={ids:[1],targets:['QA Agent'],scope:'Global'};click('install','Tiếp tục');
  expect(q.scan).not.toHaveBeenCalled();expect(q.apply).not.toHaveBeenCalled();expect(q.add).not.toHaveBeenCalled();expect(q.plan).not.toHaveBeenCalled();
  q.actions.scanStart();expect(q.scan.mock.calls[0][0]?.agent_uuids).toBeUndefined();
});
it('F02 preserves the active Agent UUID through rename and bootstrap reload',()=>{
  const before=bootstrapDtoToAppState(dto('__proto__'));before.agent='__proto__';
  before.backendMeta=JSON.parse(JSON.stringify(before.backendMeta));
  const after=bootstrapDtoToAppState(dto('constructor'),before);
  expect(after.agent).toBe('constructor');expect(selectedAgentUuids(after,['constructor'])).toEqual([uuid]);
  expect(selectedAgentUuids(after,['__proto__'])).toBeUndefined();
});
