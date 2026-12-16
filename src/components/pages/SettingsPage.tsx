import React from 'react';
import { useApp } from '../../state/AppContext';
import { cloudDevices, cloudStatus } from '../../services/mock/cloudService';
import { tauriBackend } from '../../services/tauri/tauriBackend';
import { Button, CheckInput, Muted } from '../common/FormControls';

export const SettingsPage: React.FC = () => {
  const { state: s, update, runBackend, openModal, cloudRun } = useApp();
  const c = s.cloud;

  const sections: Array<[string, Array<[string, string, string, () => void]>]> = [
    [
      'Lưu trữ',
      [
        [
          'Thư mục thư viện',
          s.library,
          'Thay đổi',
          () => openModal('storage', { path: s.library }),
        ],
      ],
    ],
    [
      'Giao diện',
      [
        [
          'Ngôn ngữ',
          s.lang,
          'Thay đổi',
          () => openModal('language', { value: s.lang }),
        ],
      ],
    ],
    [
      'Dữ liệu',
      [
        [
          'Sao lưu',
          'Toàn bộ Skill, nhóm và cấu hình',
          'Sao lưu',
          () => openModal('backup', { location: '~/Downloads/' }),
        ],
        [
          'Khôi phục',
          'Khôi phục từ bản sao lưu',
          'Khôi phục',
          () => openModal('restore', { stage: 'source', file: '' }),
        ],
        [
          'Thùng rác',
          `${s.trash.length} Skill có thể khôi phục`,
          'Mở',
          () => openModal('trash'),
        ],
      ],
    ],
    [
      'Hệ thống',
      [
        [
          'Nhật ký lỗi',
          'Thông tin lỗi và thao tác gần đây',
          'Xem',
          () => openModal('logs'),
        ],
      ],
    ],
  ];

  return (
    <section className="page">
      <div className="toolbar">
        <span className="title">Cài đặt</span>
      </div>

      <div className="pagebody" data-scroll="settings">
        <h3>Tài khoản và đồng bộ</h3>
        <div className="settingrow">
          <div className="grow">
            <strong>{c.signed ? 'Tài khoản Google' : 'Đồng bộ dữ liệu'}</strong>
            <Muted>
              {c.signed
                ? `${c.account.name} · ${c.account.email}`
                : 'Đăng nhập để khôi phục thư viện trên máy khác.'}
            </Muted>
          </div>
          <Button
            label={c.signed ? 'Quản lý' : 'Đăng nhập'}
            onClick={() => openModal(c.signed ? 'cloudAccount' : 'cloudLogin')}
          />
        </div>

        {c.signed ? (
          <>
            <div className="settingrow">
              <div className="grow">
                <strong>Tự động đồng bộ</strong>
                <Muted>
                  {s.productionMode
                    ? 'Tự động đồng bộ khi có thay đổi (debounce 5 giây, định kỳ 15 phút)'
                    : 'Khi ứng dụng đang mở · tùy chọn mô phỏng'}
                </Muted>
              </div>
              <CheckInput
                label="Tự động đồng bộ"
                checked={c.auto}
                onChange={() => {
                  if (s.productionMode) {
                    void runBackend(() => tauriBackend.syncSetSettings({ autoSync: !c.auto }));
                    return;
                  }
                  update((st) => {
                    st.cloud.auto = !st.cloud.auto;
                  });
                }}
              />
            </div>

            <div className="settingrow">
              <div className="grow">
                <strong>Trạng thái</strong>
                <Muted>{cloudStatus(s)}</Muted>
              </div>
              <Button label="Đồng bộ ngay" icon="refresh" onClick={cloudRun} />
            </div>

            <div className="settingrow">
              <div className="grow">
                <strong>Thiết bị và hồ sơ cài đặt</strong>
                <Muted>
                  {s.productionMode
                    ? `${cloudDevices(s).length} thiết bị đã đồng bộ`
                    : `${cloudDevices(s).length} hồ sơ mẫu`}
                </Muted>
              </div>
              <Button
                label="Quản lý thiết bị"
                onClick={() => openModal('cloudDevices')}
              />
            </div>

            <div className="settingrow">
              <div className="grow">
                <strong>Dữ liệu Google Drive</strong>
                <Muted>
                  {s.productionMode
                    ? `${c.remoteSkillCount ?? 0} Skill · dữ liệu riêng appDataFolder`
                    : `${c.remote?.items.length || 0} Skill · dung lượng sẽ đọc từ Drive`}
                </Muted>
              </div>
              <Button
                label="Quản lý dữ liệu"
                onClick={() => openModal('cloudData')}
              />
            </div>
          </>
        ) : null}

        <h3>Quét Skill</h3>
        <div className="settingrow">
          <div className="grow">
            <strong>Kiểm tra thay đổi khi ứng dụng đang mở</strong>
            <Muted>Chỉ theo dõi thư mục đã đăng ký.</Muted>
          </div>
          <CheckInput
            label="Theo dõi thư mục"
            checked={s.scan.watch}
            onChange={() => {
              if (s.productionMode) {
                void runBackend(() =>
                  tauriBackend.settingsUpdate({ watchEnabled: !s.scan.watch }),
                );
                return;
              }
              update((st) => {
                st.scan.watch = !st.scan.watch;
              });
            }}
          />
        </div>
        <div className="settingrow">
          <div className="grow">
            <strong>Phạm vi quét</strong>
            <Muted>{s.scan.roots.length} thư mục Project / tùy chỉnh</Muted>
          </div>
          <Button label="Quản lý" onClick={() => openModal('scanRoots')} />
        </div>

        {sections.map(([sectionTitle, rows]) => (
          <React.Fragment key={sectionTitle}>
            <h3>{sectionTitle}</h3>
            {rows.map(([name, desc, actionLabel, onClick]) => (
              <div key={name} className="settingrow">
                <div className="grow">
                  <strong>{name}</strong>
                  <Muted>{desc}</Muted>
                </div>
                <Button label={actionLabel} onClick={onClick} />
              </div>
            ))}
          </React.Fragment>
        ))}
      </div>
    </section>
  );
};
