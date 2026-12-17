import React, { useEffect } from 'react';
import { useApp } from '../../state/AppContext';
import { mpGet, mpStatus, mpVisible } from '../../services/mock/marketplaceService';
import { norm } from '../../services/validation';
import { Icon } from '../icons/Icon';
import { Button, IconButton, Muted, Spacer } from '../common/FormControls';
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
    mpFilter,
    mpResetFilter,
  } = useApp();

  const m = s.mp;
  const vs = mpVisible(s);
  const selectedSkill = mpGet(s, m.selected);
  const sourceSchedule = m.repos.map(r => `${r.repoId || r.repo}:${r.enabled}:${r.nextRefreshAt || ''}`).join('|');
  useEffect(() => {
    if (!s.productionMode) return;
    mpEnsureCatalog?.();
    const online = () => mpEnsureCatalog?.();
    window.addEventListener('online', online);
    return () => window.removeEventListener('online', online);
  }, [s.productionMode, s.backendMeta?.workspaceUuid, s.library, sourceSchedule]);
  const activeFilter =
    m.category !== 'Tất cả' || m.status !== 'Tất cả' || m.sort !== 'Mặc định';

  const bannerText =
    m.connection === 'rate'
      ? 'Đã chạm giới hạn truy cập GitHub. Hiển thị danh mục đã lưu.'
      : m.connection === 'error'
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

        {m.connection !== 'ready' ? (
          <div className="mp-notice" role="status">
            <Icon name="info" />
            <span>{bannerText}</span>
            <Button
              label="Chi tiết"
              onClick={() => openModal('mpNetwork', { reason: m.connection })}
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
                {m.catalog.length ? 'Không tìm thấy Skill' : s.productionMode && !s.backendMeta ? 'Đang mở danh mục' : m.repos.length && !m.repos.some(r => r.enabled) ? 'Các nguồn Skill đang tắt' : 'Chưa có danh mục'}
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
