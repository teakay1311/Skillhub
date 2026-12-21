import React, { useEffect } from 'react';
import { Button, Muted } from '../common/FormControls';
import { useApp } from '../../state/AppContext';

export const GitHubConnectionSettings: React.FC = () => {
  const { state, githubActivity, refreshGitHubStatus, runGitHubAction } = useApp();
  const status = state.githubConnection;
  const { operation, checking, message } = githubActivity;
  useEffect(() => { void refreshGitHubStatus(); }, [refreshGitHubStatus]);
  const disconnecting = operation === 'disconnect';
  const cancelling = operation === 'cancel';
  const connecting = operation === 'connect' || status?.state === 'connecting';
  const connected = status?.state === 'connected';
  let title = 'Kết nối GitHub tùy chọn';
  if (disconnecting) title = 'Đang ngắt kết nối GitHub…';
  else if (cancelling) title = 'Đang hủy đăng nhập…';
  else if (connecting) title = 'Đang chờ đăng nhập trên trình duyệt';
  else if (connected) title = `Đã kết nối GitHub: ${status.login}`;
  else if (checking && !status) title = 'Đang đọc trạng thái GitHub…';
  return <>
    <h3>GitHub Marketplace</h3>
    <div className="settingrow">
      <div className="grow">
        <strong>{title}</strong>
        <Muted>Chỉ tìm và tải repository công khai. Có thể tiếp tục dùng danh mục đã lưu khi không đăng nhập.</Muted>
        {status && !status.configured ? <Muted>Bản ứng dụng này chưa được cấu hình dịch vụ đăng nhập GitHub.</Muted> : null}
        {status?.state === 'disconnect_pending' ? <Muted>Đã ngừng dùng token; chưa xóa được token trong Keychain. Hãy thử ngắt lại.</Muted> : null}
        {message || status?.message ? <div role="status">{message || status?.message}</div> : null}
        {status?.quotas?.map(q => <Muted key={q.resource}>{q.resource}: còn {q.remaining}/{q.limit} yêu cầu; đặt lại lúc {new Date(q.reset_at * 1000).toLocaleTimeString()}.</Muted>)}
      </div>
      {disconnecting ? <Button label="Đang ngắt GitHub…" disabled /> : connecting || cancelling ?
        <Button label={cancelling ? 'Đang hủy đăng nhập…' : 'Hủy đăng nhập'} disabled={cancelling} onClick={() => void runGitHubAction('cancel')} /> : <>
        <Button label={connected ? 'Đổi tài khoản GitHub' : 'Kết nối GitHub'} disabled={!status?.configured || checking} onClick={() => void runGitHubAction('connect')} />
        {connected || status?.state === 'disconnect_pending' || status?.state === 'reconnect' ? <Button label="Ngắt GitHub trên máy này" onClick={() => void runGitHubAction('disconnect')} /> : null}
      </>}
    </div>
  </>;
};
