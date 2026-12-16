import React from 'react';
import { WIDE_MODALS, type ModalType } from '../../types/models';
import { IconButton } from './FormControls';

export const DialogShell: React.FC<{
  modalType: ModalType;
  title: string;
  error?: string;
  canClose?: boolean;
  onClose: () => void;
  footer: React.ReactNode;
  children: React.ReactNode;
}> = ({ modalType, title, error, canClose = true, onClose, footer, children }) => {
  const isWide = WIDE_MODALS.has(modalType);

  return (
    <div className="overlay">
      <section
        className={`dialog ${isWide ? 'wide' : ''}`.trim()}
        role="dialog"
        tabIndex={-1}
        aria-modal="true"
        aria-labelledby="dialog-title"
      >
        <div className="dialoghead">
          <h2 id="dialog-title">{title}</h2>
          {canClose && (
            <IconButton icon="close" label="Đóng hộp thoại" onClick={onClose} className="ghost" />
          )}
        </div>
        <div className="dialogbody" data-scroll={`dialog-${modalType}`}>
          {children}
          {error ? (
            <p className="alert" role="alert">
              {error}
            </p>
          ) : null}
        </div>
        <div className="dialogfoot">{footer}</div>
      </section>
    </div>
  );
};
