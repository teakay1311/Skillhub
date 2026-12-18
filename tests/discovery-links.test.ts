import {expect,it} from 'vitest';
import {createInitialAppState} from '../src/data/fixtures';
import {mpGet,mpStatus,mpVisible} from '../src/services/mock/marketplaceService';
import {canInstallAgent,canScanAgent} from '../src/services/agentCapabilities';
it('shows verified discoveries without subscribing and tracks Library/trash with full commit IDs',()=>{
  const s=createInitialAppState();s.productionMode=true;s.items=[];s.trash=[];
  const p={...s.mp.catalog[0],key:'outside/repo:skill',repo:'outside/repo',path:'skill',rev:'abcdef0',commitSha:'abcdef0'+'1'.repeat(33),entryId:'discovery:outside',backendStatus:'Chưa tải',risk:'none' as const};
  s.mp.discoveryActive=true;s.mp.discovery=[p];s.mp.q='query absent from name';s.mp.category='Tất cả';s.mp.status='Tất cả';
  expect(s.mp.repos.some(r=>r.repo===p.repo)).toBe(false);expect(mpVisible(s)).toEqual([p]);expect(mpGet(s,p.key)).toBe(p);
  s.items.push({id:123,n:'Local',d:'',g:'Chưa phân nhóm',a:[],status:'ok',md:'',source:{repo:p.repo,path:p.path,rev:p.rev,commitSha:'abcdef0'+'2'.repeat(33),baseMD:'',key:p.key}});
  expect(mpStatus(s,p)).toBe('Có cập nhật');s.items[0].source!.commitSha=p.commitSha;expect(mpStatus(s,p)).toBe('Đã tải');
  s.trash.push(s.items.pop()!);expect(mpStatus(s,p)).toBe('Trong thùng rác');s.trash=[];expect(mpStatus(s,p)).toBe('Chưa tải');
});
it('keeps configured roots usable independently of app detection',()=>{
  const s=createInitialAppState();s.productionMode=true;const a={n:'Configured',path:'/qa/root',found:false,skillsReadable:true,installReady:true};
  expect(canScanAgent(s,a)).toBe(true);expect(canInstallAgent(s,a)).toBe(true);expect(a.found).toBe(false);
});

import {applyMarketplaceDetail} from '../src/services/tauri/stateBridge';
import type {CatalogEntryDto} from '../src/services/tauri/tauriBackend';
it('loads pinned discovery files without changing metadata or an immutable modal snapshot',()=>{
  const s=createInitialAppState();s.productionMode=true;s.library='/qa/library';s.backendMeta={workspaceUuid:'qa-ws'} as typeof s.backendMeta;
  const p={...s.mp.catalog[0],entryId:'discovery:qa',key:'review/repo:skill',repo:'review/repo',path:'skill',commitSha:'1'.repeat(40),md:'',files:[],contentLoaded:false};
  const previous={...p,key:'review/repo:previous',md:'old loaded body',files:['SKILL.md'],contentLoaded:true};
  const snapshot={...previous,files:[...previous.files]};s.mp.discoveryActive=true;s.mp.discoverySessionId='session-1';s.mp.discovery=[previous,p];s.mp.selected=p.key;
  const detail={key:p.key,commit_sha:p.commitSha,skill_md:'pinned verified body',files:['SKILL.md','tool.py'],risk:'review',status_note:'review scripts'} as CatalogEntryDto;
  const beforeItems=JSON.stringify(s.items);const loaded=applyMarketplaceDetail(s,p,detail,{workspace:'qa-ws',root:s.library,session:'session-1'});
  expect(loaded.files).toEqual(['SKILL.md','tool.py']);expect(p.md).toBe('pinned verified body');expect(previous.md).toBe('');expect(previous.contentLoaded).toBe(false);expect(snapshot.md).toBe('old loaded body');expect(snapshot.files).toEqual(['SKILL.md']);expect(JSON.stringify(s.items)).toBe(beforeItems);
  for(const owner of [{workspace:'other',root:s.library,session:'session-1'},{workspace:'qa-ws',root:'/other',session:'session-1'},{workspace:'qa-ws',root:s.library,session:'expired'}])expect(()=>applyMarketplaceDetail(s,p,detail,owner)).toThrow();
  expect(()=>applyMarketplaceDetail(s,p,{...detail,commit_sha:'2'.repeat(40)},{workspace:'qa-ws',root:s.library,session:'session-1'})).toThrow();
});

import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {AppContext} from '../src/state/AppContext';
import {MarketplaceDetailPane} from '../src/components/pages/MarketplaceDetailPane';
it('discovery detail follows current Library status after a download',()=>{
  const s=createInitialAppState();s.productionMode=true;s.items=[];s.trash=[];
  const p={...s.mp.catalog[0],entryId:'discovery:qa',key:'review/repo:skill',repo:'review/repo',path:'skill',rev:'1111111',commitSha:'1'.repeat(40),backendStatus:'Chưa tải',risk:'none' as const};
  s.items.push({id:123,n:'Local',d:'',g:'Chưa phân nhóm',a:[],status:'ok',md:'',source:{repo:p.repo,path:p.path,rev:p.rev,commitSha:p.commitSha,baseMD:'',key:p.key}});
  const value={state:s,update:()=>{},openModal:()=>{},mpClose:()=>{},mpAction:()=>{}} as unknown as NonNullable<React.ContextType<typeof AppContext>>;
  const html=renderToStaticMarkup(React.createElement(AppContext.Provider,{value},React.createElement(MarketplaceDetailPane,{skill:p})));
  expect(html).toContain('Mở thư viện');expect(mpStatus(s,p)).toBe('Đã tải');
});
