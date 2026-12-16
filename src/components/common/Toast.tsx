import React from 'react';
import { Icon } from '../icons/Icon';
import { IconButton } from './FormControls';

export const Toast: React.FC<{ message: string; onClose: () => void }> = ({
  message,
  onClose,
}) => {
  if (!message) return null;
  return (
    <div className="toast" role="status">
      <Icon name="info" />
      <span>{message}</span>
      <IconButton icon="close" label="Đóng thông báo" onClick={onClose} className="ghost" />
    </div>
  );
};
