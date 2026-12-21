import React, { useEffect, useRef } from 'react';
import { useApp } from '../../state/AppContext';
import { getRecords, getSkill } from '../../services/mock/libraryService';
import { mpGet } from '../../services/mock/marketplaceService';
import { tauriBackend } from '../../services/tauri/tauriBackend';
import { byteLength } from '../../services/validation';
import { Icon } from '../icons/Icon';
import { Button, IconButton, Muted, Para, Spacer } from '../common/FormControls';

export const SkillDetailPane: React.FC = () => {
  const {
    state: s,
    update,
    nav,
    openModal,
    install,
    exportSkills,
    notify,
    mpOpen,
    getRawState,
  } = useApp();

  const previewEpoch = useRef(0);
  useEffect(() => { previewEpoch.current++; return () => { previewEpoch.current++; }; }, [s.detail,s.library,s.backendMeta?.workspaceUuid]);
  const v = getSkill(s, s.detail);
  if (!v) return null;

  const skillRecords = getRecords(s, v.id);
  const mpSkill = v.source ? mpGet(s, v.source.key) : undefined;

  return (
    <aside className="detail">
      <div className="toolbar">
        <strong>Chi tiết Skill</strong>
        <Spacer />
        <IconButton
          icon="close"
          label="Đóng chi tiết"
          className="ghost"
          onClick={() =>
            update((st) => {
              st.detail = null;
            })
          }
        />
      </div>

      <div className="detailbody" data-scroll="detail">
        <h2>{v.n}</h2>
        <Muted>
          {v.g} · {byteLength(v.md)} B
        </Muted>
        <Para>{v.d}</Para>

        {v.source ? (
          <div className="section">
            <h3>Nguồn Skill</h3>
            <Muted>{v.source.repo}</Muted>
            <Muted>{v.source.rev}</Muted>
            {mpSkill ? (
              <Button
                label="Xem trên Marketplace"
                className="full"
                onClick={() => {
                  nav('marketplace');
                  mpOpen(mpSkill);
                }}
              />
            ) : null}
          </div>
        ) : null}

        <Button
          label="Sửa thông tin"
          icon="edit"
          className="full"
          onClick={() =>
            openModal('metadata', {
              id: v.id,
              name: v.n,
              description: v.d,
              group: v.g,
            })
          }
        />

        <div className="section">
          <h3>Cài đặt</h3>
          {s.agents.map((a) => {
            const count = skillRecords.filter((r) => r.agent === a.n).length;
            return (
              <div key={a.n} className="lineitem">
                <Icon name="terminal" />
                <span className="grow">{a.n}</span>
                <Muted>{count ? `${count} vị trí` : 'Chưa cài'}</Muted>
              </div>
            );
          })}
          <Button
            label="Quản lý cài đặt"
            className="primary full"
            onClick={() => install([v.id], 'manage')}
          />
          {skillRecords
            .filter((r) => r.status !== 'ok')
            .map((r, idx) => (
              <div key={`${r.agent}-${r.scope}-${r.project}-${idx}`} className="lineitem">
                <span className="grow issue">
                  {r.agent} · {r.scope} · {r.status === 'update' ? 'Cần cập nhật' : 'Xung đột'}
                </span>
                <Button
                  label="Xử lý"
                  onClick={() =>
                    openModal('conflict', {
                      ids: [v.id],
                      target: r.agent,
                      scope: r.scope,
                      project: r.project,
                      physicalKey: r.physicalKey,
                      ownership: r.ownership,
                    })
                  }
                />
              </div>
            ))}
        </div>

        <div className="section">
          <h3>Tệp Skill</h3>
          {s.productionMode && v.files?.length ? (
            v.files.map((relPath) => (
              <Button
                key={relPath}
                label={relPath}
                icon={relPath.endsWith('/') ? 'folder' : 'file'}
                className="menurow"
                onClick={() => {
                  const epoch = ++previewEpoch.current;
                  const owner = {root:s.library,workspace:s.backendMeta?.workspaceUuid,id:v.id,uuid:v.uuid};
                  const current = () => { const st=getRawState(); return epoch===previewEpoch.current && st.library===owner.root && st.backendMeta?.workspaceUuid===owner.workspace && st.detail===owner.id && getSkill(st,st.detail)?.uuid===owner.uuid; };
                  if (relPath === 'SKILL.md') {
                    update((st) => {
                      st.editor = { id: v.id, mode: 'view', text: v.md };
                    });
                  } else if (v.uuid) {
                    void tauriBackend
                      .skillReadFilePreview(v.uuid, relPath)
                      .then((preview) => {
                        if (!current()) return;
                        openModal('files', {
                          folder: relPath,
                          id: v.id,
                          previewContent: preview.content,
                          previewBinary: preview.is_binary,
                          previewTruncated: preview.truncated,
                          previewRedacted: preview.redacted,
                        });
                      })
                      .catch((err) => {
                        if (!current()) return;
                        openModal('error', {
                          title: 'Không thể đọc tệp',
                          message: String(err?.message || err),
                        });
                      });
                  }
                }}
              />
            ))
          ) : (
            (['SKILL.md', 'references/', 'scripts/'] as const).map((f, i) => (
              <Button
                key={f}
                label={f}
                icon={i ? 'folder' : 'file'}
                className="menurow"
                onClick={() => {
                  if (!i) {
                    update((st) => {
                      st.editor = { id: v.id, mode: 'view', text: v.md };
                    });
                  } else {
                    openModal('files', { folder: f, id: v.id });
                  }
                }}
              />
            ))
          )}
        </div>

        <div className="section actions">
          <Button label="Xuất" icon="upload" onClick={() => exportSkills([v.id])} />
          <Button
            label="Thư mục"
            icon="folder"
            onClick={() => {
              if (s.productionMode && v.uuid) {
                void tauriBackend
                  .skillPackageFolder(v.uuid)
                  .then((folder) => tauriBackend.revealInFinder(folder))
                  .catch((err) =>
                    openModal('error', {
                      title: 'Không thể mở thư mục',
                      message: String(err?.message || err),
                    }),
                  );
              } else {
                notify('Mô phỏng mở thư mục Skill.');
              }
            }}
          />
          <Button
            label="Xóa khỏi thư viện"
            icon="trash"
            className="danger"
            onClick={() => openModal('delete', { ids: [v.id] })}
          />
        </div>
      </div>
    </aside>
  );
};
