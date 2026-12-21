import React from 'react';
import type { ModalType } from '../../types/models';
import { useApp } from '../../state/AppContext';
import { isEditorDiscardLocked } from '../../services/mock/libraryService';
import { DialogShell } from '../common/DialogShell';
import { useCoreModalContent, type ModalContentResult } from './CoreModals';
import { useMarketplaceModalContent } from './MarketplaceModals';
import { useCloudModalContent } from './CloudModals';
import { useScanModalContent } from './ScanModals';

export type ModalGroup = 'cloud' | 'scan' | 'mp' | 'core';

export function resolveModalGroup(m: ModalType): ModalGroup {
  if (m.startsWith('cloud')) return 'cloud';
  if (m.startsWith('scan') && m !== 'scan') return 'scan';
  if (m.startsWith('mp')) return 'mp';
  return 'core';
}

const ModalFrame: React.FC<{ modalType: ModalType; content: ModalContentResult | null }> = ({
  modalType,
  content,
}) => {
  const { state: s, closeModal } = useApp();
  if (!content)
    content = {
      title: 'Không tìm thấy dữ liệu',
      body: <p>Mục đã chọn không còn khả dụng.</p>,
      foot: null,
    };
  return (
    <DialogShell
      modalType={modalType}
      title={content.title}
      error={s.draft.err}
      canClose={(modalType !== 'progress' || Boolean(s.draft.opId)) && !(modalType === 'discard' && isEditorDiscardLocked(s))}
      onClose={closeModal}
      footer={content.foot}
    >
      {content.body}
    </DialogShell>
  );
};

const CloudModalRenderer: React.FC<{ modalType: ModalType }> = ({ modalType }) => (
  <ModalFrame modalType={modalType} content={useCloudModalContent(modalType)} />
);

const ScanModalRenderer: React.FC<{ modalType: ModalType }> = ({ modalType }) => (
  <ModalFrame modalType={modalType} content={useScanModalContent(modalType)} />
);

const MarketplaceModalRenderer: React.FC<{ modalType: ModalType }> = ({ modalType }) => (
  <ModalFrame modalType={modalType} content={useMarketplaceModalContent(modalType)} />
);

const CoreModalRenderer: React.FC<{ modalType: ModalType }> = ({ modalType }) => (
  <ModalFrame modalType={modalType} content={useCoreModalContent(modalType)} />
);

export const ModalHost: React.FC = () => {
  const { state: s } = useApp();
  const m = s.modal;
  if (!m) return null;

  const group = resolveModalGroup(m);
  if (group === 'cloud') return <CloudModalRenderer modalType={m} />;
  if (group === 'scan') return <ScanModalRenderer modalType={m} />;
  if (group === 'mp') return <MarketplaceModalRenderer modalType={m} />;
  return <CoreModalRenderer modalType={m} />;
};
