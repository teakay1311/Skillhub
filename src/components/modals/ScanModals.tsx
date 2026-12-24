import {canScanAgent} from '../../services/agentCapabilities';
import React from 'react';
import {LinkedSourcePanel} from './LinkedSourcePanel';
import type { ModalType } from '../../types/models';
import { useApp } from '../../state/AppContext';
import { clone, cloudPath, generateUUID, norm, scanPath } from '../../services/validation';
import { syncInstallStatus } from '../../services/mock/libraryService';
import { mpGet } from '../../services/mock/marketplaceService';
import {
  SCAN_LABELS,
  scanContent,
  scanExternalMP,
  scanImport,
  scanLatest,
  scanMatch,
  scanReconcile,
  scanState,
  scanTracked,
} from '../../services/mock/scanService';
import { tauriBackend } from '../../services/tauri/tauriBackend';
import { selectedAgentUuids } from '../../services/tauri/stateBridge';
import { Icon } from '../icons/Icon';
import {
  Button,
  CheckInput,
  Divider,
  IconButton,
  Muted,
  Note,
  OptionRow,
  Para,
  SelectField,
  TextField,
} from '../common/FormControls';
import type { ModalContentResult } from './CoreModals';

export function useScanModalContent(m: ModalType): ModalContentResult | null {
  const {
    state: s,
    getRawState,
    update,
    runBackend,
    nav,
    openDetail,
    openModal,
    closeModal,
    notify,
    showResult,
    scanOpen,
    scanStart,
  } = useApp();

  const d = s.draft;
  const workspace=s.backendMeta?.workspaceUuid, root=s.library;
  const pickerCurrent=()=>{const now=getRawState();return now.draft===d && now.modal===m && now.backendMeta?.workspaceUuid===workspace && now.library===root;};
  const pickerError=(error:unknown)=>{if(pickerCurrent()) update(st=>{st.draft.err=error instanceof Error?error.message:'Không thể chọn tệp hoặc thư mục. Hãy thử lại.';});};
  const o = s.scan.observed.find((x) => x.key === d.key);

  const cancelBtn = <Button label="Hủy" onClick={closeModal} />;
  const doneBtn = <Button label="Xong" className="primary" onClick={closeModal} />;
  const goBack = () =>
    openModal('scanResults', d.back || { q: '', filter: 'Tất cả', selected: [] });

  if(m==='scanSource') return {title:'Quản lý nguồn liên kết',body:<LinkedSourcePanel physicalKey={d.physicalKey} agentUuid={d.agentUuid}/>,foot:doneBtn};

  if (m === 'scanScope') {
    const selectedAgents: string[] = d.agents || [];
    return {
      title: 'Phạm vi quét',
      body: (
        <>
          <Para>Chỉ quét thư mục Skill đã cấu hình. Không quét toàn ổ đĩa.</Para>
          {s.agents.map((a) => (
            <OptionRow
              key={a.n}
              label={a.n}
              checked={selectedAgents.includes(a.n)}
              extra={a.path}
              disabled={!canScanAgent(s,a)}
              onChange={() =>
                update((st) => {
                  const cur: string[] = st.draft.agents || [];
                  st.draft.agents = cur.includes(a.n)
                    ? cur.filter((x) => x !== a.n)
                    : [...cur, a.n];
                })
              }
            />
          ))}
          <Divider />
          <OptionRow
            label="Project đã đăng ký"
            checked={Boolean(d.projects)}
            extra={`${s.scan.roots.length} thư mục`}
            onChange={() =>
              update((st) => {
                st.draft.projects = !st.draft.projects;
              })
            }
          />
          <Button
            label="Quản lý thư mục"
            icon="folder"
            onClick={() => openModal('scanRoots')}
          />
        </>
      ),
      foot: (
        <>
          {cancelBtn}
          <Button
            label="Quét Skill"
            className="primary"
            disabled={!selectedAgents.length}
            onClick={() => scanStart(d)}
          />
        </>
      ),
    };
  }

  if (m === 'scanResults') {
    const latest = scanLatest(s);
    const query = d.q || '';
    const filter = d.filter || 'Tất cả';
    const rows = latest.filter(
      (item) =>
        (filter === 'Tất cả' || SCAN_LABELS[scanState(s, item)] === filter) &&
        norm(
          item.n +
            ' ' +
            item.locations
              .flatMap((l) => l.agents)
              .filter((a) => !s.scan.scope || s.scan.scope.agents.includes(a))
              .join(' '),
        ).includes(norm(query)),
    );
    const eligible = rows.filter((item) => scanState(s, item) === 'new').map((item) => item.key);
    const rawSelected: string[] = d.selected || [];
    const selected = rawSelected.filter((k) =>
      latest.some((item) => item.key === k && scanState(s, item) === 'new'),
    );
    const uniqueLocationsCount = new Set(
      latest.flatMap((item) => item.locations.map((l) => l.path)),
    ).size;
    const allEligibleSelected =
      eligible.length > 0 && eligible.every((k) => selected.includes(k));

    return {
      title: 'Skill trên máy tính',
      body: (
        <>
          <Muted>
            {latest.length} Skill · {uniqueLocationsCount} vị trí trong lần quét này
          </Muted>
          <Muted>
            {(s.scan.scope?.agents || []).join(' · ')}
            {s.scan.scope?.projects ? ' · Có Project' : ' · Không quét Project'}
          </Muted>
          {s.productionMode && s.backendMeta?.capabilities.scan_cache_requires_rescan ? (
            <Note>Có nguồn quét cần cập nhật hoặc xác minh lại. Các nguồn hợp lệ vẫn có thể sử dụng.</Note>
          ) : null}

          <div className="scan-filters">
            <TextField
              label="Tìm kiếm"
              fieldKey="scanquery"
              value={query}
              placeholder="Tên Skill hoặc Agent"
              onChange={(x) =>
                update((st) => {
                  st.draft.q = x;
                })
              }
            />
            <SelectField
              label="Trạng thái"
              fieldKey="scanfilter"
              value={filter}
              options={['Tất cả', ...Object.values(SCAN_LABELS)]}
              onChange={(x) =>
                update((st) => {
                  st.draft.filter = x;
                })
              }
            />
          </div>

          {s.scan.errors.length ? (
            <div className="note scan-summary">
              <span className="grow">{s.scan.errors.length} thư mục không thể quét</span>
              <Button
                label="Chi tiết"
                onClick={() => openModal('scanErrors', { back: clone(d) })}
              />
            </div>
          ) : null}

          {eligible.length ? (
            <OptionRow
              label={s.productionMode?"Chọn Skill mới trong kết quả lọc":"Chọn Skill mới đang hiển thị"}
              checked={allEligibleSelected}
              extra={`${selected.length} đã chọn`}
              onChange={() =>
                update((st) => {
                  st.draft.selected = allEligibleSelected
                    ? selected.filter((k) => !eligible.includes(k))
                    : [...new Set([...selected, ...eligible])];
                })
              }
            />
          ) : null}

          <Divider />

          {rows.length ? (
            rows.slice(0,d.limit||50).map((item) => {
              const stCode = scanState(s, item);
              const agents = [
                ...new Set(item.locations.flatMap((l) => l.agents)),
              ].filter((a) => !s.scan.scope || s.scan.scope.agents.includes(a));

              return (
                <div key={item.key} className="lineitem scan-row">
                  {stCode === 'new' ? (
                    <CheckInput
                      label={`Chọn ${item.n}`}
                      checked={rawSelected.includes(item.key)}
                      onChange={() =>
                        update((st) => {
                          const cur: string[] = st.draft.selected || [];
                          st.draft.selected = cur.includes(item.key)
                            ? cur.filter((k) => k !== item.key)
                            : [...cur, item.key];
                        })
                      }
                    />
                  ) : (
                    <span className="scan-icon">
                      <Icon
                        name={
                          stCode === 'matched'
                            ? 'check'
                            : stCode === 'conflict'
                              ? 'warning'
                              : 'file'
                        }
                      />
                    </span>
                  )}
                  <button
                    type="button"
                    className="scan-info grow"
                    aria-label={`Xem ${item.n}`}
                    data-focus={`Xem ${item.n}`}
                    onClick={() =>
                      openModal(stCode === 'conflict' ? 'scanCompare' : 'scanDetail', {
                        key: item.key,
                        back: clone(d),
                      })
                    }
                  >
                    <strong className="ellipsis">{item.n}</strong>
                    <span className="muted ellipsis">
                      {agents.join(' · ')} · {item.locations.length} vị trí
                    </span>
                  </button>
                  <span
                    className={`scan-state ${
                      stCode === 'conflict' || stCode === 'sensitive' ? 'issue' : 'muted'
                    }`}
                  >
                    {SCAN_LABELS[stCode]}
                  </span>
                </div>
              );
            })
          ) : (
            <div className="empty">
              <Icon name="search" />
              <strong>
                {latest.length ? 'Không tìm thấy Skill phù hợp' : 'Không phát hiện Skill'}
              </strong>
              <Muted>
                {latest.length
                  ? 'Thử bộ lọc khác.'
                  : 'Kiểm tra phạm vi hoặc thêm thư mục quét.'}
              </Muted>
              <Button
                label={latest.length ? 'Xóa bộ lọc' : 'Phạm vi quét'}
                onClick={() => {
                  if (latest.length) {
                    update((st) => {
                      st.draft.q = '';
                      st.draft.filter = 'Tất cả';
                    });
                  } else {
                    openModal('scanScope', {
                      agents: s.agents.filter((a) => canScanAgent(s,a)).map((a) => a.n),
                      projects: true,
                    });
                  }
                }}
              />
            </div>
          )}

          <Note>Chỉ thêm bản sao vào thư viện. Không thay đổi file đang cài.</Note>
          {rows.length>(d.limit||50)?<Button label={`Hiện thêm (${d.limit||50}/${rows.length})`} onClick={()=>update(st=>{st.draft.limit=(st.draft.limit||50)+50;})}/>:null}
        </>
      ),
      foot: (
        <>
          <Button label="Để sau" onClick={closeModal} />
          <Button
            label={`Thêm vào thư viện (${selected.length})`}
            className="primary"
            disabled={!selected.length}
            onClick={() => {
              if (s.productionMode) {
                void runBackend(
                  () =>
                    tauriBackend.scanAdopt({
                      run_uuid: s.backendMeta?.lastScanRunUuid || '',
                      items: selected.map((k) => ({ candidate_id: k, action: 'import' })),
                    }),
                  {
                    progressTitle: 'Đang nhập Skill vào thư viện',
                    progressMsg: `Đang sao chép ${selected.length} Skill và giữ nguyên bản cài hiện có.`,
                    onSuccess: (summary) => {
                      showResult(summary.title, summary.message, summary.lines);
                    },
                  },
                );
                return;
              }
              let importedCount = 0;
              update((st) => {
                for (const k of selected) {
                  const target = scanLatest(st).find((x) => x.key === k);
                  if (target && scanImport(st, target)) importedCount++;
                }
              });
              closeModal();
              notify(`Đã thêm ${importedCount} Skill mẫu; giữ nguyên bản cài.`);
            }}
          />
        </>
      ),
    };
  }

  if (m === 'scanDetail' && o) {
    const stCode = scanState(s, o);
    const contentReadable = !s.productionMode || o.contentReadable === true;
    const noteText = o.sensitive && s.productionMode
      ? 'Phát hiện tệp nhạy cảm; không nhập hoặc đồng bộ. Hãy xử lý nguồn và quét lại.'
      : o.contentBlockReason || (o.sensitive
      ? s.productionMode
        ? 'Phát hiện tệp nhạy cảm; không tự nhập hoặc đồng bộ.'
        : 'Có tệp nhạy cảm mẫu; không tự nhập hoặc đồng bộ.'
      : o.invalid
        ? 'Không hợp lệ: thiếu YAML frontmatter.'
        : stCode === 'readonly'
          ? s.productionMode?'Nguồn được bảo vệ mặc định. Quản lý nguồn để xác minh quyền và xem trước thao tác.':'Nguồn được bảo vệ; không sửa, gỡ hoặc theo liên kết.'
          : 'Vị trí dùng chung chỉ là một bản cài vật lý.');

    return {
      title: o.n,
      body: (
        <>
          <Muted>{SCAN_LABELS[stCode]}</Muted>
          <Para>{o.d}</Para>
          {o.locations.map((l, idx) => (
            <div key={`${l.path}-${idx}`} className="section">
              <strong>{l.agents.join(' · ')}</strong>
              <Muted>
                {l.scope} · {l.type} ·{' '}
                {!scanTracked(s, l)
                  ? 'Đã ngừng theo dõi'
                  : l.state === 'present'
                    ? 'Tồn tại'
                    : l.state === 'missing'
                      ? 'Không còn thấy'
                      : 'Chưa xác minh'}
              </Muted>
              {(l.sourcePaths || []).filter((p) => p !== l.path).map((p) => <Para key={p}>Liên kết: {p}</Para>)}
              <Para>{l.path}</Para>
              {s.productionMode&&l.tracked&&l.state==='present'?<Button label="Quản lý nguồn này" onClick={()=>openModal('scanSource',{physicalKey:l.physicalKey})}/>:null}
            </div>
          ))}
          <Note>{noteText}</Note>

          <Button
            label="Xem SKILL.md"
            disabled={!contentReadable || o.contentLoaded === false}
            icon="file"
            onClick={() =>
              update((st) => {
                st.draft.preview = !st.draft.preview;
              })
            }
          />
          {d.preview && contentReadable ? <pre className="markdown">{o.md}</pre> : null}
        </>
      ),
      foot: (
        <>
          <Button label="Quay lại" onClick={goBack} />
          {stCode === 'new' ? (
            <Button
              label="Thêm vào thư viện"
              className="primary"
              onClick={() => {
                if (s.productionMode) {
                  void runBackend(
                    () =>
                      tauriBackend.scanAdopt({
                        run_uuid: s.backendMeta?.lastScanRunUuid || '',
                        items: [{ candidate_id: o.key, action: 'import' }],
                      }),
                    {
                      onSuccess: (summary) => {
                        if (summary.error_count)
                          showResult(summary.title, summary.message, summary.lines);
                        else {
                          scanOpen();
                          notify(`Đã nhập và tiếp quản ${o.n}.`);
                        }
                      },
                    },
                  );
                  return;
                }
                update((st) => {
                  const target = st.scan.observed.find((x) => x.key === o.key);
                  if (target) scanImport(st, target);
                });
                scanOpen();
              }}
            />
          ) : stCode === 'matched' ? (
            <Button
              label="Mở thư viện"
              className="primary"
              onClick={() => {
                const v = scanMatch(s, o).same;
                if (v) {
                  nav('library');
                  openDetail(v.id);
                }
              }}
            />
          ) : null}
        </>
      ),
    };
  }

  if (m === 'scanCompare' && o) {
    const matched = scanMatch(s, o);
    const v = matched.other || matched.same;
    const isConflict = scanState(s, o) === 'conflict';
    const contentReadable = !s.productionMode || o.contentReadable === true;
    return {
      title: 'Đối chiếu Skill khác nội dung',
      body: (
        <>
          <Para>{o.n}</Para>
          <div className="sync-compare">
            <div>
              <strong>Thư viện</strong>
              <pre className="markdown">{v?.md || 'Không có'}</pre>
            </div>
            <div>
              <strong>Đang cài trên máy</strong>
              {contentReadable ? <pre className="markdown">{o.md}</pre> : <Note>{o.contentBlockReason || 'Nguồn đọc không còn hợp lệ. Hãy quét lại.'}</Note>}
            </div>
          </div>
          <Note>
            Không ghi đè. Có thể thêm bản đang cài thành Skill riêng; bản cũ vẫn được giữ.
          </Note>
        </>
      ),
      foot: (
        <>
          <Button label="Quay lại" onClick={goBack} />
          <Button
            label="Thêm bản riêng"
            className="primary"
            disabled={!isConflict || !contentReadable}
            onClick={() => {
              if (s.productionMode) {
                void runBackend(
                  () =>
                    tauriBackend.scanAdopt({
                      run_uuid: s.backendMeta?.lastScanRunUuid || '',
                      items: [{ candidate_id: o.key, action: 'keep_separate' }],
                    }),
                  {
                    onSuccess: (summary) => {
                      if (summary.error_count)
                        showResult(summary.title, summary.message, summary.lines);
                      else {
                        scanOpen();
                        notify(`Đã lưu bản riêng cho ${o.n}.`);
                      }
                    },
                  },
                );
                return;
              }
              update((st) => {
                const target = st.scan.observed.find((x) => x.key === o.key);
                if (target) scanImport(st, target, true);
              });
              scanOpen();
            }}
          />
        </>
      ),
    };
  }

  if (m === 'scanRoots') {
    return {
      title: 'Thư mục quét',
      body: (
        <>
          <Para>Quét đường dẫn chuẩn của Agent và các Project đã đăng ký.</Para>
          {s.agents
            .filter((a) => canScanAgent(s,a))
            .map((a) => (
              <div key={a.n} className="lineitem">
                <div className="grow">
                  <strong>{a.n}</strong>
                  <Muted>{a.path}</Muted>
                </div>
                <Muted>Mặc định</Muted>
              </div>
            ))}
          <Divider />
          {s.scan.roots.map((r) => (
            <div key={r.id} className="lineitem">
              <div className="grow">
                <strong>
                  {r.agent} · {r.scope}
                </strong>
                <Muted>{r.path}</Muted>
              </div>
              <IconButton
                icon="trash"
                label={`Bỏ thư mục ${r.path}`}
                onClick={() => openModal('scanRemoveRoot', { id: r.id })}
              />
            </div>
          ))}
          <Button
            label="Thêm thư mục"
            icon="plus"
            className="full"
            onClick={() =>
              openModal('scanAddRoot', {
                path: '',
                agent: s.agents[0]?.n || '',
                scope: 'Project',
              })
            }
          />
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'scanAddRoot') {
    const agentName = d.agent || s.agents[0]?.n || '';
    const selectedAgent = s.agents.find((a) => a.n === agentName);
    const supportsProject = selectedAgent?.supportsProject === true || (!s.productionMode && !selectedAgent?.isCustom && selectedAgent?.supportsProject !== false);
    const scope: 'Global' | 'Project' = supportsProject && d.scope !== 'Global' ? 'Project' : 'Global';
    return {
      title: 'Thêm thư mục quét',
      body: (
        <>
          <TextField
            label="Đường dẫn"
            fieldKey="scanroot"
            value={d.path || ''}
            placeholder="~/Projects/demo"
            onChange={(x) =>
              update((st) => {
                st.draft.path = x;
                st.draft.err = '';
              })
            }
          />
          {s.productionMode ? (
            <Button
              label="Chọn thư mục..."
              icon="folder"
              onClick={() => {
                void tauriBackend.pickDirectory('Chọn thư mục quét').then((picked) => {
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
          <SelectField
            label="Agent"
            fieldKey="scanagent"
            value={agentName}
            options={s.agents.map((a) => a.n)}
            onChange={(x) =>
              update((st) => {
                st.draft.agent = x;
                const agent = st.agents.find((a) => a.n === x);
                if (agent?.supportsProject === false || agent?.isCustom && agent.supportsProject !== true) st.draft.scope = 'Global';
                st.draft.err = '';
              })
            }
          />
          <SelectField
            label="Phạm vi"
            fieldKey="scanscope"
            value={scope}
            options={supportsProject ? ['Project', 'Global'] : ['Global']}
            onChange={(x) =>
              update((st) => {
                st.draft.scope = x;
              })
            }
          />
          <Note>
            {s.productionMode
              ? 'Chọn thư mục Project hoặc đường dẫn tùy chỉnh để theo dõi Skill cục bộ.'
              : 'Bản thật sử dụng trình chọn thư mục macOS; prototype chỉ lưu đường dẫn mẫu.'}
          </Note>
        </>
      ),
      foot: (
        <>
          <Button label="Quay lại" onClick={() => openModal('scanRoots')} />
          <Button
            label="Thêm"
            className="primary"
            onClick={() => {
              const p = cloudPath(d.path);
              if (
                !p ||
                s.scan.roots.some(
                  (r) => r.path === p && r.agent === agentName && r.scope === scope,
                )
              ) {
                update((st) => {
                  st.draft.err = 'Đường dẫn không hợp lệ hoặc đã tồn tại.';
                });
                return;
              }
              if (s.productionMode) {
                const agUuid = selectedAgentUuids(s, [agentName])?.[0];
                if (!agUuid) { update((st) => { st.draft.err = 'AI Agent không còn khả dụng. Vui lòng chọn lại.'; }); return; }
                void runBackend(
                  () =>
                    tauriBackend.scanRootAdd(
                      d.path || p,
                      scope,
                      agUuid,
                    ),
                  {
                    onSuccess: (added) => {
                      if (!added.length) { update((st) => { st.draft.err = 'Không có thư mục mới được thêm.'; }); return; }
                      openModal('scanRoots');
                      notify('Đã thêm thư mục quét.');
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
                st.scan.roots.push({
                  id: generateUUID(),
                  path: p,
                  agent: agentName,
                  scope,
                });
              });
              openModal('scanRoots');
            }}
          />
        </>
      ),
    };
  }

  if (m === 'scanRemoveRoot') {
    const r = s.scan.roots.find((x) => x.id === d.id);
    return {
      title: 'Bỏ thư mục quét?',
      body: (
        <>
          <Para>{r?.path || ''}</Para>
          <Note>Không xóa Skill hoặc thư mục trên máy. Chỉ ngừng theo dõi.</Note>
        </>
      ),
      foot: (
        <>
          {cancelBtn}
          <Button
            label="Bỏ theo dõi"
            className="primary"
            onClick={() => {
              if (s.productionMode) {
                void runBackend(() => tauriBackend.scanRootRemove(String(d.id)), {
                  toast: 'Đã ngừng theo dõi thư mục.',
                  onSuccess: () => openModal('scanRoots'),
                });
                return;
              }
              update((st) => {
                st.scan.roots = st.scan.roots.filter((x) => x.id !== st.draft.id);
                for (const obs of st.scan.observed) {
                  for (const loc of obs.locations) {
                    if (!scanTracked(st, loc)) loc.tracked = false;
                  }
                }
                scanReconcile(st);
              });
              openModal('scanRoots');
            }}
          />
        </>
      ),
    };
  }

  if (m === 'scanErrors') {
    return {
      title: 'Thư mục chưa thể quét',
      body: (
        <>
          {s.scan.errors.map((e, idx) => (
            <div key={idx} className="section">
              <strong>{e.reason}</strong>
              <Muted>{e.path}</Muted>
            </div>
          ))}
          <Note>
            Không coi thư mục mất quyền truy cập là đã bị xóa. Giữ thông tin lần quét trước.
          </Note>
        </>
      ),
      foot: (
        <>
          <Button label="Quay lại" onClick={goBack} />
          <Button
            label="Quét lại"
            className="primary"
            onClick={() => scanStart({ mode: 'normal' })}
          />
        </>
      ),
    };
  }

  if (m === 'scanChanges') {
    return {
      title: 'Thay đổi Skill trên máy',
      body: (
        <>
          {s.scan.changes.map((c, idx) => (
            <div key={idx} className="lineitem">
              <div className="grow">
                <strong>{c.name}</strong>
                <Muted>{c.path}</Muted>
              </div>
              <Muted>{c.reason}</Muted>
            </div>
          ))}
          <Note>Không ghi đè thư viện hoặc tự gỡ bản cài.</Note>
        </>
      ),
      foot: (
        <>
          <Button label="Để sau" onClick={closeModal} />
          <Button label="Xem kết quả" className="primary" onClick={scanOpen} />
        </>
      ),
    };
  }

  if (m === 'scanMP') {
    const p = mpGet(s, d.key);
    const hit = p ? scanExternalMP(s, p) : undefined;
    return {
      title: 'Skill đã có trên máy',
      body: (
        <>
          <Para>{p?.n || ''}</Para>
          <Muted>{hit?.locations.map((l) => l.path).join(' · ') || ''}</Muted>
          <Note>
            {hit &&
            p &&
            (s.productionMode
              ? !!p.packageHash && hit.packageHash === p.packageHash
              : scanContent(hit) === scanContent(p))
              ? s.productionMode
                ? 'Nội dung trùng với gói Marketplace. Không cần tải lại.'
                : 'Nội dung trùng với gói Marketplace mẫu. Không cần tải lại.'
              : s.productionMode && !hit
                ? 'Hãy quét lại để xác minh vị trí bản cài.'
                : 'Cùng định danh nhưng nội dung khác. Không tự ghi đè.'}
          </Note>
        </>
      ),
      foot: (
        <>
          <Button label="Để sau" onClick={closeModal} />
          <Button
            label="Xem Skill trên máy"
            className="primary"
            disabled={!hit && !s.productionMode}
            onClick={() => {
              if (!hit) return scanStart({ mode: 'normal' });
              openModal(scanState(s, hit) === 'conflict' ? 'scanCompare' : 'scanDetail', {
                key: hit.key,
                back: { q: '', filter: 'Tất cả', selected: [] },
              });
            }}
          />
        </>
      ),
    };
  }

  if (m === 'scanShared') {
    const rec = s.inst.find((r) => r.physical === d.path);
    const obs = s.scan.observed.find((x) => x.key === rec?.observedKey);
    const loc = obs?.locations.find((x) => x.path === d.path);
    return {
      title: 'Gỡ vị trí dùng chung?',
      body: (
        <>
          <Para>{d.path}</Para>
          <Muted>{loc?.agents.join(' · ') || ''}</Muted>
          <Note>
            Mọi Agent đọc vị trí này sẽ bị ảnh hưởng. Bản thư viện vẫn giữ nguyên.
          </Note>
        </>
      ),
      foot: (
        <>
          {cancelBtn}
          <Button
            label={s.productionMode ? 'Gỡ bản cài' : 'Gỡ bản cài mẫu'}
            className="primary"
            onClick={() => {
              if (s.productionMode) {
                if (rec?.physicalKey) {
                  void runBackend(
                    () =>
                      tauriBackend.uninstallApply([
                        { physical_key: rec.physicalKey!, confirm_unmanaged: true },
                      ]),
                    {
                      toast: 'Đã gỡ vị trí cài đặt dùng chung.',
                      onSuccess: () => closeModal(),
                    },
                  );
                  return;
                }
              }
              update((st) => {
                const targetPath = st.draft.path;
                const foundRec = st.inst.find((r) => r.physical === targetPath);
                const foundObs = st.scan.observed.find(
                  (x) => x.key === foundRec?.observedKey,
                );
                const foundLoc = foundObs?.locations.find((x) => x.path === targetPath);
                if (foundLoc) foundLoc.state = 'missing';
                for (const fx of st.scan.fixture || []) {
                  for (const fl of fx.locations) {
                    if (scanPath(fl.path) === scanPath(targetPath)) fl.state = 'missing';
                  }
                }
                st.inst = st.inst.filter((r) => r.physical !== targetPath);
                syncInstallStatus(st);
              });
              closeModal();
              notify('Đã mô phỏng gỡ vị trí dùng chung.');
            }}
          />
        </>
      ),
    };
  }

  return null;
}
