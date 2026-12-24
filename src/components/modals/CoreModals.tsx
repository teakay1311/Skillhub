import { editorSession } from '../../services/tauri/editorSession';
import {canInstallAgent} from '../../services/agentCapabilities';
import React, { useRef } from 'react';
import type { ModalType } from '../../types/models';
import { groupUuidForName, selectedAgentUuids } from '../../services/tauri/stateBridge';
import { useApp } from '../../state/AppContext';
import { clone, cloudPath, norm } from '../../services/validation';
import { getRecords, getSkill, isEditorDiscardLocked, syncInstallStatus } from '../../services/mock/libraryService';
import {
  SCAN_READY,
  SCAN_SAME,
  SCAN_SHARED,
  scanAt,
  scanPlan,
} from '../../services/mock/scanService';
import {
  tauriBackend,
  type ImportCandidateDto,
  type InstallPlanDto,
} from '../../services/tauri/tauriBackend';
import { Icon } from '../icons/Icon';
import {
  Button,
  Divider,
  Muted,
  Note,
  OptionRow,
  Para,
  SelectField,
  Spacer,
  TextField,
} from '../common/FormControls';

export interface ModalContentResult {
  title: string;
  body: React.ReactNode;
  foot: React.ReactNode;
}

export function useCoreModalContent(m: ModalType): ModalContentResult | null {
  const {
    state: s,
    getRawState,
    update,
    runBackend,
    inspectImport,
    nav,
    openModal,
    closeModal,
    notify,
    openDetail,
    exportSkills,
    showResult,
    runOperation,
    applyInstall,
    guard,
    confirmDiscard,
    scanStart,
  } = useApp();

  const pickZipRef = useRef<HTMLInputElement>(null);
  const pickMdRef = useRef<HTMLInputElement>(null);
  const pickDirRef = useRef<HTMLInputElement>(null);

  const d = s.draft;
  const workspace=s.backendMeta?.workspaceUuid, root=s.library;
  const pickerCurrent=()=>{const now=getRawState();return now.draft===d && now.modal===m && now.backendMeta?.workspaceUuid===workspace && now.library===root;};
  const pickerError=(error:unknown)=>{if(pickerCurrent()) update(st=>{st.draft.err=error instanceof Error?error.message:'Không thể chọn tệp hoặc thư mục. Hãy thử lại.';});};
  const groupId = (name: string) => groupUuidForName(s.backendMeta, name);
  const sameWorkspace = Boolean(d.workspaceUuid && d.workspaceUuid === s.backendMeta?.workspaceUuid);
  const original = s.backendMeta?.groupsByUuid?.[d.originalGroupUuid];
  const currentGroup = sameWorkspace && original && original.name === d.old &&
    original.revision === d.expectedGroupRevision;
  const staleGroup = () => notify('Nhóm đã thay đổi. Vui lòng mở lại Quản lý nhóm.');
  const targetName = s.productionMode
    ? s.groups.find(name => groupId(name) === d.selectedGroupUuid)
    : d.group || 'Chưa phân nhóm';
  const targetProps = {
    value: targetName ?? '',
    options: targetName ? s.groups : ['', ...s.groups],
    onChange: (name: string) => update(st => {
      st.draft.group = name;
      if (st.productionMode) st.draft.selectedGroupUuid = groupId(name);
    }),
  };
  const ids: number[] = d.ids || [];
  const v = getSkill(s, ids[0]);

  const cancelBtn = <Button label="Hủy" onClick={closeModal} />;
  const doneBtn = <Button label="Xong" className="primary" onClick={closeModal} />;
  const footer = (label: string, onClick: () => void, disabled = false) => (
    <>
      {cancelBtn}
      <Button label={label} className="primary" disabled={disabled} onClick={onClick} />
    </>
  );

  if (m === 'filter') {
    const filterOpts: Array<[string, string]> = [
      ['all', 'Tất cả Skill'],
      ['installed', 'Đã cài đặt'],
      ['none', 'Chưa cài đặt'],
      ['issues', 'Cần cập nhật / xung đột'],
    ];
    const sortOpts: Array<[string, string]> = [
      ['name', 'Tên A–Z'],
      ['desc', 'Tên Z–A'],
    ];
    return {
      title: 'Bộ lọc và sắp xếp',
      body: (
        <>
          {filterOpts.map(([f, label]) => (
            <OptionRow
              key={f}
              label={label}
              checked={d.filter === f}
              radio
              group="filter"
              onChange={() =>
                update((st) => {
                  st.draft.filter = f;
                })
              }
            />
          ))}
          <Divider />
          <strong>Sắp xếp</strong>
          {sortOpts.map(([f, label]) => (
            <OptionRow
              key={f}
              label={label}
              checked={d.sort === f}
              radio
              group="sort"
              onChange={() =>
                update((st) => {
                  st.draft.sort = f;
                })
              }
            />
          ))}
        </>
      ),
      foot: footer('Áp dụng', () => {
        update((st) => {
          if (st.filter !== st.draft.filter) st.selected = [];
          st.filter = st.draft.filter;
          st.sort = st.draft.sort;
        });
        closeModal();
      }),
    };
  }

  if (m === 'group') {
    return {
      title: d.mode === 'add' ? 'Thêm nhóm Skill' : 'Quản lý nhóm',
      body: (
        <>
          <TextField
            label="Tên nhóm"
            fieldKey="group"
            value={d.name || ''}
            onChange={(x) =>
              update((st) => {
                st.draft.name = x;
              })
            }
          />
          {d.mode === 'edit' ? (
            <Button
              label="Xóa nhóm"
              icon="trash"
              className="danger"
              onClick={() => {
                if (s.productionMode && !currentGroup) return staleGroup();
                guard(() => openModal('groupDelete', { ...d }));
              }}
            />
          ) : null}
        </>
      ),
      foot: footer('Lưu', () => {
        const n = String(d.name || '').trim();
        if (
          !n ||
          ['tất cả', 'chưa phân nhóm'].includes(norm(n)) ||
          s.groups.some((g) => norm(g) === norm(n) && g !== d.old)
        ) {
          update((st) => {
            st.draft.err = 'Tên nhóm trống, trùng hoặc thuộc nhóm hệ thống.';
          });
          return;
        }
        if (s.productionMode) {
          if (!sameWorkspace || (d.mode === 'edit' && !currentGroup)) return staleGroup();
          void runBackend(
            () => tauriBackend.groupSave({
              groupUuid: d.originalGroupUuid, name: n, workspaceUuid: d.workspaceUuid,
              expectedRevision: d.expectedGroupRevision, expectedName: d.old,
            }),
            {
              closeModal: true,
              toast: d.mode === 'edit' ? 'Đã đổi tên nhóm.' : 'Đã tạo nhóm mới.',
              onError: (err) => {
                update((st) => {
                  st.draft.err = err.message;
                });
              },
            },
          );
          return;
        }
        update((st) => {
          if (st.draft.mode === 'edit') {
            st.groups = st.groups.map((g) => (g === st.draft.old ? n : g));
            [...st.items, ...st.trash].forEach((item) => {
              if (item.g === st.draft.old) item.g = n;
            });
            if (st.group === st.draft.old) st.group = n;
          } else {
            st.groups.splice(st.groups.length - 1, 0, n);
          }
        });
        closeModal();
      }),
    };
  }

  if (m === 'groupDelete') {
    return {
      title: 'Xóa nhóm',
      body: <Para>Skill trong nhóm sẽ chuyển sang Chưa phân nhóm.</Para>,
      foot: footer('Xóa nhóm', () => {
        if (s.productionMode) {
          if (!currentGroup) return staleGroup();
          void runBackend(() => tauriBackend.groupDelete(
            d.originalGroupUuid, d.old, d.expectedGroupRevision, d.workspaceUuid,
          ), {
            closeModal: true,
            toast: 'Đã xóa nhóm.',
            onSuccess: () => nav('library', 'Chưa phân nhóm'),
          });
          return;
        }
        update((st) => {
          st.groups = st.groups.filter((g) => g !== st.draft.old);
          [...st.items, ...st.trash].forEach((item) => {
            if (item.g === st.draft.old) item.g = 'Chưa phân nhóm';
          });
        });
        nav('library', 'Chưa phân nhóm');
      }),
    };
  }

  if (m === 'metadata') {
    return {
      title: 'Chỉnh sửa thông tin',
      body: (
        <>
          <TextField
            label="Tên hiển thị"
            fieldKey="name"
            value={d.name || ''}
            onChange={(x) =>
              update((st) => {
                st.draft.name = x;
              })
            }
          />
          <TextField
            label="Mô tả ngắn"
            fieldKey="description"
            value={d.description || ''}
            area
            onChange={(x) =>
              update((st) => {
                st.draft.description = x;
              })
            }
          />
          <SelectField
            label="Nhóm Skill"
            fieldKey="metagroup"
            {...targetProps}
          />
          <Muted>Tên hiển thị không thay đổi định danh trong SKILL.md.</Muted>
        </>
      ),
      foot: footer('Lưu', () => {
        if (!String(d.name || '').trim()) {
          update((st) => {
            st.draft.err = 'Tên không được để trống.';
          });
          return;
        }
        if (s.productionMode) {
          const item = s.items.find((v) => v.id === d.id);
          const groupUuid = d.selectedGroupUuid;
          if (!item?.uuid || item.uuid !== d.skillUuid || !Number.isInteger(d.expectedRevision)
              || item.revision !== d.expectedRevision || !groupUuid || !targetName
              || !d.originalGroupUuid || item.groupUuid !== d.originalGroupUuid
              || d.workspaceUuid !== s.backendMeta?.workspaceUuid) {
            update((st) => {
              st.draft.err = 'Skill hoặc nhóm đã thay đổi. Vui lòng mở lại để kiểm tra trước khi lưu.';
            });
            return;
          }
          void runBackend(
            () =>
              tauriBackend.skillUpdateMetadata({
                skillUuid: d.skillUuid,
                displayName: String(d.name).trim(),
                descriptionOverride: d.description || '',
                groupUuid,
                expectedRevision: d.expectedRevision,
              }),
            {
              closeModal: true,
              toast: 'Đã lưu thông tin Skill.',
              onError: (err) => {
                update((st) => {
                  st.draft.err = err.message;
                });
              },
            },
          );
          return;
        }
        update((st) => {
          const item = getSkill(st, st.draft.id);
          if (item) {
            item.n = String(st.draft.name).trim();
            item.d = st.draft.description;
            item.g = st.draft.group;
          }
        });
        closeModal();
        notify('Đã lưu thông tin mẫu.');
      }),
    };
  }

  if (m === 'skillMenu' || m === 'bulk') {
    const opts: Array<[string, 'file' | 'edit' | 'upload' | 'folder' | 'trash' | 'download', () => void]> =
      m === 'skillMenu' && v
        ? [
            ['Chi tiết', 'file', () => openDetail(v.id)],
            [
              'Chỉnh sửa thông tin',
              'edit',
              () =>
                openModal('metadata', {
                  id: v.id,
                  name: v.n,
                  description: v.d,
                  group: v.g,
                }),
            ],
            ['Xuất Skill', 'upload', () => exportSkills(ids)],
            ['Di chuyển nhóm', 'folder', () => openModal('move', { ids, group: v.g })],
            [
              'Mở thư mục',
              'folder',
              () => {
                closeModal();
                if (s.productionMode) {
                  if (v.uuid) void runBackend(async () => tauriBackend.revealInFinder(await tauriBackend.skillPackageFolder(v.uuid!)), { refresh: false });
                  return;
                }
                notify('Mô phỏng mở thư mục Skill.');
              },
            ],
            ['Xóa khỏi thư viện', 'trash', () => openModal('delete', { ids })],
          ]
        : [
            [
              'Di chuyển nhóm',
              'folder',
              () => openModal('move', { ids, group: 'Chưa phân nhóm' }),
            ],
            ['Gỡ cài đặt', 'download', () => openModal('uninstall', { ids })],
            ['Xóa khỏi thư viện', 'trash', () => openModal('delete', { ids })],
          ];

    return {
      title: m === 'skillMenu' ? 'Thao tác Skill' : 'Thao tác hàng loạt',
      body: (
        <>
          <Muted>{ids.length === 1 && v ? v.n : `${ids.length} Skill đã chọn`}</Muted>
          {opts.map(([label, ic, fn]) => (
            <Button
              key={label}
              label={label}
              icon={ic}
              className={`menurow ${ic === 'trash' ? 'danger' : ''}`.trim()}
              onClick={fn}
            />
          ))}
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'move') {
    return {
      title: 'Di chuyển nhóm',
      body: (
        <>
          <Para>Chọn nhóm đích cho {ids.length} Skill.</Para>
          <SelectField
            label="Nhóm đích"
            fieldKey="movegroup"
            {...targetProps}
          />
        </>
      ),
      foot: footer('Di chuyển', () => {
        if (s.productionMode) {
          const skillUuids: string[] = d.skillUuids ?? [];
          const active = new Set(s.items.map(item => item.uuid));
          if (!sameWorkspace || !skillUuids.length || skillUuids.length !== ids.length ||
              skillUuids.some((uuid, i) => !uuid || s.backendMeta?.skillUuidById[ids[i]] !== uuid ||
                !active.has(uuid))) {
            return notify('Danh sách Skill đã thay đổi. Vui lòng chọn lại.');
          }
          if (!targetName || !d.selectedGroupUuid) return notify('Nhóm đích đã thay đổi. Vui lòng chọn lại.');
          void runBackend(() => tauriBackend.skillsMoveGroup(skillUuids, d.selectedGroupUuid, d.workspaceUuid), {
            closeModal: true,
            toast: `Đã chuyển ${skillUuids.length} Skill sang ${targetName}.`,
            onSuccess: () => {
              update((st) => {
                st.selected = [];
              });
            },
          });
          return;
        }
        update((st) => {
          ids.forEach((id) => {
            const item = getSkill(st, id);
            if (item) item.g = st.draft.group;
          });
          st.selected = [];
        });
        closeModal();
      }),
    };
  }

  if (m === 'import') {
    const handlePickedFiles = (fileList: FileList | null) => {
      if (s.productionMode || !fileList || !fileList.length) return;
      const arr = [...fileList];
      const src =
        arr
          .map((f) => f.name)
          .slice(0, 3)
          .join(', ') + (arr.length > 3 ? ` + ${arr.length - 3} file` : '');
      update((st) => {
        st.draft.source = src;
        st.draft.stage = 'preview';
      });
    };

    if (d.stage === 'source') {
      return {
        title: 'Nhập Skill',
        body: (
          <>
            <Para>Chọn nguồn Skill từ máy tính.</Para>
            <div
              className="drop"
              id="dropzone"
              onDragOver={(e) => e.preventDefault()}
              onDrop={(e) => {
                e.preventDefault();
                handlePickedFiles(e.dataTransfer.files);
              }}
            >
              <Icon name="upload" />
              <span>Kéo thả file hoặc thư mục tại đây</span>
              <span className="actions">
                <Button
                  label="File ZIP"
                  onClick={() =>
                    s.productionMode ? void inspectImport(false) : pickZipRef.current?.click()
                  }
                />
                <Button
                  label="SKILL.md"
                  onClick={() =>
                    s.productionMode ? void inspectImport(false) : pickMdRef.current?.click()
                  }
                />
                <Button
                  label="Thư mục"
                  onClick={() =>
                    s.productionMode ? void inspectImport(true) : pickDirRef.current?.click()
                  }
                />
              </span>
              <input
                ref={pickZipRef}
                className="fileinput"
                type="file"
                id="pickzip"
                accept=".zip"
                multiple
                tabIndex={-1}
                onChange={(e) => handlePickedFiles(e.target.files)}
              />
              <input
                ref={pickMdRef}
                className="fileinput"
                type="file"
                id="pickmd"
                accept=".md"
                multiple
                tabIndex={-1}
                onChange={(e) => handlePickedFiles(e.target.files)}
              />
              <input
                ref={pickDirRef}
                className="fileinput"
                type="file"
                id="pickdir"
                multiple
                tabIndex={-1}
                {...({ webkitdirectory: '' } as React.InputHTMLAttributes<HTMLInputElement>)}
                onChange={(e) => handlePickedFiles(e.target.files)}
              />
            </div>
            {s.productionMode ? (
              <Note>
                Gói Skill được kiểm tra toàn vẹn (SHA-256, chống zip-slip, quét bí mật tĩnh)
                trước khi lưu vào Thư viện cục bộ. Không tự cài lên AI Agent.
              </Note>
            ) : (
              <Note>
                Prototype chỉ xem tên file được chọn; nội dung và kết quả nhập là dữ liệu mẫu.
                Không ghi file vào máy.
              </Note>
            )}
            <Button
              label="Nhập từ URL GitHub"
              icon="download"
              onClick={() => openModal('mpUrl', { url: '' })}
            />
            {!s.productionMode ? (
              <>
                {' '}
                <Button
                  label="Dùng dữ liệu mẫu"
                  onClick={() =>
                    update((st) => {
                      st.draft.source = 'skills.zip';
                      st.draft.stage = 'preview';
                    })
                  }
                />
              </>
            ) : null}
          </>
        ),
        foot: doneBtn,
      };
    }

    const commitImport = (choices: Record<string, string>) => {
      if (!sameWorkspace || !d.stagingId) return notify('Thư viện đã thay đổi. Vui lòng nhập lại.');
      const candidates = d.candidates as ImportCandidateDto[];
      const decisions = candidates.map(c => ({
        candidate_id: c.candidate_id,
        action: ['conflict', 'trash_match'].includes(c.status)
          ? choices[c.candidate_id] : c.status === 'valid' ? 'import' : 'skip',
      }));
      const needsTarget = decisions.some(v => v.action === 'import' || v.action === 'keep_separate');
      if (needsTarget && (!targetName || !d.selectedGroupUuid)) {
        update(st => Object.assign(st.draft, { stage: 'preview', choices, decisionsReady: true }));
        return notify('Nhóm đích đã thay đổi. Vui lòng chọn lại.');
      }
      void runBackend(
        () => tauriBackend.importCommit({
          stagingId: d.stagingId, workspaceUuid: d.workspaceUuid,
          groupUuid: d.selectedGroupUuid ?? '', candidates, decisions,
        }),
        {
          progressTitle: 'Đang nhập Skill',
          progressMsg: 'Lưu gói đã xác minh vào kho nội dung CAS.',
          onSuccess: summary => showResult(summary.title, summary.message, summary.lines),
        },
      );
    };

    if (d.stage === 'preview') {
      if (s.productionMode && Array.isArray(d.candidates)) {
        const candidates = d.candidates as ImportCandidateDto[];
        const hasConflicts = !d.decisionsReady && candidates.some((c) => ['conflict','trash_match'].includes(c.status));
        return {
          title: 'Nhập Skill',
          body: (
            <>
              <Muted>Nguồn: {d.source}</Muted>
              {candidates.map((c) => (
                <div key={c.candidate_id} className="lineitem">
                  <Icon name={c.status === 'invalid' || c.status === 'sensitive' ? 'warning' : 'file'} />
                  <span className="grow strong">{c.display_name || c.slug}</span>
                  <Muted>{c.reason || c.status}</Muted>
                </div>
              ))}
              <SelectField
                label="Nhóm Skill"
                fieldKey="importgroup"
                {...targetProps}
              />
            </>
          ),
          foot: footer(hasConflicts ? 'Tiếp tục' : 'Nhập', () => {
            if (hasConflicts) {
              update((st) => {
                st.draft.stage = 'conflict';
              });
            } else {
              commitImport(d.choices ?? {});
            }
          }),
        };
      }
      const existing = s.items.some((x) => norm(x.n) === 'writing assistant');
      return {
        title: 'Nhập Skill',
        body: (
          <>
            <Muted>Nguồn: {d.source}</Muted>
            <div className="lineitem">
              <Icon name="file" />
              <span className="grow strong">Writing Assistant</span>
              <Muted>{existing ? 'Trùng hoàn toàn' : 'Hợp lệ'}</Muted>
            </div>
            <div className="lineitem">
              <Icon name="file" />
              <span className="grow strong">Prompt Engineer</span>
              <Muted>Trùng tên</Muted>
            </div>
            <div className="lineitem">
              <Icon name="warning" />
              <span className="grow">Broken Skill</span>
              <Muted>Thiếu SKILL.md</Muted>
            </div>
            <SelectField
              label="Nhóm Skill"
              fieldKey="importgroup"
              value={d.group || 'Chưa phân nhóm'}
              options={s.groups}
              onChange={(x) =>
                update((st) => {
                  st.draft.group = x;
                })
              }
            />
          </>
        ),
        foot: footer('Tiếp tục', () =>
          update((st) => {
            st.draft.stage = 'conflict';
          }),
        ),
      };
    }

    const pendingConflicts = (d.candidates as ImportCandidateDto[] | undefined)?.filter(c => ['conflict','trash_match'].includes(c.status)) ?? [];
    const currentConflict = pendingConflicts[d.conflictIndex ?? 0];
    const isEditorConflict = d.caller === 'editor';
    const conflictChoices = [
      isEditorConflict ? 'Quay lại trình soạn thảo (giữ bản nháp)' : 'Bỏ qua Skill trùng tên',
      'Thay thế bản trong thư viện',
      'Giữ riêng dưới tên hiển thị khác',
    ];
    return {
      title: isEditorConflict ? 'Xung đột khi lưu SKILL.md' : 'Nhập Skill',
      body: (
        <>
          <Para>
            {isEditorConflict
              ? `${d.editorSkillName || 'Skill'} đã thay đổi hoặc bị xóa trong Thư viện khi bạn đang soạn thảo. ${d.editorReason || ''}`
              : s.productionMode ? [currentConflict?.display_name,currentConflict?.reason].filter(Boolean).join(' · ') : 'Prompt Engineer có tên trùng nhưng khác nội dung.'}
          </Para>
          {conflictChoices.map((label, i) => (
            <OptionRow
              key={label}
              label={label}
              checked={(d.choice ?? (isEditorConflict ? 2 : 0)) === i}
              disabled={(isEditorConflict || currentConflict?.status === 'trash_match') && i === 1}
              extra={isEditorConflict && i === 1 ? 'Không hỗ trợ ghi đè trong xung đột trình soạn thảo' : undefined}
              radio
              group="options"
              onChange={() =>
                update((st) => {
                  st.draft.choice = i;
                })
              }
            />
          ))}
          <Note>
            {isEditorConflict
              ? 'Chọn "Giữ riêng" để tạo một Skill mới kết hợp tệp tài nguyên cũ và nội dung SKILL.md bạn đang chỉnh sửa.'
              : 'Không ghi đè bản cài Agent. Skill đã cài sẽ được đánh dấu cần cập nhật nếu nội dung thay đổi.'}
          </Note>
        </>
      ),
      foot: footer(isEditorConflict ? 'Xác nhận' : 'Nhập', () => {
        const importChoice = d.choice ?? (isEditorConflict ? 2 : 0);
        if (isEditorConflict) {
          if (importChoice === 2 && d.editorSkillUuid) {
            void runBackend(async () => {
              const current=getRawState();
              const session=editorSession(current,getRawState,String(d.editorSkillUuid));
              const text=current.editor?.text ?? String(d.editorDraftText || '');
              const result=await session.save(text,true);
              // The new Skill is durable even if the following readback fails.
              update(st=>{if(result.outcome==='saved' && st.library===session.context.storage_root
                && st.backendMeta?.workspaceUuid===session.context.workspace_uuid
                && st.editor?.sessionId===session.context.session_id)st.editor=null;});
              return result;
            },
              {
                closeModal: true,
                toast: 'Đã lưu thành Skill mới độc lập từ bản nháp.',
                onSuccess: (result) => {
                  update((st) => {
                    const id = result.skill && st.backendMeta?.idBySkillUuid[result.skill.skill_uuid];
                    if (id !== undefined && !st.editor) {
                      st.detail = id;
                      st.editor = null;
                    }
                  });
                },
              },
            );
          } else {
            // Skip / return to editor keeping dirty draft intact (§22.1)
            closeModal();
          }
          return;
        }
        if (s.productionMode && Array.isArray(d.candidates)) {
          const candidates = d.candidates as ImportCandidateDto[];
          const action =
            importChoice === 1 ? 'replace' : importChoice === 2 ? 'keep_separate' : 'skip';
          const choices = { ...d.choices, [currentConflict.candidate_id]: action };
          if ((d.conflictIndex ?? 0) + 1 < pendingConflicts.length) {
            update(st => Object.assign(st.draft, {choices, conflictIndex:(d.conflictIndex ?? 0)+1, choice:0}));
            return;
          }
          commitImport(choices);
          return;
        }
        const importGroup = d.group || 'Chưa phân nhóm';
        runOperation('Đang nhập Skill', 'Kiểm tra cấu trúc và dữ liệu mẫu.', (st) => {
          let added = 0;
          if (![...st.items, ...st.trash].some((x) => norm(x.n) === 'writing assistant')) {
            st.items.push({
              id: st.nextId++,
              n: 'Writing Assistant',
              d: 'Hỗ trợ viết và biên tập nội dung.',
              g: importGroup,
              a: [],
              status: 'ok',
              md: '---\nname: writing-assistant\ndescription: Hỗ trợ viết nội dung\n---\n# Writing Assistant',
            });
            added++;
          }
          const old = st.items.find((x) => x.id === 3);
          if (importChoice === 1 && old) {
            old.md += '\nCập nhật mẫu.';
            getRecords(st, old.id).forEach((r) => {
              if (r.status !== 'conflict') r.status = 'update';
            });
          } else if (
            importChoice === 2 &&
            !st.items.some((x) => x.n === 'Prompt Engineer (bản nhập)') &&
            old
          ) {
            st.items.push({
              ...clone(old),
              id: st.nextId++,
              n: 'Prompt Engineer (bản nhập)',
              a: [],
              status: 'ok',
              g: importGroup,
            });
            added++;
          }
          syncInstallStatus(st);
          st.group = 'Tất cả';
          st.selected = [];
          st.logs.push({ title: 'Kết quả nhập', msg: `Đã nhập ${added} Skill mẫu.` });
          st.modal = 'result';
          st.draft = {
            title: 'Kết quả nhập',
            msg: `Đã nhập ${added} Skill mẫu.`,
            lines: ['Skill trùng hoàn toàn được bỏ qua.', 'Không tạo file thật.'],
          };
        });
      }),
    };
  }

  if (m === 'export') {
    return {
      title: 'Xuất Skill',
      body: (
        <>
          <Para>{ids.length} Skill · Bao gồm toàn bộ tệp và tài nguyên.</Para>
          {(['ZIP', 'Thư mục'] as const).map((fmt) => (
            <OptionRow
              key={fmt}
              label={fmt}
              checked={d.format === fmt}
              radio
              group="options"
              onChange={() =>
                update((st) => {
                  st.draft.format = fmt;
                })
              }
            />
          ))}
          <TextField
            label="Vị trí xuất"
            fieldKey="location"
            value={d.location || ''}
            onChange={(x) =>
              update((st) => {
                st.draft.location = x;
              })
            }
          />
          {s.productionMode ? (
            <Button
              label={d.format === 'ZIP' ? 'Chọn vị trí lưu tệp ZIP...' : 'Chọn thư mục xuất...'}
              icon="folder"
              onClick={() => {
                const picker =
                  d.format === 'ZIP'
                    ? tauriBackend.saveZipDialog('skills-export.zip', 'Lưu gói xuất Skill')
                    : tauriBackend.pickDirectory('Chọn thư mục xuất Skill');
                void picker.then((picked) => {
                  if (!pickerCurrent()) return;
                  if (typeof picked === 'string' && picked) {
                    update((st) => {
                      st.draft.location = picked;
                      st.draft.err = '';
                    });
                  }
                }).catch(pickerError);
              }}
            />
          ) : null}
        </>
      ),
      foot: footer('Xuất', () => {
        if (!String(d.location || '').trim()) {
          update((st) => {
            st.draft.err = 'Nhập vị trí xuất.';
          });
          return;
        }
        const fmt = d.format;
        const loc = d.location;
        if (s.productionMode) {
          const skillUuids = ids
            .map((id) => s.backendMeta?.skillUuidById[id])
            .filter((u): u is string => Boolean(u));
          void runBackend(
            () => tauriBackend.exportSkills(skillUuids, fmt === 'ZIP' ? 'zip' : 'dir', loc),
            {
              progressTitle: 'Đang xuất Skill',
              progressMsg: 'Đóng gói và kiểm tra không ghi đè tệp hiện có.',
              refresh: false,
              onSuccess: (summary) => showResult(summary.title, summary.message, summary.lines),
            },
          );
          return;
        }
        runOperation('Đang xuất Skill', 'Chuẩn bị dữ liệu mẫu.', (st) => {
          const msg = `Mô phỏng xuất ${ids.length} Skill dạng ${fmt}.`;
          st.logs.push({ title: 'Kết quả xuất', msg });
          st.modal = 'result';
          st.draft = {
            title: 'Kết quả xuất',
            msg,
            lines: [`Đích: ${loc}`, 'Không tạo file thật.'],
          };
        });
      }),
    };
  }

  if (m === 'install') {
    const targets: string[] = d.targets || [];
    const readinessLabel=s.productionMode && d.scope==='Project' ? 'Kiểm tra đích khi xem trước' : 'Sẵn sàng';
    if (d.stage === 'review') {
      if (s.productionMode && d.livePlan) {
        const livePlan = d.livePlan as InstallPlanDto;
        const groupedSkillIds = [...new Set(livePlan.rows.map((r) => r.skill_uuid))];
        return {
          title: 'Xác nhận cài đặt',
          body: (
            <>
              <Para>
                {ids.length} Skill · {targets.length} Agent
              </Para>
              <Muted>
                Phạm vi: {d.scope}
                {d.scope === 'Project' ? ` · ${d.project}` : ''}
              </Muted>
              <Divider />
              <Muted>
                {livePlan.ready_count} sẵn sàng cài · {livePlan.link_count} liên kết cùng nội dung ·{' '}
                {livePlan.shared_count} dùng chung · {livePlan.blocked_count} bỏ qua / cần xử lý
              </Muted>
              {groupedSkillIds.map((suuid) => {
                const list = livePlan.rows.filter((r) => r.skill_uuid === suuid);
                return (
                  <div key={suuid} className="restore-skill">
                    <strong>{list[0]?.skill_name || 'Skill'}</strong>
                    {list.map((r, idx) => (
                      <div key={`${r.agent_uuid}-${idx}`} className="lineitem scan-row">
                        <div className="grow">
                          {r.agent_name}
                          <Muted>{r.target_path}</Muted>
                        </div>
                        <span
                          className={`scan-state ${
                            r.action.startsWith('blocked') ? 'issue' : 'muted'
                          }`}
                        >
                          {r.reason}
                        </span>
                      </div>
                    ))}
                  </div>
                );
              })}
              <Note>
                Đã kiểm tra đĩa trực tiếp ngay trước khi cài đặt. Không tự ghi đè bản có nội dung
                khác; mục khác nội dung phải cập nhật riêng qua luồng Xử lý xung đột.
              </Note>
            </>
          ),
          foot: (
            <>
              <Button
                label="Quay lại"
                onClick={() =>
                  update((st) => {
                    st.draft.stage = 'choose';
                    st.draft.livePlan = undefined;
                    st.draft.err = '';
                  })
                }
              />
              <Button
                label="Áp dụng"
                className="primary"
                disabled={!livePlan.can_commit}
                onClick={() =>
                  applyInstall(ids, targets, d.scope, d.scope === 'Project' ? String(d.project || '').trim() : '')
                }
              />
            </>
          ),
        };
      }
      const p = d.scope === 'Project' ? cloudPath(d.project) || '' : '';
      const rows = scanPlan(s, ids, targets, d.scope, p);
      const readyCount = rows.filter((r) => r.reason === SCAN_READY).length;
      const sharedCount = rows.filter((r) => r.reason === SCAN_SHARED).length;
      const otherCount = rows.filter(
        (r) => ![SCAN_READY, SCAN_SHARED].includes(r.reason),
      ).length;
      const canApply = rows.some((r) =>
        [SCAN_READY, SCAN_SHARED, SCAN_SAME].includes(r.reason),
      );

      return {
        title: 'Xác nhận cài đặt',
        body: (
          <>
            <Para>
              {ids.length} Skill · {targets.length} Agent
            </Para>
            <Muted>
              Phạm vi: {d.scope}
              {d.scope === 'Project' ? ` · ${d.project}` : ''}
            </Muted>
            <Divider />
            <Muted>
              {readyCount} vị trí sẵn sàng · {sharedCount} dùng chung · {otherCount} bỏ qua
              / cần xử lý
            </Muted>
            {[...new Set(rows.map((r) => r.id))].map((id) => {
              const list = rows.filter((r) => r.id === id);
              return (
                <div key={id} className="restore-skill">
                  <strong>{list[0]?.v?.n || 'Skill'}</strong>
                  {list.map((r, idx) => {
                    const observed = scanAt(s, r.v, r.agent, d.scope, p);
                    return (
                      <div key={`${r.agent}-${idx}`} className="lineitem scan-row">
                        <div className="grow">
                          {r.agent}
                          <Muted>
                            {observed?.l.state === 'present' ? observed.l.path : r.path}
                          </Muted>
                        </div>
                        <span
                          className={`scan-state ${
                            r.reason.includes('Khác nội dung') ? 'issue' : 'muted'
                          }`}
                        >
                          {r.reason}
                        </span>
                      </div>
                    );
                  })}
                </div>
              );
            })}
            <Note>
              Kiểm tra lại vị trí đích ngay trước khi cài, kể cả chưa quét. Không tự ghi đè;
              nếu hai nội dung khác nhau cùng đích, chọn lại từng bản.
            </Note>
          </>
        ),
        foot: (
          <>
            <Button
              label="Quay lại"
              onClick={() =>
                update((st) => {
                  st.draft.stage = 'choose';
                })
              }
            />
            <Button
              label="Áp dụng"
              className="primary"
              disabled={!canApply}
              onClick={() => {
                const proj = d.scope === 'Project' ? cloudPath(d.project) : '';
                if (d.scope === 'Project' && !proj) {
                  update((st) => {
                    st.draft.err = 'Đường dẫn Project không hợp lệ.';
                  });
                  return;
                }
                applyInstall(ids, targets, d.scope, proj || '');
              }}
            />
          </>
        ),
      };
    }

    return {
      title: 'Cài đặt Skill',
      body: (
        <>
          <Para>{ids.length} Skill · Chọn Agent</Para>
          {s.agents.map((a) => (
            <OptionRow
              key={a.n}
              label={a.n}
              checked={targets.includes(a.n)}
              extra={canInstallAgent(s,a,d.scope || 'Global') ? readinessLabel : 'Cần cấu hình'}
              disabled={!canInstallAgent(s,a,d.scope || 'Global')}
              onChange={() =>
                update((st) => {
                  const cur: string[] = st.draft.targets || [];
                  st.draft.targets = cur.includes(a.n)
                    ? cur.filter((x) => x !== a.n)
                    : [...cur, a.n];
                })
              }
            />
          ))}
          <Divider />
          <div className="lineitem">
            <strong>Phạm vi</strong>
            <Spacer />
            <Button
              label="Global"
              pressed={d.scope === 'Global'}
              onClick={() =>
                update((st) => {
                  st.draft.scope = 'Global';
                  st.draft.targets=(st.draft.targets || []).filter((name:string)=>st.agents.some(a=>a.n===name && canInstallAgent(st,a,'Global')));
                })
              }
            />
            <Button
              label="Project"
              pressed={d.scope === 'Project'}
              onClick={() =>
                update((st) => {
                  st.draft.scope = 'Project';
                  st.draft.targets=(st.draft.targets || []).filter((name:string)=>st.agents.some(a=>a.n===name && canInstallAgent(st,a,'Project')));
                })
              }
            />
          </div>
          {d.scope === 'Project' ? (
            <>
              <TextField
                label="Đường dẫn dự án"
                fieldKey="project"
                value={d.project || ''}
                placeholder="/Users/.../Projects/demo"
                onChange={(x) =>
                  update((st) => {
                    st.draft.project = x;
                  })
                }
              />
              {s.productionMode ? (
                <Button
                  label="Chọn thư mục dự án..."
                  icon="folder"
                  onClick={() => {
                    void tauriBackend.pickDirectory('Chọn thư mục Project').then((picked) => {
                  if (!pickerCurrent()) return;
                      if (typeof picked === 'string' && picked) {
                        update((st) => {
                          st.draft.project = picked;
                          st.draft.err = '';
                        });
                      }
                    }).catch(pickerError);
                  }}
                />
              ) : null}
            </>
          ) : null}
          {d.mode === 'manage' ? (
            <Button
              label="Gỡ cài đặt"
              className="danger"
              disabled={!ids.some((i) => getRecords(s, i).length > 0)}
              onClick={() => openModal('uninstall', { ids })}
            />
          ) : null}
        </>
      ),
      foot: footer(
        'Tiếp tục',
        () => {
          if (!targets.length || targets.some((name:string)=>!s.agents.some(a=>a.n===name && canInstallAgent(s,a,d.scope || 'Global')))) {
            update((st) => {
              st.draft.err = 'Chọn ít nhất một Agent sẵn sàng.';
            });
            return;
          }
          if (d.scope === 'Project' && !String(d.project || '').trim()) {
            update((st) => {
              st.draft.err = 'Nhập đường dẫn dự án.';
            });
            return;
          }
          if (s.productionMode) {
            const meta = s.backendMeta;
            const skillUuids = ids
              .map((id) => meta?.skillUuidById[id])
              .filter((u): u is string => Boolean(u));
            const agentUuids = selectedAgentUuids(s, targets);
            if (!agentUuids?.length) {
              update(st => { st.draft.err = 'AI Agent không còn khả dụng. Vui lòng chọn lại.'; });
              return;
            }
            const targetSpecs = agentUuids.map((agent_uuid) => ({
                agent_uuid,
                scope: (d.scope || 'Global') as 'Global' | 'Project',
                project_path: d.scope === 'Project' ? String(d.project || '').trim() : null,
              }));
            void runBackend(
              () =>
                tauriBackend.installPlan({
                  skill_uuids: skillUuids,
                  targets: targetSpecs,
                }),
              {
                refresh: false,
                onSuccess: (plan) => {
                  update((st) => {
                    st.draft.livePlan = plan;
                    st.draft.stage = 'review';
                    st.draft.err = '';
                  });
                },
                onError: (err) => {
                  update((st) => {
                    st.draft.err = err.message;
                  });
                },
              },
            );
            return;
          }
          update((st) => {
            st.draft.stage = 'review';
            st.draft.err = '';
          });
        },
        !targets.length,
      ),
    };
  }

  if (m === 'conflict') {
    const isUnmanaged = s.productionMode && d.ownership === 'unmanaged';
    const opts = [
      'Giữ bản đang cài',
      'Thay bằng bản thư viện (sao lưu trước)',
      'Hủy thay đổi',
    ];
    return {
      title: 'Xử lý xung đột',
      body: (
        <>
          <Para>Bản cài trong {d.target || 'Agent'} khác bản thư viện.</Para>
          <Muted>
            {d.scope || 'Global'}
            {d.project ? ` · ${d.project}` : ''}
          </Muted>
          {opts.map((label, i) => (
            <OptionRow
              key={label}
              label={label}
              checked={(d.choice ?? 0) === i}
              radio
              group="options"
              onChange={() =>
                update((st) => {
                  st.draft.choice = i;
                })
              }
            />
          ))}
          {isUnmanaged && d.choice === 1 ? (
            <OptionRow
              label="Xác nhận ghi đè một lần bản cài chưa tiếp quản (unmanaged) — sẽ sao lưu ZIP trước khi hoán đổi"
              checked={Boolean(d.confirmUnmanaged)}
              onChange={() =>
                update((st) => {
                  st.draft.confirmUnmanaged = !st.draft.confirmUnmanaged;
                })
              }
            />
          ) : null}
          {s.productionMode ? (
            <Note>
              Ứng dụng sẽ tạo bản sao lưu ZIP cục bộ trước khi hoán đổi nguyên tử (APFS RENAME_SWAP).
              Nếu vị trí dùng chung, mọi AI Agent đọc vị trí này sẽ cập nhật đồng thời.
            </Note>
          ) : (
            <Note>
              Nếu vị trí dùng chung, mọi Agent đọc vị trí này sẽ bị ảnh hưởng. Prototype chỉ
              lưu hồ sơ sao lưu mẫu; ứng dụng thật phải sao lưu file trước khi thay thế.
            </Note>
          )}
        </>
      ),
      foot: footer(
        'Áp dụng',
        () => {
          if (d.choice === 1) {
            if (s.productionMode && d.physicalKey) {
              const skUuid = s.backendMeta?.skillUuidById[ids[0]];
              if (skUuid) {
                void runBackend(
                  () =>
                    tauriBackend.updateConflictApply({
                      targets: [
                        {
                          physical_key: String(d.physicalKey),
                          skill_uuid: skUuid,
                          confirm_unmanaged_overwrite: Boolean(d.confirmUnmanaged),
                        },
                      ],
                    }),
                  {
                    progressTitle: 'Đang cập nhật bản cài',
                    progressMsg: 'Tạo bản sao lưu trước cập nhật và hoán đổi nguyên tử.',
                    onSuccess: (summary) =>
                      showResult(summary.title, summary.message, summary.lines),
                  },
                );
              }
              return;
            }
            applyInstall(ids, [d.target], d.scope || 'Global', d.project || '', true);
          } else if (d.choice === 2) {
            closeModal();
          } else {
            showResult(
              'Kết quả xử lý',
              'Đã giữ nguyên bản cài; trạng thái xung đột được giữ lại.',
            );
          }
        },
        isUnmanaged && d.choice === 1 && !d.confirmUnmanaged,
      ),
    };
  }

  if (m === 'uninstall') {
    if (s.productionMode) {
      const targetRecs = d.physicalKey
        ? s.inst.filter((r) => r.physicalKey === d.physicalKey)
        : s.inst.filter((r) => ids.includes(r.id) && r.physicalKey);
      const uniqueByPkey = targetRecs.filter(
        (r, i, arr) => arr.findIndex((x) => x.physicalKey === r.physicalKey) === i,
      );
      const removableByPkey = uniqueByPkey.filter((r) => r.ownership !== 'protected');
      const chosenKeys: string[] =
        d.pkeys ?? removableByPkey.map((r) => r.physicalKey!).filter(Boolean);
      const hasUnmanaged = uniqueByPkey.some(
        (r) => chosenKeys.includes(r.physicalKey || '') && r.ownership === 'unmanaged',
      );
      return {
        title: 'Gỡ cài đặt Skill',
        body: (
          <>
            <Para>Chọn vị trí cần gỡ khỏi AI Agent. Bản trong Thư viện không bị xóa.</Para>
            {uniqueByPkey.length ? (
              uniqueByPkey.map((r) => {
                const pk = r.physicalKey!;
                const consumers = [
                  ...new Set(
                    s.inst
                      .filter((x) => x.physicalKey === pk)
                      .map((x) => [x.agent, x.scope, x.project].filter(Boolean).join(' · ')),
                  ),
                ];
                const isProtected = r.ownership === 'protected';
                return (
                  <OptionRow
                    key={pk}
                    label={consumers.join(' / ') + ' (' + (r.ownership || 'managed') + ')'}
                    extra={
                      isProtected
                        ? 'Thư mục hệ thống/chỉ đọc'
                        : consumers.length > 1
                          ? 'Gỡ vị trí dùng chung sẽ ảnh hưởng đến tất cả Agent được liệt kê.'
                          : undefined
                    }
                    disabled={isProtected}
                    checked={!isProtected && chosenKeys.includes(pk)}
                    onChange={() =>
                      update((st) => {
                        const prev: string[] = st.draft.pkeys ?? chosenKeys;
                        st.draft.pkeys = prev.includes(pk)
                          ? prev.filter((x) => x !== pk)
                          : [...prev, pk];
                      })
                    }
                  />
                );
              })
            ) : (
              <Muted>Không có bản cài nào để gỡ.</Muted>
            )}
            {hasUnmanaged ? (
              <OptionRow
                label="Xác nhận gỡ bỏ một lần bản cài chưa tiếp quản (unmanaged)"
                checked={Boolean(d.confirmUnmanaged)}
                onChange={() =>
                  update((st) => {
                    st.draft.confirmUnmanaged = !st.draft.confirmUnmanaged;
                  })
                }
              />
            ) : null}
          </>
        ),
        foot: footer(
          'Gỡ bỏ',
          () => {
            void runBackend(
              () =>
                tauriBackend.uninstallApply(
                  chosenKeys.map((pk) => ({
                    physical_key: pk,
                    confirm_unmanaged: Boolean(d.confirmUnmanaged),
                  })),
                ),
              {
                progressTitle: 'Đang gỡ cài đặt',
                progressMsg: 'Xác minh đích và gỡ bỏ thư mục cài đặt khỏi AI Agent.',
                onSuccess: (summary) => showResult(summary.title, summary.message, summary.lines),
              },
            );
          },
          !chosenKeys.length || (hasUnmanaged && !d.confirmUnmanaged),
        ),
      };
    }
    const rs = s.inst.filter((r) => ids.includes(r.id) && !r.physical);
    const keys = [...new Set(rs.map((r) => JSON.stringify([r.agent, r.scope, r.project])))];
    const chosen: string[] =
      d.keys ??
      (d.target ? [JSON.stringify([d.target, d.scope || 'Global', d.project || ''])] : []);
    const physicalRecords = s.inst
      .filter((r) => ids.includes(r.id) && r.physical)
      .filter((r, i, arr) => arr.findIndex((x) => x.physical === r.physical) === i);

    return {
      title: 'Gỡ cài đặt Skill',
      body: (
        <>
          <Para>Chọn vị trí cần gỡ. Bản gốc không bị xóa.</Para>
          {physicalRecords.map((r) => (
            <Button
              key={r.physical}
              label={`Quản lý vị trí ${r.physical}`}
              className="menurow"
              onClick={() => openModal('scanShared', { path: r.physical })}
            />
          ))}
          {keys.length ? (
            keys.map((k) => {
              const [a, sc, p] = JSON.parse(k) as [string, string, string];
              const label = `${a} · ${sc}${p ? ` · ${p}` : ''}`;
              return (
                <OptionRow
                  key={k}
                  label={label}
                  checked={chosen.includes(k)}
                  onChange={() =>
                    update((st) => {
                      const prev: string[] = st.draft.keys ?? chosen;
                      st.draft.keys = prev.includes(k)
                        ? prev.filter((x) => x !== k)
                        : [...prev, k];
                    })
                  }
                />
              );
            })
          ) : (
            <Muted>Không có bản cài.</Muted>
          )}
        </>
      ),
      foot: footer(
        'Gỡ bỏ',
        () => {
          const snapshotChosen = [...chosen];
          runOperation('Đang gỡ cài đặt', 'Kiểm tra vị trí mẫu.', (st) => {
            st.inst = st.inst.filter(
              (r) =>
                !(
                  ids.includes(r.id) &&
                  !r.physical &&
                  snapshotChosen.includes(JSON.stringify([r.agent, r.scope, r.project]))
                ),
            );
            syncInstallStatus(st);
            const msg = 'Bản Skill gốc vẫn được giữ lại nếu có trong thư viện.';
            st.logs.push({ title: 'Đã gỡ cài đặt', msg });
            st.modal = 'result';
            st.draft = { title: 'Đã gỡ cài đặt', msg, lines: [] };
          });
        },
        !chosen.length,
      ),
    };
  }

  if (m === 'delete') {
    return {
      title: 'Xóa Skill khỏi thư viện',
      body: (
        <>
          <Para>Chuyển {ids.length} Skill vào thùng rác.</Para>
          <Note>
            Các bản đã cài vào Agent vẫn còn và vẫn có thể quản lý trong AI Agents.
          </Note>
        </>
      ),
      foot: footer('Xóa', () => {
        if (s.productionMode) {
          const skillUuids = ids
            .map((id) => s.backendMeta?.skillUuidById[id])
            .filter((u): u is string => Boolean(u));
          void runBackend(() => tauriBackend.skillsTrash(skillUuids), {
            closeModal: true,
            toast: `Đã chuyển ${skillUuids.length} Skill vào thùng rác.`,
            onSuccess: () => {
              update((st) => {
                st.selected = [];
                st.detail = null;
              });
            },
          });
          return;
        }
        update((st) => {
          st.trash.push(...st.items.filter((x) => ids.includes(x.id)));
          st.items = st.items.filter((x) => !ids.includes(x.id));
          st.selected = [];
          st.detail = null;
        });
        closeModal();
        notify('Đã chuyển Skill mẫu vào thùng rác.');
      }),
    };
  }

  if (m === 'agentEdit') {
    const existingCustomAg =
      s.productionMode && d.old
        ? s.agents.find((a) => a.n === d.old && a.isCustom && a.uuid)
        : undefined;
    return {
      title: d.custom ? 'Thêm Agent tùy chỉnh' : 'Cấu hình Agent',
      body: (
        <>
          <TextField
            label="Tên Agent"
            fieldKey="agentname"
            value={d.name || ''}
            onChange={(x) =>
              update((st) => {
                st.draft.name = x;
              })
            }
          />
          <TextField
            label="Thư mục Skill (Global)"
            fieldKey="agentpath"
            value={d.path || ''}
            onChange={(x) =>
              update((st) => {
                st.draft.path = x;
              })
            }
          />
          {s.productionMode ? (
            <Button
              label="Chọn thư mục Skill..."
              icon="folder"
              onClick={() => {
                void tauriBackend.pickDirectory('Chọn thư mục Global của AI Agent').then((picked) => {
                  if (!pickerCurrent()) return;
                  if (typeof picked === 'string' && picked) {
                    update((st) => {
                      st.draft.path = picked;
                      st.draft.err = '';
                    });
                  }
                }).catch(pickerError);
              }}
            />
          ) : null}
          <Muted>{!d.custom && (!existingCustomAg || existingCustomAg.supportsProject) ? 'Đường dẫn Project được chọn khi cài đặt.' : 'Agent tùy chỉnh chỉ sử dụng thư mục Global.'}</Muted>
          {existingCustomAg?.uuid ? (
            <Button
              label="Xóa Agent tùy chỉnh"
              icon="trash"
              className="danger"
              onClick={() => {
                void runBackend(() => tauriBackend.agentDelete(existingCustomAg.uuid!), {
                  closeModal: true,
                  toast: `Đã xóa AI Agent ${existingCustomAg.n}.`,
                  onSuccess: () => {
                    update((st) => {
                      if (st.agent === existingCustomAg.n) st.agent = null;
                    });
                  },
                  onError: (err) => {
                    update((st) => {
                      st.draft.err = err.message;
                    });
                  },
                });
              }}
            />
          ) : null}
        </>
      ),
      foot: footer('Lưu', () => {
        const n = String(d.name || '').trim();
        const p = String(d.path || '').trim();
        if (
          !n ||
          !p ||
          !(p.startsWith('/') || p === '~' || p.startsWith('~/')) ||
          s.agents.some((a) => norm(a.n) === norm(n) && a.n !== d.old)
        ) {
          update((st) => {
            st.draft.err = 'Tên hoặc đường dẫn trống, hoặc tên Agent trùng.';
          });
          return;
        }
        if (d.old) {
          const existing = s.agents.find((a) => a.n === d.old);
          if (existing && existing.path !== p && s.inst.some((r) => r.agent === d.old && r.scope === 'Global' && (r.ownership === 'managed' || r.ownership === 'adopted'))) {
            update((st) => {
              st.draft.err = 'Gỡ các bản cài tại đường dẫn cũ trước khi đổi đường dẫn.';
            });
            return;
          }
        }
        if (s.productionMode) {
          const existingAg = d.old ? s.agents.find((a) => a.n === d.old) : undefined;
          void runBackend(
            () =>
              tauriBackend.agentSave({
                agent_uuid: existingAg?.uuid ?? null,
                display_name: n,
                global_root: p,
                supports_project: existingAg?.supportsProject ?? false,
              },d.applicationPath),
            {
              closeModal: true,
              toast: 'Đã lưu cấu hình AI Agent.',
              onError: (err) => {
                update((st) => {
                  st.draft.err = err.message;
                });
              },
            },
          );
          return;
        }
        update((st) => {
          if (st.draft.old) {
            const a = st.agents.find((x) => x.n === st.draft.old);
            if (a) {
              st.inst.forEach((r) => {
                if (r.agent === st.draft.old) r.agent = n;
              });
              a.n = n;
              a.path = p;
              a.found = true;
              if (st.agent === st.draft.old) st.agent = n;
            }
          } else {
            st.agents.push({ n, path: p, found: true, isCustom: true, supportsProject: false });
          }
          syncInstallStatus(st);
        });
        closeModal();
        notify('Đã lưu cấu hình mẫu.');
      }),
    };
  }

  if (m === 'scan') {
    return {
      title: 'Quét AI Agents',
      body: (
        <>
          <Para>Quét các thư mục Agent đã cấu hình.</Para>
          {s.agents.map((a) => (
            <div key={a.n} className="lineitem">
              <Icon name="terminal" />
              <span className="grow">{a.n}</span>
              <Muted>{a.found ? 'Có đường dẫn' : 'Chưa nhận diện'}</Muted>
            </div>
          ))}
        </>
      ),
      foot: footer('Quét', () => scanStart()),
    };
  }

  if (m === 'storage') {
    return {
      title: 'Thư mục lưu trữ',
      body: (
        <>
          <TextField
            label="Thư mục thư viện"
            fieldKey="storage"
            value={d.path || ''}
            onChange={(x) =>
              update((st) => {
                st.draft.path = x;
              })
            }
          />
          {s.productionMode ? (
            <Button
              label="Chọn thư mục lưu trữ..."
              icon="folder"
              onClick={() => {
                void tauriBackend.pickDirectory('Chọn thư mục lưu trữ thư viện').then((picked) => {
                  if (!pickerCurrent()) return;
                  if (typeof picked === 'string' && picked) {
                    update((st) => {
                      st.draft.path = picked;
                      st.draft.err = '';
                    });
                  }
                }).catch(pickerError);
              }}
            />
          ) : null}
          <Muted>
            {s.productionMode
              ? 'Hệ thống kiểm tra quyền ghi và dung lượng trống trước khi di chuyển kho CAS + SQLite.'
              : 'Ứng dụng thật sẽ kiểm tra quyền ghi trước khi di chuyển.'}
          </Muted>
        </>
      ),
      foot: footer('Lưu', () => {
        if (!String(d.path || '').trim()) {
          update((st) => {
            st.draft.err = 'Nhập đường dẫn.';
          });
          return;
        }
        if (s.productionMode) {
          void runBackend(() => tauriBackend.settingsMigrateStorage(String(d.path).trim()), {
            progressTitle: 'Đang di chuyển thư mục lưu trữ',
            progressMsg: 'Sao chép kho nội dung CAS, xác minh và chuyển đổi SQLite nguyên tử.',
            closeModal: true,
            toast: 'Đã di chuyển thư mục lưu trữ thành công.',
          });
          return;
        }
        update((st) => {
          st.library = st.draft.path;
        });
        closeModal();
      }),
    };
  }

  if (m === 'language') {
    return {
      title: 'Ngôn ngữ',
      body: (
        <>
          <OptionRow
            label="Tiếng Việt"
            checked
            radio
            group="options"
            onChange={() => {}}
          />
          <OptionRow
            label="English"
            checked={false}
            extra={s.productionMode ? 'Sắp hỗ trợ ở bản cập nhật sau' : 'Chưa triển khai trong prototype'}
            disabled
            radio
            group="options"
            onChange={() => {}}
          />
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'backup') {
    return {
      title: 'Sao lưu thư viện',
      body: (
        <>
          <Para>Sao lưu Skill, nhóm và cấu hình ứng dụng.</Para>
          <TextField
            label="Thư mục lưu bản sao"
            fieldKey="backup"
            value={d.location || ''}
            onChange={(x) =>
              update((st) => {
                st.draft.location = x;
              })
            }
          />
          {s.productionMode ? (
            <Button
              label="Chọn thư mục lưu sao lưu..."
              icon="folder"
              onClick={() => {
                void tauriBackend.pickDirectory('Chọn thư mục lưu bản sao lưu').then((picked) => {
                  if (!pickerCurrent()) return;
                  if (typeof picked === 'string' && picked) {
                    update((st) => {
                      st.draft.location = picked;
                      st.draft.err = '';
                    });
                  }
                }).catch(pickerError);
              }}
            />
          ) : null}
          <Note>
            {s.productionMode
              ? 'Tạo tệp ZIP kèm bảng kê SHA-256 kiểm chứng toàn vẹn cho toàn bộ Thư viện.'
              : 'Bản mô phỏng lưu snapshot trong phiên làm việc, không tạo ZIP thật.'}
          </Note>
        </>
      ),
      foot: footer('Sao lưu', () => {
        if (!String(d.location || '').trim()) {
          update((st) => {
            st.draft.err = 'Nhập thư mục lưu.';
          });
          return;
        }
        if (s.productionMode) {
          void runBackend(() => tauriBackend.settingsCreateBackup(String(d.location).trim()), {
            progressTitle: 'Đang sao lưu thư viện',
            progressMsg: 'Nén gói sao lưu ZIP kèm bảng kê kiểm chứng toàn vẹn.',
            refresh: false,
            onSuccess: (res) => {
              showResult('Kết quả sao lưu', 'Đã tạo tệp sao lưu thư viện cục bộ.', [
                `Tệp: ${res.path}`,
                `SHA-256: ${res.manifest_hash.slice(0, 16)}...`,
              ]);
            },
          });
          return;
        }
        runOperation('Đang sao lưu', 'Chuẩn bị snapshot mẫu.', (st) => {
          st.backup = clone({
            items: st.items,
            trash: st.trash,
            groups: st.groups,
            agents: st.agents,
            inst: st.inst,
            nextId: st.nextId,
            mpRepos: st.mp.repos,
          });
          const msg = 'Đã lưu snapshot mẫu trong phiên làm việc.';
          st.logs.push({ title: 'Kết quả sao lưu', msg });
          st.modal = 'result';
          st.draft = { title: 'Kết quả sao lưu', msg, lines: [] };
        });
      }),
    };
  }

  if (m === 'restore') {
    if (d.stage === 'source') {
      return {
        title: 'Khôi phục thư viện',
        body: (
          <>
            <Para>Chọn gói sao lưu của Skill Manager.</Para>
            <Button
              label={s.productionMode ? 'Chọn tệp sao lưu (.zip)' : 'Chọn file sao lưu mẫu'}
              onClick={() => {
                if (s.productionMode) {
                  void tauriBackend.pickBackupFile().then((picked) => {
                  if (!pickerCurrent()) return;
                    if (typeof picked === 'string' && picked) {
                      update((st) => {
                        st.draft.file = picked;
                        st.draft.stage = 'review';
                      });
                    }
                  }).catch(pickerError);
                } else {
                  update((st) => {
                    st.draft.file = 'skill-manager-backup.zip';
                    st.draft.stage = 'review';
                  });
                }
              }}
            />
            <Muted>
              {s.productionMode
                ? 'Hỗ trợ tệp sao lưu .zip tạo bởi Skill Manager.'
                : 'Sử dụng snapshot của phiên nếu đã sao lưu.'}
            </Muted>
          </>
        ),
        foot: doneBtn,
      };
    }

    return {
      title: 'Khôi phục thư viện',
      body: (
        <>
          <Muted>Gói: {d.file}</Muted>
          <OptionRow
            label="Gộp dữ liệu, giữ bản hiện có"
            checked={d.choice !== 1}
            radio
            group="options"
            onChange={() =>
              update((st) => {
                st.draft.choice = 0;
              })
            }
          />
          <OptionRow
            label="Thay thế dữ liệu thư viện"
            checked={d.choice === 1}
            radio
            group="options"
            onChange={() =>
              update((st) => {
                st.draft.choice = 1;
              })
            }
          />
          <Note>
            {s.productionMode
              ? 'Khôi phục chỉ cập nhật Thư viện cục bộ và không tự ghi đè bản cài AI Agent. Chế độ Thay thế sẽ tự tạo bản dự phòng và tạm dừng đồng bộ.'
              : 'Prototype không thay đổi file hoặc bản cài thực tế. Trạng thái Agent hiện tại được giữ để đối chiếu.'}
          </Note>
        </>
      ),
      foot: footer('Khôi phục', () => {
        const restoreChoice = d.choice;
        if (s.productionMode) {
          void runBackend(
            () =>
              tauriBackend.settingsRestoreBackup(
                String(d.file),
                restoreChoice === 1 ? 'replace' : 'merge',
              ),
            {
              progressTitle: 'Đang khôi phục thư viện',
              progressMsg: 'Xác minh bảng kê tệp sao lưu và cập nhật Thư viện (không ghi đè AI Agent).',
              onSuccess: (summary) => showResult(summary.title, summary.message, summary.lines),
            },
          );
          return;
        }
        runOperation('Đang khôi phục', 'Kiểm tra snapshot mẫu.', (st) => {
          const b = st.backup;
          if (b) {
            if (restoreChoice === 1) {
              st.items = clone(b.items);
              st.trash = clone(b.trash);
              st.groups = clone(b.groups);
              if (b.mpRepos) st.mp.repos = clone(b.mpRepos);
            } else {
              const existing = new Set([...st.items, ...st.trash].map((x) => x.id));
              for (const item of b.items) {
                if (!existing.has(item.id)) {
                  st.items.push(clone(item));
                  existing.add(item.id);
                }
              }
              st.groups = [...new Set([...st.groups, ...b.groups])];
            }
            st.nextId = Math.max(
              st.nextId,
              b.nextId,
              ...[...st.items, ...st.trash, ...st.inst].map((x) => x.id + 1),
            );
            st.items.forEach((item) => {
              if (!st.groups.includes(item.g)) item.g = 'Chưa phân nhóm';
            });
            syncInstallStatus(st);
          }
          const msg = b
            ? 'Đã khôi phục snapshot mẫu.'
            : 'Không có snapshot trong phiên; chỉ xem trước luồng khôi phục.';
          st.logs.push({ title: 'Kết quả khôi phục', msg });
          st.modal = 'result';
          st.draft = { title: 'Kết quả khôi phục', msg, lines: [] };
        });
      }),
    };
  }

  if (m === 'trash') {
    return {
      title: 'Thùng rác',
      body: (
        <>
          <Muted>{s.trash.length} Skill trong thùng rác.</Muted>
          {s.trash.length ? (
            s.trash.map((item) => (
              <div key={item.id} className="lineitem">
                <span className="grow">{item.n}</span>
                <Button
                  label="Khôi phục"
                  ariaLabel={`Khôi phục ${item.n}`}
                  onClick={() => {
                    if (s.productionMode && item.uuid) {
                      void runBackend(() => tauriBackend.skillRestoreTrash(item.uuid!), {
                        actionKey: `skill:${item.uuid}`,
                        toast: `Đã khôi phục ${item.n}.`,
                      });
                      return;
                    }
                    update((st) => {
                      const target = st.trash.find((x) => x.id === item.id);
                      if (target) {
                        if (!st.groups.includes(target.g)) target.g = 'Chưa phân nhóm';
                        if (!st.items.some((x) => x.id === target.id)) st.items.push(target);
                        st.trash = st.trash.filter((x) => x.id !== target.id);
                        syncInstallStatus(st);
                      }
                    });
                  }}
                />
                <Button
                  label="Xóa hẳn"
                  className="danger"
                  ariaLabel={`Xóa hẳn ${item.n}`}
                  onClick={() => openModal('purge', { id: item.id })}
                />
              </div>
            ))
          ) : (
            <Muted>Chưa có Skill bị xóa.</Muted>
          )}
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'purge') {
    return {
      title: 'Xóa vĩnh viễn',
      body: (
        <>
          <Para>
            {s.productionMode
              ? 'Xóa vĩnh viễn Skill này khỏi thùng rác?'
              : 'Xóa vĩnh viễn Skill mẫu khỏi thùng rác?'}
          </Para>
          <Note>Các bản đã cài vẫn được quản lý tại AI Agents.</Note>
        </>
      ),
      foot: footer('Xóa hẳn', () => {
        if (s.productionMode) {
          const tItem = s.trash.find((x) => x.id === d.id);
          if (tItem?.uuid) {
            void runBackend(() => tauriBackend.skillPurgeTrash(tItem.uuid!), {
              actionKey: `skill:${tItem.uuid}`,
              toast: `Đã xóa vĩnh viễn ${tItem.n}.`,
              onSuccess: () => openModal('trash'),
            });
          }
          return;
        }
        update((st) => {
          st.trash = st.trash.filter((x) => x.id !== st.draft.id);
        });
        openModal('trash');
      }),
    };
  }

  if (m === 'logs') {
    return {
      title: 'Nhật ký lỗi',
      body: s.logs.length ? (
        s.logs.map((l, idx) => (
          <div key={idx} className="lineitem">
            <div className="grow">
              <strong>{l.title}</strong>
              <Muted>{l.msg}</Muted>
            </div>
          </div>
        ))
      ) : (
        <Muted>Chưa có nhật ký.</Muted>
      ),
      foot: s.productionMode ? (
        <>
          <Button
            label="Xuất nhật ký"
            onClick={() => {
              void tauriBackend.saveLogDialog().then((dest) => {
                if (!pickerCurrent()) return;
                if (dest) {
                  void runBackend(() => tauriBackend.logsExport(dest), {
                    refresh: false,
                    toast: `Đã xuất nhật ký tại ${dest}.`,
                  });
                }
              }).catch(pickerError);
            }}
          />
          {doneBtn}
        </>
      ) : (
        doneBtn
      ),
    };
  }

  if (m === 'files') {
    if (s.productionMode && typeof d.previewContent === 'string') {
      return {
        title: d.folder || 'Xem tệp',
        body: (
          <>
            {d.previewBinary ? (
              <Note>Tệp nhị phân — không hiển thị dạng văn bản và không thực thi.</Note>
            ) : (
              <pre className="markdown">{d.previewContent}</pre>
            )}
            {d.previewTruncated ? <Muted>Đã cắt bớt ở giới hạn xem trước 1 MiB.</Muted> : null}
            {d.previewRedacted ? <Muted>Một số chuỗi nghi bí mật đã được che khi hiển thị.</Muted> : null}
            <Muted>Chế độ chỉ đọc — không thực thi script.</Muted>
          </>
        ),
        foot: doneBtn,
      };
    }
    const isScripts = d.folder === 'scripts/';
    return {
      title: d.folder || '',
      body: (
        <>
          <Para>Cây tệp mẫu trong {d.folder}</Para>
          <Button
            label={isScripts ? 'example.py' : 'guide.md'}
            icon="file"
            className="menurow"
            onClick={() =>
              update((st) => {
                st.draft.preview = true;
              })
            }
          />
          {d.preview ? (
            <pre className="markdown">
              {isScripts
                ? '# Example script — chỉ xem, không thực thi'
                : '# Hướng dẫn mẫu\nTài liệu tham chiếu của Skill.'}
            </pre>
          ) : null}
          <Muted>Không chạy script khi xem.</Muted>
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'discard') {
    const locked = isEditorDiscardLocked(s);
    return {
      title: 'Bỏ thay đổi?',
      body: <Para>{locked && s.editorDiscard?.phase === 'unknown' ? 'Chưa xác định được kết quả bỏ bản nháp. Nội dung đang được giữ; chỉnh sửa tạm khóa.' : 'Nội dung SKILL.md chưa được lưu sẽ bị bỏ.'}</Para>,
      foot: (
        <>
          <Button label="Tiếp tục chỉnh sửa" disabled={locked} onClick={closeModal} />
          <Button label={locked ? s.editorDiscard?.phase === 'unknown' ? 'Chưa rõ kết quả' : 'Đang bỏ thay đổi…' : 'Bỏ thay đổi'} disabled={locked} className="primary" onClick={confirmDiscard} />
        </>
      ),
    };
  }

  if (m === 'error') {
    return {
      title: d.title || 'Không thể thực hiện',
      body: <div className="alert">{d.message}</div>,
      foot: doneBtn,
    };
  }

  if (m === 'progress') {
    const pct = d.percent || 60;
    return {
      title: d.title || 'Đang xử lý',
      body: (
        <>
          <Para>{d.msg || (s.productionMode ? 'Đang xử lý...' : 'Đang xử lý dữ liệu mẫu.')}</Para>
          {s.productionMode ? (
            <progress aria-label={d.title || 'Đang xử lý'} />
          ) : (
            <>
              <div className="progress"><i style={{ width: `${pct}%` }} /></div>
              <Muted>{pct}% · Mô phỏng</Muted>
            </>
          )}
        </>
      ),
      foot: s.productionMode ? (
        d.opId ? <Button label={d.cancelling ? 'Đang chờ kết quả…' : 'Hủy'} disabled={Boolean(d.cancelling)} onClick={closeModal} /> : null
      ) : (
        cancelBtn
      ),
    };
  }

  if (m === 'result') {
    const lines: string[] = d.lines || [];
    return {
      title: d.title || 'Kết quả',
      body: (
        <>
          <Para>{d.msg || (s.productionMode ? 'Đã hoàn tất thao tác.' : 'Hoàn tất thao tác mẫu.')}</Para>
          {lines.map((line, i) => (
            <Muted key={i}>{line}</Muted>
          ))}
        </>
      ),
      foot: doneBtn,
    };
  }

  return null;
}
