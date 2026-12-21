import assert from 'node:assert/strict';
import { bootstrapDtoToAppState } from "/Users/teakay/Downloads/U\u031b\u0301NG DU\u0323NG + EXTENSIONS/Skill Hub/src/services/tauri/stateBridge.ts";
import { refreshMarketplaceCatalog } from "/Users/teakay/Downloads/U\u031b\u0301NG DU\u0323NG + EXTENSIONS/Skill Hub/src/services/tauri/catalogService.ts";
import { tauriBackend } from "/Users/teakay/Downloads/U\u031b\u0301NG DU\u0323NG + EXTENSIONS/Skill Hub/src/services/tauri/tauriBackend.ts";
import { createInitialAppState } from "/Users/teakay/Downloads/U\u031b\u0301NG DU\u0323NG + EXTENSIONS/Skill Hub/src/data/fixtures.ts";
function makeEmptyBootstrap(): AppBootstrapDto {
  return {
    workspace_uuid: 'ws-1',
    storage_root: '/Users/demo/Library/Application Support/Skill Manager',
    lang: 'Tiếng Việt',
    watch_enabled: true,
    groups: [
      {
        group_uuid: '00000000-0000-4000-8000-000000000001',
        name: 'Chưa phân nhóm',
        sort_order: 9999,
        is_system: true,
        revision: 1,
        count: 0,
      },
    ],
    skills: [],
    trash: [],
    agents: [
      {
        agent_uuid: 'ag-claude',
        adapter_key: 'claude-code',
        display_name: 'Claude Code',
        global_root: '~/.claude/skills/',
        is_custom: false,
        detected: true,
        detected_version: '1.0.0',
        ready: true,
        supports_project: true,
        installed_count: 0,
      },
    ],
    installations: [],
    scan_roots: [],
    last_scan: null,
    catalog_repos: [],
    catalog_entries: [],
    sync_connection: {
      connected: false,
      store_uuid: null,
      name: '',
      folder_path: '', state: 'disconnected', last_icloud_upload_at: null,
      status: 'Chưa đăng nhập',
      auto_sync: false,
      paused: true,
      last_local_commit_at: null,
      device_uuid: 'dev-1',
      device_name: 'MacBook',
      dataset_epoch: 1,
      remote_skill_count: 0,
      remote_bytes: null,
      conflict_backup_count: 0,
      needs_first_setup: false,
      workspace_switched_store: false,
    },
    device_profiles: [],
    conflict_backups: [],
    pending_draft: null,
    logs: [],
    capabilities: { real_backend: true, folder_sync_available: false },
  };
}


const dto=makeEmptyBootstrap();dto.catalog_repos=[{repo_id:'qa',repo:'qa/catalog',enabled:true,state:'Lỗi cũ',count:1,data_origin:'live',last_error_code:'RATE_LIMITED',last_checked_at:new Date(Date.now()-120000).toISOString(),next_refresh_at:new Date(Date.now()-60000).toISOString()}];
const mapped=bootstrapDtoToAppState(dto);assert.equal(mapped.mp.connection,'rate');
const state=createInitialAppState();state.productionMode=true;state.backendMeta={workspaceUuid:'quota-probe'} as any;state.library='/qa/library';
state.mp.repos=[{repo:'qa/fresh',repoId:'fresh',enabled:true,state:'Đã kiểm tra',count:1,dataOrigin:'live',needsLiveIndex:false,nextRefreshAt:new Date(Date.now()+86400000).toISOString()},{repo:'qa/due',repoId:'due',enabled:true,state:'Cần làm mới',count:1,dataOrigin:'live',needsLiveIndex:false,nextRefreshAt:new Date(Date.now()-60000).toISOString()}];
const calls:any[]=[];tauriBackend.marketplaceRefreshIndex=async(...args:any[])=>{calls.push(args);return []};
const result=await refreshMarketplaceCatalog({current:state},async()=>{},()=>{},()=>{});assert.equal(result,'updated');assert.deepEqual(calls,[[]]);
console.log(JSON.stringify({expired_rate_metadata:{next_refresh_at:dto.catalog_repos[0].next_refresh_at,ui_connection:mapped.mp.connection,deadline_has_passed:true},mixed_fresh_due:{refresh_result:result,backend_arguments:calls,targets:'all enabled sources because no repoId supplied'}},null,2));
