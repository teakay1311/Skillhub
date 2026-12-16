import React from 'react';
import { useApp } from '../../state/AppContext';
import { Icon, type IconName } from '../icons/Icon';
import { Button, IconButton } from '../common/FormControls';
import { cloudStatus } from '../../services/mock/cloudService';

const NavButton: React.FC<{
  label: string;
  icon: IconName;
  active: boolean;
  collapsed: boolean;
  onClick: () => void;
  count?: number;
}> = ({ label, icon, active, collapsed, onClick, count }) => (
  <button
    type="button"
    className={`nav ${active ? 'active' : ''}`.trim()}
    data-focus={label}
    title={label}
    aria-label={label}
    aria-current={active ? 'page' : undefined}
    onClick={onClick}
  >
    <Icon name={icon} />
    {collapsed ? null : (
      <>
        <span className="name">{label}</span>
        {count !== undefined ? <span className="count">{count}</span> : null}
      </>
    )}
  </button>
);

export const Sidebar: React.FC = () => {
  const { state: s, update, nav, guard, openModal } = useApp();
  const c = s.cloud;
  const accountName = c.connected ? c.account.name : 'Kết nối';
  const status = cloudStatus(s);
  const statusIcon: IconName =
    status === 'Đã đồng bộ'
      ? 'check'
      : status === 'Có xung đột' || status === 'Cần kết nối lại'
        ? 'warning'
        : status === 'Tạm dừng'
          ? 'clock'
          : 'refresh';

  const handleToggleSidebar = () => {
    update((st) => {
      if (window.matchMedia('(max-width:849px)').matches) {
        st.collapsed = false;
        st.expanded = !st.expanded;
      } else {
        st.collapsed = !st.collapsed;
        st.expanded = false;
      }
    });
  };

  return (
    <aside
      className={`sidebar ${s.collapsed ? 'collapsed' : ''} ${s.expanded ? 'expanded' : ''}`.trim()}
    >
      <div className="sidehead">
        <IconButton
          icon={
            (
              typeof window !== 'undefined' && window.matchMedia?.('(max-width:849px)').matches
                ? !s.expanded
                : s.collapsed
            )
              ? 'expand'
              : 'collapse'
          }
          label="Thu gọn / mở sidebar"
          onClick={handleToggleSidebar}
          className="ghost"
        />
      </div>

      <NavButton
        label="Thư viện"
        icon="library"
        active={s.page === 'library' && s.group === 'Tất cả'}
        collapsed={s.collapsed}
        onClick={() => guard(() => nav('library'))}
      />
      <NavButton
        label="Marketplace"
        icon="store"
        active={s.page === 'marketplace'}
        collapsed={s.collapsed}
        onClick={() => guard(() => nav('marketplace'))}
      />
      <NavButton
        label="AI Agents"
        icon="bot"
        active={s.page === 'agents'}
        collapsed={s.collapsed}
        onClick={() => guard(() => nav('agents'))}
      />

      {!s.collapsed ? (
        <>
          <div className="grouphead">
            <span>Nhóm Skill</span>
            <IconButton
              icon="plus"
              label="Thêm nhóm"
              onClick={() => openModal('group', { mode: 'add', name: '' })}
              className="ghost"
            />
          </div>
          <div className="groups" data-scroll="groups">
            {s.groups.map((g) => (
              <NavButton
                key={g}
                label={g}
                icon="folder"
                active={s.page === 'library' && s.group === g}
                collapsed={false}
                count={s.items.filter((v) => v.g === g).length}
                onClick={() => guard(() => nav('library', g))}
              />
            ))}
          </div>
          {s.page === 'library' && !['Tất cả', 'Chưa phân nhóm'].includes(s.group) ? (
            <div className="managegroup">
              <Button
                label="Quản lý nhóm"
                icon="edit"
                className="full"
                onClick={() =>
                  openModal('group', { mode: 'edit', old: s.group, name: s.group })
                }
              />
            </div>
          ) : null}
        </>
      ) : null}

      <div className="bottom">
        <NavButton
          label="Cài đặt"
          icon="settings"
          active={s.page === 'settings'}
          collapsed={s.collapsed}
          onClick={() => guard(() => nav('settings'))}
        />

        <button
          type="button"
          className="nav cloud-account"
          data-focus={c.connected ? 'Kho iCloud Drive' : 'Kết nối'}
          aria-label={c.connected ? 'Kho iCloud Drive' : 'Kết nối'}
          title={c.connected ? `${accountName} · ${status}` : accountName}
          onClick={() =>
            guard(() => openModal(c.connected ? 'cloudAccount' : 'cloudConnect'))
          }
        >
          {c.connected ? (
            <span className="account-avatar">{accountName.charAt(0)}</span>
          ) : (
            <Icon name="user" />
          )}
          {!s.collapsed ? (
            <span className="account-text">
              <span className="ellipsis strong">{accountName}</span>
              {c.connected ? <span className="ellipsis muted">{status}</span> : null}
            </span>
          ) : null}
          {c.connected ? (
            <span className="account-state" title={status}>
              <Icon name={statusIcon} />
            </span>
          ) : null}
        </button>
      </div>
    </aside>
  );
};
