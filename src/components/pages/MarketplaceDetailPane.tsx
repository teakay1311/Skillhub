import React from 'react';
import type { MarketplaceSection, MarketplaceSkill } from '../../types/models';
import { useApp } from '../../state/AppContext';
import { mpStatus } from '../../services/mock/marketplaceService';
import { marketplaceDetailLoad } from '../../services/tauri/stateBridge';
import { Button, IconButton, Muted, Spacer } from '../common/FormControls';

export const MarketplaceDetailPane: React.FC<{ skill: MarketplaceSkill }> = ({ skill: p }) => {
  const { state: s, update, openModal, mpClose, mpAction } = useApp();
  const m = s.mp;
  const status = mpStatus(s, p);
  const loaded = p.contentLoaded !== false;
  const load = marketplaceDetailLoad(s, p);
  const loading = !loaded && load?.status === 'loading';

  const setSection = (sec: MarketplaceSection) =>
    update((st) => {
      st.mp.section = sec;
      st.mp.file = '';
    });

  const facts: Array<[string, string]> = [
    ['Đường dẫn', p.path],
    ['Bản nguồn', p.rev],
    [s.productionMode ? 'Ngày cập nhật' : 'Ngày cập nhật (mẫu)', p.date],
    ['Danh mục', p.g],
    ['Giấy phép', p.license],
    ['Yêu cầu', p.req || 'Không khai báo'],
    ['Tương thích', s.productionMode ? 'Đã xác minh chuẩn SKILL.md' : 'Chưa xác minh'],
    [
      'Bảo mật',
      p.risk === 'blocked'
        ? s.productionMode
          ? 'Bị chặn do không đạt kiểm tra an toàn'
          : 'Bị chặn trong mẫu'
        : p.risk === 'review'
          ? 'Cần xem xét script'
          : s.productionMode
            ? 'Không phát hiện rủi ro tĩnh'
            : 'Chưa kiểm tra thực tế',
    ],
  ];

  const ctaLabel =
    status === 'Đã tải'
      ? 'Mở thư viện'
      : p.risk === 'blocked'
        ? 'Bị chặn'
        : status === 'Chưa tải'
          ? 'Tải vào thư viện'
          : status === 'Có cập nhật'
            ? 'Cập nhật Skill'
            : status === 'Có trên máy'
              ? 'Xem Skill trên máy'
              : 'Khôi phục Skill';

  return (
    <aside className="detail mp-detail">
      <div className="toolbar">
        <strong>Chi tiết Skill</strong>
        <Spacer />
        <IconButton
          icon="close"
          label="Đóng chi tiết Marketplace"
          className="ghost"
          onClick={mpClose}
        />
      </div>

      <div className="detailbody" data-scroll="mp-detail">
        <h2>{p.n}</h2>
        <Muted>{p.repo}</Muted>
        {s.productionMode && p.statusNote ? <Muted>{p.statusNote}</Muted> : null}
        {!loaded && load?.status === 'error' ? <div role="alert">{load.message}</div> : null}
        {!loaded && !load ? <Muted>Chưa nạp nội dung. Đóng và mở lại chi tiết để tải.</Muted> : null}

        <div className="mp-tabs">
          {(
            [
              ['Tổng quan', 'info'],
              ['SKILL.md', 'content'],
              ['Tệp', 'files'],
            ] as Array<[string, MarketplaceSection]>
          ).map(([label, key]) => (
            <Button
              key={key}
              label={label}
              className={m.section === key ? 'mp-tab current' : 'mp-tab'}
              pressed={m.section === key}
              onClick={() => setSection(key)}
            />
          ))}
        </div>

        {m.section === 'info' ? (
          <>
            <p>{p.d}</p>
            <div className="mp-facts">
              {facts.map(([k, v]) => (
                <div key={k}>
                  <span className="muted">{k}</span>
                  <span>{v}</span>
                </div>
              ))}
            </div>
            <Button
              label="Thông tin nguồn GitHub"
              className="full"
              onClick={() => openModal('mpSource', { key: p.key })}
            />
          </>
        ) : m.section === 'content' ? (
          loaded || loading ? <pre className="markdown mp-code">{loading ? 'Đang nạp nội dung…' : p.md}</pre> : null
        ) : (
          <>
            {loading ? <Muted>Đang nạp danh sách tệp…</Muted> : null}
            {loaded && p.files.map((f) => (
              <Button
                key={f}
                label={f}
                icon="file"
                className="menurow"
                onClick={() =>
                  update((st) => {
                    st.mp.file = f;
                  })
                }
              />
            ))}
            {loaded && m.file ? (
              <pre className="markdown mp-code">
                {m.file === 'SKILL.md'
                  ? p.md
                  : s.productionMode
                    ? `Tệp: ${m.file}\nChỉ đọc — tải Skill vào Thư viện để xem toàn bộ tệp cục bộ.`
                    : `Nội dung tệp mẫu: ${m.file}\nChỉ đọc, không thực thi.`}
              </pre>
            ) : null}
          </>
        )}
      </div>

      <div className="mp-detailfoot">
        <Button
          label={ctaLabel}
          className="primary full"
          disabled={p.risk === 'blocked' && status !== 'Đã tải'}
          onClick={() => mpAction(p)}
        />
      </div>
    </aside>
  );
};
