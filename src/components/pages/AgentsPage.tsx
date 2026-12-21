import {canScanAgent} from '../../services/agentCapabilities';
import React, { useEffect, useState } from 'react';
import { useApp } from '../../state/AppContext';
import { getSkill } from '../../services/mock/libraryService';
import { SCAN_LABELS, scanState, scanTracked } from '../../services/mock/scanService';
import { tauriBackend } from '../../services/tauri/tauriBackend';
import { Icon } from '../icons/Icon';
import { Button, IconButton, Muted, Para, Spacer } from '../common/FormControls';

export const AgentsPage: React.FC = () => {
  const {
    state: s,
    update,
    refreshFromBackend,
    nav,
    openDetail,
    openModal,
    scanOpen,
    scanStart,
    notify,
  } = useApp();

  const [candidates,setCandidates]=useState<{name:string;path:string;bundle_id:string;adapter_key:string|null}[]>([]);
  const [discovering,setDiscovering]=useState(false);
  useEffect(()=>{
    if(!s.productionMode)return;let live=true;
    void tauriBackend.agentsDiscover().then(rows=>{if(live){setCandidates(rows);void refreshFromBackend();}}).catch(error=>{if(live)notify(String(error?.message || error));});
    return()=>{live=false;};
  },[s.productionMode,s.backendMeta?.workspaceUuid,s.library]);

  const activeAgent = s.agents.find((a) => a.n === s.agent);

  const observedList = s.scan.observed.filter((o) =>
    o.locations.some(
      (l) =>
        scanTracked(s, l) &&
        l.state === 'present' &&
        (!activeAgent || l.agents.includes(activeAgent.n)),
    ),
  );

  const agentInstalls = activeAgent
    ? s.inst.filter((r) => r.agent === activeAgent.n)
    : [];

  const unmanagedRows = activeAgent
    ? s.scan.observed.filter(
        (o) =>
          o.locations.some(
            (l) =>
              l.agents.includes(activeAgent.n) &&
              scanTracked(s, l) &&
              l.state !== 'missing',
          ) && scanState(s, o) !== 'matched',
      )
    : [];

  return (
    <section className="page">
      <div className="toolbar">
        {activeAgent ? (
          <IconButton
            icon="arrow"
            label="Quay lại Agents"
            onClick={() =>
              update((st) => {
                st.agent = null;
              })
            }
          />
        ) : null}
        <span className="title ellipsis">{activeAgent ? activeAgent.n : 'AI Agents'}</span>
        <Spacer />
        {activeAgent ? (
          <Button
            label="Cấu hình"
            icon="settings"
            onClick={() =>
              openModal('agentEdit', {
                name: activeAgent.n,
                path: activeAgent.path,
                old: activeAgent.n,
              })
            }
          />
        ) : (
          <>
            {s.productionMode?<Button label={discovering?'Đang phát hiện…':'Phát hiện ứng dụng'} disabled={discovering} icon="refresh" onClick={()=>{
              setDiscovering(true);void tauriBackend.agentsDiscover().then(rows=>{setCandidates(rows);return refreshFromBackend();}).catch(error=>notify(String(error?.message || error))).finally(()=>setDiscovering(false));
            }}/>:null}
            <Button label="Quét" icon="refresh" onClick={() => scanStart()} />
            <Button
              label="Thêm Agent"
              icon="plus"
              className="primary"
              onClick={() => openModal('agentEdit', { name: '', path: '', custom: true })}
            />
          </>
        )}
      </div>

      <div className="pagebody" data-scroll="agents">
        <div className="scan-summary">
          <div className="grow">
            <strong>{s.scan.last ? 'Skill trên máy' : 'Phát hiện Skill có sẵn'}</strong>
            <Muted>
              {s.scan.last
                ? `${observedList.length} Skill đã ghi nhận · ${s.scan.last}`
                : 'Quét thư mục Agent, không cài lại Skill.'}
            </Muted>
          </div>
          <Button
            label={activeAgent ? 'Quét Skill' : s.scan.last ? 'Xem kết quả' : 'Quét Skill'}
            icon="search"
            onClick={() => {
              if (activeAgent) scanStart({ agents: [activeAgent.n], projects: true });
              else if (s.scan.last) scanOpen();
              else scanStart();
            }}
          />
          <IconButton
            icon="settings"
            label="Phạm vi quét"
            onClick={() =>
              openModal('scanScope', {
                agents: s.agents.filter((x) => canScanAgent(s,x)).map((x) => x.n),
                projects: true,
              })
            }
          />
        </div>

        {activeAgent ? (
          <>
            <h3>Đường dẫn Global</h3>
            <Para>{activeAgent.path}</Para>

            <h3>Skill đã cài đặt</h3>
            {agentInstalls.length ? (
              agentInstalls.map((r, idx) => {
                const v = getSkill(s, r.id);
                const inLibrary = s.items.some((item) => item.id === r.id);
                return (
                  <div key={`${r.id}-${r.scope}-${r.project}-${idx}`} className="agentrow">
                    <Icon name="file" />
                    <div className="grow">
                      <strong>{v?.n || r.name}</strong>
                      <Muted>
                        {r.scope}
                        {r.project ? ` · ${r.project}` : ''}
                        {!inLibrary ? ' · Không còn trong thư viện' : ''}
                        {s.productionMode && r.ownership ? ` · ${r.ownership}` : ''}
                        {s.productionMode && r.availability === 'disabled' ? ' · Tắt trong Codex' : ''}
                      </Muted>
                      {r.observationState === 'untracked' ? (
                        <Muted>Đã ngừng theo dõi</Muted>
                      ) : r.observationState === 'unknown' ? (
                        <Muted>Chưa xác minh vị trí</Muted>
                      ) : r.status !== 'ok' ? (
                        <Muted>{r.status === 'update' ? 'Cần cập nhật' : 'Xung đột'}</Muted>
                      ) : null}
                    </div>
                    <div className="buttons">
                      {s.productionMode&&r.physicalKey?<Button label="Quản lý nguồn" onClick={()=>openModal('scanSource',{physicalKey:r.physicalKey,agentUuid:r.agentUuid})}/>:null}
                      {inLibrary ? (
                        <Button
                          label={r.status === 'ok' ? 'Chi tiết' : 'Xử lý'}
                          onClick={() => {
                            if (r.status === 'ok') {
                              nav('library');
                              openDetail(r.id);
                            } else {
                              openModal('conflict', {
                                ids: [r.id],
                                target: r.agent,
                                scope: r.scope,
                                project: r.project,
                                physicalKey: r.physicalKey,
                                ownership: r.ownership,
                              });
                            }
                          }}
                        />
                      ) : null}
                      <Button
                        label="Gỡ cài đặt"
                        className="danger"
                        onClick={() => {
                          if (!s.productionMode && r.physical) {
                            openModal('scanShared', { path: r.physical });
                          } else {
                            openModal('uninstall', {
                              ids: [r.id],
                              target: r.agent,
                              scope: r.scope,
                              project: r.project,
                              physicalKey: r.physicalKey,
                              ownership: r.ownership,
                              name: v?.n || r.name,
                            });
                          }
                        }}
                      />
                    </div>
                  </div>
                );
              })
            ) : (
              <Muted>Chưa có Skill nào được cài đặt.</Muted>
            )}

            {unmanagedRows.length ? (
              <>
                <h3>Skill phát hiện ngoài thư viện</h3>
                {unmanagedRows.map((o) => {
                  const st = scanState(s, o);
                  return (
                    <div key={o.key} className="agentrow">
                      <Icon name="file" />
                      <div className="grow">
                        <strong className="scan-name" title={o.n}>
                          {o.n}
                        </strong>
                        <Muted>{SCAN_LABELS[st]}</Muted>
                      </div>
                      <Button
                        label="Xem"
                        ariaLabel={`Xem ${o.n}`}
                        onClick={() =>
                          openModal(st === 'conflict' ? 'scanCompare' : 'scanDetail', {
                            key: o.key,
                          })
                        }
                      />
                    </div>
                  );
                })}
              </>
            ) : null}
          </>
        ) : (
          <>
            <div className="lineitem">
              <strong>Công cụ AI</strong>
              <Spacer />
              <Muted>{s.agents.length} Agent</Muted>
            </div>
            {candidates.filter(c=>!c.adapter_key&&!s.agents.some(a=>a.isCustom&&a.evidence?.includes(c.path))).map(c=><div className="agentrow" key={c.path}><div className="grow"><strong>{c.name}</strong><Muted>{c.path}</Muted><Muted>Ứng dụng ứng viên · Chưa xác định thư mục Skill</Muted></div><Button label="Cấu hình Agent" onClick={()=>openModal('agentEdit',{name:c.name,path:'',custom:true,applicationPath:c.path})}/></div>)}
            {s.agents.map((a) => (
              <div key={a.n} className="agentrow">
                <Icon name="terminal" />
                <div className="grow">
                  <strong>{a.n}</strong>
                  <Muted>{a.path}</Muted>
                  <Muted>
                    {!s.productionMode?(a.found?'Đã nhận diện':'Chưa nhận diện'):a.found ? 'Đã phát hiện ứng dụng / CLI' : a.cliProbeState==='unverified'?'Chưa xác minh CLI'+(a.skillsReadable?' · Có thư mục Skill':''):a.skillsReadable ? 'Có thư mục Skill; chưa thấy ứng dụng / CLI' : 'Chưa phát hiện'} ·{' '}
                    {s.inst.filter((r) => r.agent === a.n).length} bản cài
                  </Muted>
                </div>
                <div className="buttons">
                  <Button
                    label="Quản lý"
                    onClick={() =>
                      update((st) => {
                        st.agent = a.n;
                      })
                    }
                  />
                  <Button
                    label="Cấu hình"
                    icon="settings"
                    onClick={() =>
                      openModal('agentEdit', { name: a.n, path: a.path, old: a.n })
                    }
                  />
                </div>
              </div>
            ))}
          </>
        )}
      </div>
    </section>
  );
};
