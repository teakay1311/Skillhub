import { marketplaceConnection, marketplaceRetryAt } from '../../services/tauri/marketplaceConnection';
import React, { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext';
import { mpGet, mpStatus, mpVisible } from '../../services/mock/marketplaceService';
import { norm } from '../../services/validation';
import { Icon } from '../icons/Icon';
import { Button, IconButton, Muted, Spacer } from '../common/FormControls';
import { tauriBackend, extractErrorMessage } from '../../services/tauri/tauriBackend';
import { MarketplaceDetailPane } from './MarketplaceDetailPane';

export const MarketplacePage: React.FC = () => {
  const {
    state: s,
    update,
    openModal,
    mpOpen,
    mpAction,
    mpRefresh,
    mpEnsureCatalog,
    catalogScheduleRevision,
    getRawState,
    mpFilter,
    mpResetFilter,
    notify,
  } = useApp();

  const [discovering,setDiscovering]=useState(false);
  const discoveryEpoch=useRef(0);
  useEffect(()=>{discoveryEpoch.current++;setDiscovering(false);return()=>{discoveryEpoch.current++;};},[s.backendMeta?.workspaceUuid,s.library,s.mp.q,s.githubConnection?.generation]);
  const discover=async(page=1,resume=false)=>{
    const epoch=++discoveryEpoch.current;const query=s.mp.q;setDiscovering(true);
    try{
      const result=await tauriBackend.marketplaceDiscover(query,page,resume?s.mp.discoverySessionId:undefined);
      if(epoch!==discoveryEpoch.current)return;
      update(st=>{
        st.mp.discoverySessionId=result.session_id;st.mp.discoveryActive=true;st.mp.discoveryQuery=query;st.mp.discoveryPage=result.page;st.mp.discoveryPaused=result.paused;st.mp.discoveryHasNext=result.has_next_page;
        st.mp.discoveryMessage=`Đã xác minh ${result.checked}/${result.repos.length} repository ở trang ${page}. ${result.paused?'Còn mục chưa kiểm tra; bấm Tiếp tục.':''} ${result.incomplete?'GitHub báo kết quả tìm kiếm chưa đầy đủ.':''} ${!result.paused&&result.errors.length?'Đã xử lý hết các mục; một số repository không xác minh được. ':''}${result.errors.join('; ')}`;
        st.mp.discovery=result.entries.map(e=>({key:e.key,entryId:e.entry_id,n:e.name,d:e.description,repo:e.repo,g:e.category,path:e.path,date:e.date,license:e.license,req:e.requirements,rev:e.rev,commitSha:e.commit_sha,md:e.skill_md,files:e.files,risk:e.risk,backendStatus:e.status,statusNote:e.status_note,localSkillUuid:e.local_skill_uuid,packageHash:e.package_hash,contentLoaded:false}));
        st.mp.limit=20;st.mp.selected=null;
      });
    }catch(error){if(epoch===discoveryEpoch.current){const info=extractErrorMessage(error);notify(info.message+(info.retryAfterSecs ? ` Có thể thử tìm lại từ ${new Date(Date.now()+info.retryAfterSecs*1000).toLocaleTimeString()}.` : ''));}}
    finally{if(epoch===discoveryEpoch.current)setDiscovering(false);}
  };
  const m = s.mp;
  const [clock, setClock] = useState(Date.now);
  const retryAt = marketplaceRetryAt(m.repos) ?? (m.networkError?.retryAt && m.networkError.retryAt > Date.now() ? m.networkError.retryAt : undefined);
  useEffect(() => {
    if (!retryAt) return;
    const timer = window.setTimeout(() => setClock(Date.now()), Math.min(2_147_000_000, Math.max(50, retryAt - Date.now() + 50)));
    return () => window.clearTimeout(timer);
  }, [retryAt, clock]);
  const connection = s.productionMode ? m.networkError ? m.networkError.code === 'RATE_LIMITED' && retryAt ? 'rate' : m.networkError.code === 'GITHUB_OFFLINE' ? 'offline' : 'error' : marketplaceConnection(m.repos) : m.connection;
  const vs = mpVisible(s);
  const selectedSkill = mpGet(s, m.selected);
  const sourceSchedule = `${s.githubConnection?.generation ?? 0}:` + m.repos.map(r => `${r.repoId || r.repo}:${r.enabled}:${r.nextRefreshAt || ''}`).join('|');
  const sourceConfig = m.repos.map(r => `${r.repoId || r.repo}:${r.enabled}`).sort().join('|');
  useEffect(() => {
    if (!s.productionMode) return;
    let active = true;
    const workspace = s.backendMeta?.workspaceUuid, root = s.library;
    const online = () => {
      const current = getRawState();
      if (active && current.backendMeta?.workspaceUuid === workspace && current.library === root) mpEnsureCatalog?.();
    };
    online();
    window.addEventListener('online', online);
    return () => { active = false; window.removeEventListener('online', online); };
  }, [s.productionMode, s.backendMeta?.workspaceUuid, s.library, sourceConfig, catalogScheduleRevision]);
  useEffect(()=>{
    if(!s.productionMode||m.refreshing)return;
    const future=m.repos.filter(r=>r.enabled).map(r=>Date.parse(r.nextRefreshAt||'')).filter(t=>Number.isFinite(t)&&t>Date.now());
    if(!future.length)return;
    let active = true;
    const workspace = s.backendMeta?.workspaceUuid, root = s.library, generation = s.githubConnection?.generation ?? 0;
    const timer=window.setTimeout(()=>{
      const current = getRawState();
      if(active && current.backendMeta?.workspaceUuid === workspace && current.library === root && (current.githubConnection?.generation ?? 0) === generation) mpEnsureCatalog?.();
    },Math.min(2_147_000_000,Math.max(250,Math.min(...future)-Date.now()+50)));
    return()=>{active=false;window.clearTimeout(timer);};
  },[s.productionMode,s.backendMeta?.workspaceUuid,s.library,sourceSchedule,m.refreshing]);
  useEffect(() => {
    if (!s.productionMode || !m.q.trim() || m.discoveryActive) return;
    let cancelled = false;
    const query = m.q;
    const timer = window.setTimeout(() => {
      void tauriBackend.marketplaceSearchLocal(query).then(keys => {
        if (!cancelled) update(st => {st.mp.localMatches=keys;st.mp.localQuery=norm(query);});
      }).catch(() => { /* The current list stays usable on an interrupted search. */ });
    },150);
    return () => {cancelled=true;window.clearTimeout(timer);};
  }, [s.productionMode,s.backendMeta?.workspaceUuid,s.library,m.q,m.catalog,m.discoveryActive]);
  const activeFilter =
    m.category !== 'Tất cả' || m.status !== 'Tất cả' || m.sort !== 'Mặc định';

  const bannerText =
    connection === 'rate'
      ? 'Đã chạm giới hạn truy cập GitHub. Hiển thị danh mục đã lưu.'
      : connection === 'error'
        ? 'Không thể làm mới danh mục. Hiển thị dữ liệu đã lưu.'
        : 'Không có kết nối. Hiển thị danh mục đã lưu.';

  return (
    <>
      <section className="listpane mp-list">
        <div className="toolbar mp-toolbar">
          <div className="search">
            <Icon name="search" />
            <input
              id="field-mpsearch"
              data-field="mpsearch"
              aria-label="Tìm kiếm Marketplace"
              placeholder="Tìm Agent Skills..."
              value={m.q}
              onChange={(e) =>
                update((st) => {
                  st.mp.q = e.target.value;
                  st.mp.discoveryActive=false;
                  st.mp.limit = 20;
                  st.mp.selected = null;
                  st.mp.file = '';
                })
              }
            />
          </div>
          <IconButton
            icon="filter"
            label="Bộ lọc Marketplace"
            onClick={mpFilter}
            className={activeFilter ? 'mp-active' : ''}
          />
          <IconButton icon="refresh" label="Làm mới danh mục" onClick={mpRefresh} disabled={Boolean(m.refreshing)} />
          <IconButton
            icon="more"
            label="Thao tác Marketplace"
            onClick={() => openModal('mpMenu')}
          />
        </div>

        {s.productionMode?<div className="subbar"><Button label={discovering?'Đang xác minh GitHub…':'Tìm trên GitHub'} disabled={discovering||m.q.trim().length<2} onClick={()=>void discover(1)}/>
          {m.discoveryActive?<Button label="Danh mục đã lưu" onClick={()=>update(st=>{st.mp.discoveryActive=false;})}/>:null}
          <Muted>Tìm repository công khai, xác minh SKILL.md; GitHub giới hạn tối đa 1.000 repository cho mỗi truy vấn.</Muted></div>:null}
        {m.discoveryActive?<div className="mp-notice" role="status"><span>{m.discoveryMessage}</span>
          {m.discoveryPaused?<Button label="Tiếp tục xác minh" disabled={discovering} onClick={()=>void discover(m.discoveryPage||1,true)}/>:m.discoveryHasNext?<Button label="Trang repository tiếp theo" disabled={discovering} onClick={()=>void discover((m.discoveryPage||1)+1)}/>:null}
        </div>:null}
        <div className="subbar mp-subbar">
          <strong>Khám phá Skill</strong>
          <Muted>{vs.length} Skill</Muted>
          <Spacer />
          {activeFilter ? (
            <Button
              label="Bộ lọc đang dùng"
              className="mp-filter-label"
              onClick={mpFilter}
            />
          ) : null}
          <span className="muted mp-source">GitHub</span>
        </div>

        {s.productionMode && (m.refreshing || m.repos.some(r => r.enabled && r.dataOrigin === 'bundled')) ? (
          <div className="mp-notice" role="status" aria-live="polite">
            <Icon name="info" />
            <span>{m.refreshing
              ? 'Đang kiểm tra cập nhật GitHub. Bạn vẫn có thể duyệt danh mục.'
              : m.repos.filter(r => r.enabled && r.dataOrigin === 'bundled').every(r => r.lastCheckedAt)
                ? 'Danh mục đi kèm ứng dụng đã được đối chiếu với phiên bản GitHub.'
                : 'Đang hiển thị danh mục đi kèm ứng dụng; nội dung sẽ được kiểm tra từ GitHub khi có kết nối.'}</span>
          </div>
        ) : null}

        {connection !== 'ready' ? (
          <div className="mp-notice" role="status">
            <Icon name="info" />
            <span>{bannerText}{retryAt ? ` Có thể thử lại từ ${new Date(retryAt).toLocaleTimeString()}.` : ''}</span>
            <Button
              label="Chi tiết"
              onClick={() => openModal('mpNetwork', { reason: connection })}
            />
          </div>
        ) : null}

        {activeFilter ? (
          <div className="mp-chips">
            {m.category !== 'Tất cả' ? (
              <Button
                label={`${m.category} ×`}
                onClick={() =>
                  update((st) => {
                    st.mp.category = 'Tất cả';
                    st.mp.limit = 20;
                    st.mp.selected = null;
                    st.mp.file = '';
                  })
                }
              />
            ) : null}
            {m.status !== 'Tất cả' ? (
              <Button
                label={`${m.status} ×`}
                onClick={() =>
                  update((st) => {
                    st.mp.status = 'Tất cả';
                    st.mp.limit = 20;
                    st.mp.selected = null;
                    st.mp.file = '';
                  })
                }
              />
            ) : null}
            {m.sort !== 'Mặc định' ? (
              <Button
                label={`${m.sort} ×`}
                onClick={() =>
                  update((st) => {
                    st.mp.sort = 'Mặc định';
                    st.mp.limit = 20;
                    st.mp.selected = null;
                    st.mp.file = '';
                  })
                }
              />
            ) : null}
            <Button label="Xóa lọc" className="ghost" onClick={mpResetFilter} />
          </div>
        ) : null}

        <div className="scroll" data-scroll="marketplace">
          {vs.length ? (
            <>
              {vs.slice(0, m.limit).map((x) => {
                const status = mpStatus(s, x);
                const sameName = m.catalog.filter((y) => norm(y.n) === norm(x.n)).length > 1;
                const actionLabel =
                  x.risk === 'blocked'
                    ? 'Bị chặn'
                    : status === 'Chưa tải'
                      ? 'Tải'
                      : status === 'Có cập nhật'
                        ? 'Cập nhật'
                        : status;
                const ariaVerb = actionLabel;

                return (
                  <div
                    key={x.key}
                    className={`skillrow mp-row ${m.selected === x.key ? 'selected' : ''}`.trim()}
                  >
                    <button
                      type="button"
                      className="info"
                      data-focus={`Xem ${x.n}`}
                      aria-label={`Xem ${x.n}`}
                      onClick={() => mpOpen(x)}
                    >
                      <Icon name="file" />
                      <span className="txt">
                        <span className="ellipsis strong" title={x.n}>
                          {x.n}
                        </span>
                        <span className="ellipsis muted" title={x.d}>
                          {x.d}
                        </span>
                        {sameName ? (
                          <span className="ellipsis muted">{x.repo}</span>
                        ) : null}
                      </span>
                    </button>
                    {x.risk === 'blocked' ? (
                      <span className="issue" title="Bị chặn">
                        <Icon name="warning" />
                      </span>
                    ) : null}
                    <Button
                      label={actionLabel}
                      className="mp-action"
                      ariaLabel={`${ariaVerb} ${x.n}`}
                      onClick={() => mpAction(x)}
                    />
                  </div>
                );
              })}

              {vs.length > m.limit ? (
                <div className="mp-load">
                  <Button
                    label="Hiển thị thêm"
                    onClick={() =>
                      update((st) => {
                        st.mp.limit += 20;
                      })
                    }
                  />
                  <Muted>
                    {Math.min(m.limit, vs.length)} / {vs.length}
                  </Muted>
                </div>
              ) : null}
            </>
          ) : (
            <div className="empty">
              <Icon name={m.catalog.length ? 'search' : 'library'} />
              <strong>
                {m.discoveryActive&&m.discoveryPaused?'Chưa xác minh xong':m.catalog.length ? 'Không tìm thấy Skill' : s.productionMode && !s.backendMeta ? 'Đang mở danh mục' : m.repos.length && !m.repos.some(r => r.enabled) ? 'Các nguồn Skill đang tắt' : 'Chưa có danh mục'}
              </strong>
              <Muted>
                {m.catalog.length
                  ? 'Thử từ khóa khác hoặc điều chỉnh bộ lọc.'
                  : 'Làm mới hoặc thêm repository GitHub.'}
              </Muted>
              <Button
                label={m.catalog.length ? 'Xóa bộ lọc' : 'Làm mới danh mục'}
                onClick={() => {
                  if (m.catalog.length) {
                    update((st) => {
                      st.mp.q = '';
                    });
                    mpResetFilter();
                  } else {
                    mpRefresh();
                  }
                }}
              />
              {!m.catalog.length ? (
                <Button label="Quản lý kho" onClick={() => openModal('mpRepos')} />
              ) : null}
            </div>
          )}
        </div>
      </section>

      {selectedSkill ? <MarketplaceDetailPane skill={selectedSkill} /> : null}
    </>
  );
};
