import React from 'react';
import type { ModalType } from '../../types/models';
import { useApp } from '../../state/AppContext';
import { clone, generateUUID } from '../../services/validation';
import { syncInstallStatus } from '../../services/mock/libraryService';
import {
  cloudCompareLines,
  cloudDevices,
  cloudPayload,
  cloudPlan,
  cloudProjectErrors,
  cloudProjects,
  cloudPut,
  cloudRows,
  cloudStatus,
} from '../../services/mock/cloudService';
import { tauriBackend, type InstallPlanDto } from '../../services/tauri/tauriBackend';
import { buildCloudRestoreRequest } from '../../services/tauri/stateBridge';
import {
  Button,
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

export function useCloudModalContent(m: ModalType): ModalContentResult | null {
  const {
    state: s,
    update,
    runBackend,
    nav,
    openModal,
    closeModal,
    notify,
    runOperation,
    cloudLogin,
    cloudFinish,
    cloudRun,
    cloudResolve,
    cloudRestore,
    cloudApply,
  } = useApp();

  const c = s.cloud;
  const d = s.draft;
  const devices = cloudDevices(s);
  const currentDeviceId = s.productionMode ? c.deviceUuid || 'current' : 'current';
  const p = devices.find((x) => x.id === d.device);

  const cancelBtn = <Button label="Hủy" onClick={closeModal} />;
  const doneBtn = <Button label="Xong" className="primary" onClick={closeModal} />;
  const footer = (label: string, onClick: () => void, disabled = false) => (
    <>
      {cancelBtn}
      <Button label={label} className="primary" disabled={disabled} onClick={onClick} />
    </>
  );

  const renderLine = (
    name: string,
    sub: string,
    btnLabel?: string,
    onClick?: () => void,
    key?: string,
  ) => (
    <div key={key || `${name}-${sub}`} className="settingrow cloud-line">
      <div className="grow">
        <strong>{name}</strong>
        <Muted>{sub}</Muted>
      </div>
      {btnLabel && onClick ? <Button label={btnLabel} onClick={onClick} /> : null}
    </div>
  );

  if (m === 'cloudLogin') {
    const oauthConfigured = s.backendMeta?.capabilities?.google_oauth_configured ?? true;
    return {
      title: 'Đồng bộ thư viện',
      body: (
        <>
          <Para>
            Đăng nhập Google để lưu Skill và khôi phục cài đặt trên thiết bị khác.
          </Para>
          <Note>
            Chỉ truy cập dữ liệu riêng do Skill Manager tạo trong Google Drive. Bạn vẫn có
            thể sử dụng thư viện mà không đăng nhập.
          </Note>
          {s.productionMode && !oauthConfigured ? (
            <Note>
              Đăng nhập Google chưa sẵn sàng trong bản cài đặt này. Vui lòng cập nhật ứng dụng.
            </Note>
          ) : null}
          <Button
            label="Tiếp tục với Google"
            icon="user"
            className="full"
            disabled={Boolean(s.productionMode && !oauthConfigured)}
            onClick={() => (s.productionMode ? cloudLogin(false) : openModal('cloudAuthorize'))}
          />
          {!s.productionMode ? (
            <Muted>Bản thử giao diện · không yêu cầu tài khoản thật.</Muted>
          ) : null}
        </>
      ),
      foot: <Button label="Để sau" onClick={closeModal} />,
    };
  }

  if (m === 'cloudAuthorize') {
    if (s.productionMode) {
      const authUrl: string = d.authorizeUrl || s.backendMeta?.activeOAuthUrl || '';
      return {
        title: 'Đăng nhập Google',
        body: (
          <>
            <Para>
              Đang chờ bạn hoàn tất xác thực trong trình duyệt hệ thống. Không nhập mật khẩu
              trong Skill Manager.
            </Para>
            <Note>
              Phiên xác thực sử dụng OAuth 2.0 PKCE (S256) qua cổng loopback cục bộ và lưu
              token an toàn trong macOS Keychain.
            </Note>
            {authUrl ? (
              <Button
                label="Mở lại trang đăng nhập trong trình duyệt"
                className="full"
                onClick={() => void tauriBackend.openExternalUrl(authUrl)}
              />
            ) : null}
          </>
        ),
        foot: (
          <Button
            label="Hủy đăng nhập"
            disabled={Boolean(d.cancelling)}
            onClick={closeModal}
          />
        ),
      };
    }
    return {
      title: 'Đăng nhập Google',
      body: (
        <>
          <Para>
            Ứng dụng thực tế sẽ mở trình duyệt hệ thống để xác thực Google. Không nhập mật
            khẩu trong Skill Manager.
          </Para>
          <Note>Chọn tình huống để thử giao diện.</Note>
          <Button
            label="Tài khoản đã có bản đồng bộ"
            className="full"
            onClick={() => cloudLogin(true)}
          />
          <Button
            label="Tài khoản mới"
            className="full"
            onClick={() => cloudLogin(false)}
          />
          <Button
            label="Mô phỏng lỗi đăng nhập"
            className="full"
            onClick={() => openModal('cloudAuthError')}
          />
        </>
      ),
      foot: cancelBtn,
    };
  }

  if (m === 'cloudAuthError') {
    return {
      title: 'Không thể đăng nhập',
      body: (
        <Para>
          {s.productionMode && d.message
            ? d.message
            : 'Phiên xác thực mẫu đã bị hủy hoặc hết hạn. Thư viện cục bộ không bị thay đổi.'}
        </Para>
      ),
      foot: footer('Thử lại', () =>
        s.productionMode ? cloudLogin(false) : openModal('cloudAuthorize'),
      ),
    };
  }

  if (m === 'cloudFirst' && s.productionMode && d.probing) {
    return {
      title: 'Đang kiểm tra Google Drive',
      body: <Para>Đang đối chiếu tài khoản và thư viện đã lưu…</Para>,
      foot: <Button label="Để sau" onClick={closeModal} />,
    };
  }
  if (m === 'cloudFirst') {
    const isSwitched = Boolean(d.switched || c.workspaceSwitchedAccount);
    return {
      title: d.existing ? 'Phát hiện thư viện đã lưu' : 'Thiết lập đồng bộ',
      body: (
        <>
          <Para>
            {isSwitched
              ? 'Bạn vừa đổi tài khoản Google trên máy này. Hãy xác nhận cách đồng bộ trước khi truyền dữ liệu.'
              : d.existing
                ? 'Tài khoản này có dữ liệu từ thiết bị khác.'
                : 'Lưu thư viện hiện tại vào Google Drive của bạn.'}
          </Para>
          {renderLine('Thư viện trên máy', `${s.items.length} Skill`)}
          {renderLine(
            'Dữ liệu đã lưu',
            `${s.productionMode ? d.remoteCount ?? c.remoteSkillCount ?? '—' : c.remote?.items.length || 0} Skill`,
          )}
          <Note>
            Hợp nhất và giữ dữ liệu trên cả hai máy. Không tự động cài Skill vào Agent.
          </Note>
          <OptionRow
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
        </>
      ),
      foot: (
        <>
          <Button
            label="Để sau"
            onClick={() => {
              if (s.productionMode) {
                void runBackend(() => tauriBackend.syncSetSettings({ paused: true }), {
                  closeModal: true,
                });
                return;
              }
              update((st) => {
                st.cloud.paused = true;
              });
              closeModal();
            }}
          />
          <Button
            label={d.existing ? 'Khôi phục thư viện' : 'Bắt đầu đồng bộ'}
            className="primary"
            onClick={() => {
              const isExisting = Boolean(d.existing);
              if (s.productionMode) {
                void runBackend(
                  () => tauriBackend.syncFirstSetup(isExisting ? 'merge' : 'upload_local'),
                  {
                    progressTitle: 'Đang thiết lập đồng bộ',
                    progressMsg: 'Đối chiếu và tải gói dữ liệu với Google Drive appDataFolder.',
                    onSuccess: (res) => {
                      const cf = res.conflicts[0];
                      if (res.status === 'conflicts' && cf) {
                        openModal('cloudConflict', { cloudPair: cf.cloud_pair, setupMode: isExisting ? 'merge' : 'upload_local', key: cf.conflict_id, signature: cf.signature, name: cf.display_name,
                          localDeleted: cf.local_deleted, remoteDeleted: cf.remote_deleted, localLines: cf.local_lines,
                          remoteLines: cf.remote_lines, total: res.conflicts.length, choice: 'keep' });
                      } else if (res.status === 'synced') openModal('cloudFirstResult', { existing: isExisting });
                      else openModal('cloudIssue', { reason: res.status === 'reset_detected' ? 'reset' : 'network', message: res.message });
                    },
                  },
                );
                return;
              }
              update((st) => {
                st.cloud.paused = false;
              });
              runOperation(
                'Đang khôi phục thư viện',
                'Đang kiểm tra gói Skill mẫu.',
                () => cloudFinish(true, isExisting),
              );
            }}
          />
        </>
      ),
    };
  }

  if (m === 'cloudFirstResult') {
    return {
      title: 'Thư viện đã sẵn sàng',
      body: (
        <>
          <Para>
            {s.productionMode
              ? `${s.items.length} Skill trong Thư viện cục bộ.`
              : `${s.items.length} Skill trong thư viện mẫu.`}
          </Para>
          <Note>Skill từ máy khác chưa được cài vào Agent trên máy này.</Note>
        </>
      ),
      foot: (
        <>
          <Button label="Về thư viện" onClick={() => nav('library')} />
          {d.existing ? (
            <Button
              label="Khôi phục cài đặt"
              className="primary"
              onClick={() => cloudRestore()}
            />
          ) : (
            doneBtn
          )}
        </>
      ),
    };
  }

  if (m === 'cloudAccount') {
    return {
      title: 'Tài khoản Google',
      body: (
        <>
          {renderLine(c.account.name, `${c.account.email} · Google Drive`)}
          {renderLine('Trạng thái', cloudStatus(s), 'Đồng bộ ngay', cloudRun)}
          <Button
            label="Khôi phục cài đặt từ máy khác"
            icon="download"
            className="menurow"
            onClick={() => cloudRestore()}
          />
          <Button
            label="Quản lý thiết bị"
            className="menurow"
            onClick={() => openModal('cloudDevices')}
          />
          <Button
            label="Cài đặt đồng bộ"
            icon="settings"
            className="menurow"
            onClick={() => nav('settings')}
          />
          <Button
            label="Đăng xuất"
            className="menurow"
            onClick={() => openModal('cloudSignout')}
          />
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'cloudDevices') {
    return {
      title: 'Thiết bị và hồ sơ cài đặt',
      body: (
        <>
          <Muted>
            Hồ sơ từ các máy đã đồng bộ. Không phải trạng thái cài đặt trên máy này.
          </Muted>
          {devices.length ? (
            devices.map((x) => (
              <div key={x.id} className="cloud-device">
                <div className="grow">
                  <strong>{x.name}</strong>
                  <Muted>
                    {x.id === currentDeviceId
                      ? 'Thiết bị hiện tại'
                      : `${new Set(x.records.map((r) => r.key)).size} Skill · ${x.records.length} vị trí`}
                  </Muted>
                </div>
                <div className="cloud-actions">
                  {x.id !== currentDeviceId ? (
                    <Button
                      label="Khôi phục"
                      ariaLabel={`Khôi phục ${x.name}`}
                      onClick={() => cloudRestore(x.id)}
                    />
                  ) : (
                    <Button
                      label="Đổi tên"
                      ariaLabel="Đổi tên thiết bị"
                      onClick={() => openModal('cloudRename', { name: c.device })}
                    />
                  )}
                  {x.id !== currentDeviceId ? (
                    <IconButton
                      icon="trash"
                      label={`Xóa hồ sơ ${x.name}`}
                      className="ghost"
                      onClick={() =>
                        openModal('cloudRemove', { id: x.id, name: x.name })
                      }
                    />
                  ) : null}
                </div>
              </div>
            ))
          ) : (
            <Note>Chưa có hồ sơ nào được đồng bộ.</Note>
          )}
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'cloudRename') {
    return {
      title: 'Đổi tên thiết bị',
      body: (
        <TextField
          label="Tên thiết bị"
          fieldKey="cloudname"
          value={d.name || ''}
          onChange={(x) =>
            update((st) => {
              st.draft.name = x;
            })
          }
        />
      ),
      foot: footer('Lưu', () => {
        const trimmed = String(d.name || '').trim();
        if (!trimmed) {
          update((st) => {
            st.draft.err = 'Tên không được để trống.';
          });
          return;
        }
        if (s.productionMode && c.deviceUuid) {
          void runBackend(() => tauriBackend.deviceProfileRename(c.deviceUuid!, trimmed), {
            toast: 'Đã đổi tên thiết bị.',
            onSuccess: () => openModal('cloudDevices'),
            onError: (err) => {
              update((st) => {
                st.draft.err = err.message;
              });
            },
          });
          return;
        }
        update((st) => {
          st.cloud.device = trimmed;
          const cur = cloudDevices(st).find((x) => x.id === 'current');
          if (cur) cur.name = st.cloud.device;
        });
        openModal('cloudDevices');
      }),
    };
  }

  if (m === 'cloudRemove') {
    return {
      title: 'Xóa hồ sơ thiết bị',
      body: (
        <Para>
          Xóa hồ sơ {d.name} khỏi dữ liệu đồng bộ? Không xóa thư viện hoặc bản cài trên thiết
          bị đó.
        </Para>
      ),
      foot: footer('Xóa hồ sơ', () => {
        if (s.productionMode && d.id) {
          void runBackend(() => tauriBackend.deviceProfileRemove(String(d.id)), {
            toast: `Đã xóa hồ sơ ${d.name}.`,
            onSuccess: () => openModal('cloudDevices'),
          });
          return;
        }
        update((st) => {
          if (st.cloud.remote) {
            st.cloud.remote.devices = cloudDevices(st).filter(
              (x) => x.id !== st.draft.id,
            );
          }
        });
        openModal('cloudDevices');
      }),
    };
  }

  if (m === 'cloudRestore') {
    if (!p) {
      return {
        title: 'Khôi phục cài đặt Skill',
        body: <Note>Hồ sơ không còn tồn tại.</Note>,
        foot: doneBtn,
      };
    }

    if (d.stage === 'choose') {
      const ks = [...new Set(p.records.map((r) => r.key))];
      const opts = devices.filter((x) => x.id !== currentDeviceId);
      const labelOf = (x: (typeof opts)[number]) =>
        opts.filter((y) => y.name === x.name).length > 1
          ? `${x.name} (${opts.indexOf(x) + 1})`
          : x.name;
      const selectedKeys: string[] = d.keys || [];
      const allSelected = ks.every((k) => selectedKeys.includes(k));

      return {
        title: 'Khôi phục cài đặt Skill',
        body: (
          <>
            <SelectField
              label="Thiết bị nguồn"
              fieldKey="clouddevice"
              value={labelOf(p)}
              options={opts.map(labelOf)}
              onChange={(x) => {
                const z = opts.find((y) => labelOf(y) === x);
                if (!z) return;
                update((st) => {
                  st.draft.device = z.id;
                  st.draft.err = undefined;
                  st.draft.livePlan = undefined;
                  st.draft.agentMappings = {};
                  st.draft.agents = st.agents.filter((a) => a.found).map((a) => a.n);
                  st.draft.projects = {};
                  st.draft.keys = [...new Set(z.records.map((r) => r.key))];
                });
              }}
            />
            <Divider />
            <OptionRow
              label="Chọn tất cả Skill"
              checked={allSelected}
              extra={`${selectedKeys.length}/${ks.length}`}
              onChange={() =>
                update((st) => {
                  st.draft.keys = allSelected ? [] : ks;
                })
              }
            />
            {ks.map((k) => {
              const r = p.records.find((x) => x.key === k)!;
              const agentsLabel = p.records
                .filter((x) => x.key === k)
                .map((x) => x.agent)
                .join(', ');
              return (
                <OptionRow
                  key={k}
                  label={r.name}
                  checked={selectedKeys.includes(k)}
                  extra={agentsLabel}
                  onChange={() =>
                    update((st) => {
                      const cur: string[] = st.draft.keys || [];
                      st.draft.keys = cur.includes(k)
                        ? cur.filter((x) => x !== k)
                        : [...cur, k];
                    })
                  }
                />
              );
            })}
          </>
        ),
        foot: footer(
          'Tiếp tục',
          () =>
            update((st) => {
              st.draft.stage = 'agents';
            }),
          !selectedKeys.length,
        ),
      };
    }

    if (d.stage === 'agents') {
      const selectedKeys: string[] = d.keys || [];
      const selectedAgents: string[] = d.agents || [];
      const selectedRecs = p.records.filter((r) => selectedKeys.includes(r.key));
      const wanted = [
        ...new Set(
          selectedRecs.map((r) =>
            r.adapterKey && !r.adapterKey.startsWith('custom:')
              ? (s.agents.find((a) => a.adapterKey === r.adapterKey)?.n ?? r.agent)
              : r.agent,
          ),
        ),
      ];
      const mappedProjects = cloudProjects(s, d);

      // GAP-20: Identify remote custom:* agents requiring explicit mapping to a local agent
      const customAdapterMap = new Map<string, string>();
      if (s.productionMode) {
        for (const r of selectedRecs) {
          if (r.adapterKey && r.adapterKey.startsWith('custom:')) {
            customAdapterMap.set(r.adapterKey, r.agent);
          }
        }
      }
      const agentMappings: Record<string, string> = d.agentMappings || {};
      const unmappedCustom = selectedRecs.some(
        (r) =>
          r.adapterKey?.startsWith('custom:') &&
          (r.scope !== 'Project' || Boolean(d.projects?.[r.projectId || '']?.trim())) &&
          !agentMappings[r.adapterKey],
      );
      const localAgentOptions = ['Chưa ánh xạ', ...s.agents.map((a) => a.n)];

      return {
        title: 'Khôi phục cài đặt Skill',
        body: (
          <>
            <Para>Kiểm tra Agent có sẵn trên máy này.</Para>
            {wanted.map((a) => {
              const found = s.agents.find((x) => x.n === a && x.found);
              return (
                <OptionRow
                  key={a}
                  label={a}
                  checked={selectedAgents.includes(a) && Boolean(found)}
                  extra={found ? 'Đã nhận diện' : 'Chưa nhận diện'}
                  disabled={!found}
                  onChange={() =>
                    update((st) => {
                      const cur: string[] = st.draft.agents || [];
                      st.draft.agents = cur.includes(a)
                        ? cur.filter((x) => x !== a)
                        : [...cur, a];
                    })
                  }
                />
              );
            })}
            {s.productionMode && customAdapterMap.size > 0 ? (
              <>
                <Divider />
                <strong>Ánh xạ AI Agent tùy chỉnh ({customAdapterMap.size})</strong>
                {[...customAdapterMap.entries()].map(([adapterKey, remoteName], idx) => {
                  const mappedUuid = agentMappings[adapterKey];
                  const mappedName =
                    s.agents.find((ag) => ag.uuid === mappedUuid)?.n || 'Chưa ánh xạ';
                  return (
                    <SelectField
                      key={adapterKey}
                      label={`${remoteName} (cần ánh xạ)`}
                      fieldKey={`custommap${idx}`}
                      value={mappedName}
                      options={localAgentOptions}
                      onChange={(chosenName) => {
                        const targetUuid =
                          s.agents.find((ag) => ag.n === chosenName)?.uuid || '';
                        update((st) => {
                          if (!st.draft.agentMappings) st.draft.agentMappings = {};
                          if (targetUuid) st.draft.agentMappings[adapterKey] = targetUuid;
                          else delete st.draft.agentMappings[adapterKey];
                          st.draft.err = '';
                        });
                      }}
                    />
                  );
                })}
              </>
            ) : null}
            {mappedProjects.length ? (
              <>
                <Divider />
                <strong>Ánh xạ dự án ({mappedProjects.length})</strong>
                {mappedProjects.map((proj, i) => (
                  <div key={proj.key} className="project-map">
                    <Muted>
                      {proj.records.length} vị trí ·{' '}
                      {[...new Set(proj.records.map((r) => r.agent))].join(', ')}
                    </Muted>
                    <TextField
                      label={proj.name}
                      fieldKey={`cloudproject${i}`}
                      value={d.projects?.[proj.key] || ''}
                      placeholder="Thư mục mới · bỏ trống để bỏ qua"
                      onChange={(x) =>
                        update((st) => {
                          if (!st.draft.projects) st.draft.projects = {};
                          st.draft.projects[proj.key] = x;
                          st.draft.err = '';
                        })
                      }
                    />
                    {s.productionMode ? (
                      <Button
                        label="Chọn thư mục..."
                        icon="folder"
                        onClick={() => {
                          void tauriBackend.pickDirectory(`Chọn thư mục cho ${proj.name}`).then((picked) => {
                            if (typeof picked === 'string' && picked) {
                              update((st) => {
                                if (!st.draft.projects) st.draft.projects = {};
                                st.draft.projects[proj.key] = picked;
                                st.draft.err = '';
                              });
                            }
                          });
                        }}
                      />
                    ) : null}
                  </div>
                ))}
              </>
            ) : null}
            <Note>
              Mỗi dự án có đường dẫn riêng. Bỏ trống để bỏ qua; không dùng đường dẫn máy cũ.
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
                  st.draft.err = undefined;
                  st.draft.livePlan = undefined;
                })
              }
            />
            <Button
              label="Xem trước"
              className="primary"
              disabled={s.productionMode && unmappedCustom}
              onClick={() => {
                if (s.productionMode) {
                  void runBackend(
                    () => tauriBackend.cloudRestorePlan(buildCloudRestoreRequest(s, d)),
                    {
                      refresh: false,
                      onSuccess: (plan) => {
                        update((st) => {
                          st.draft.livePlan = plan;
                          st.draft.err = '';
                          st.draft.stage = 'review';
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
                const errors = cloudProjectErrors(s, d);
                if (errors.length) {
                  update((st) => {
                    st.draft.err = errors.join('\n');
                  });
                  return;
                }
                update((st) => {
                  st.draft.err = '';
                  st.draft.stage = 'review';
                });
              }}
            />
          </>
        ),
      };
    }

    if (s.productionMode && d.livePlan) {
      const livePlan = d.livePlan as InstallPlanDto;
      const skillIds = [...new Set(livePlan.rows.map((r) => r.skill_uuid))];
      return {
        title: 'Khôi phục cài đặt Skill',
        body: (
          <>
            <Para>
              {livePlan.ready_count} sẵn sàng cài · {livePlan.link_count} liên kết ·{' '}
              {livePlan.blocked_count} bỏ qua / cần xử lý
            </Para>
            {skillIds.map((suuid) => {
              const list = livePlan.rows.filter((r) => r.skill_uuid === suuid);
              return (
                <div key={suuid} className="restore-skill">
                  <strong>{list[0]?.skill_name}</strong>
                  {list.map((r, idx) => (
                    <div key={`${r.agent_uuid}-${idx}`} className="restore-target">
                      <Muted>
                        {r.agent_name} · {r.scope}
                        {r.project_path ? ` · ${r.project_path}` : ''}
                      </Muted>
                      <span className="muted">{r.reason}</span>
                    </div>
                  ))}
                </div>
              );
            })}
            <Note>Đã kiểm tra đĩa trực tiếp; không tự ghi đè bản cài đã tồn tại khác nội dung.</Note>
          </>
        ),
        foot: (
          <>
            <Button
              label="Quay lại"
              onClick={() =>
                update((st) => {
                  st.draft.stage = 'agents';
                  st.draft.livePlan = undefined;
                })
              }
            />
            <Button
              label="Cài đặt hàng loạt"
              className="primary"
              disabled={!livePlan.can_commit}
              onClick={() => cloudApply(clone(d))}
            />
          </>
        ),
      };
    }

    const rows = cloudRows(s, d);
    const ready = rows.filter((r) => r.reason === 'Sẵn sàng');
    const uniqueKeys = [...new Set(rows.map((r) => r.key))];

    return {
      title: 'Khôi phục cài đặt Skill',
      body: (
        <>
          <Para>
            {ready.length} vị trí sẵn sàng · {rows.length - ready.length} bỏ qua / dùng
            chung
          </Para>
          {uniqueKeys.map((k) => {
            const list = rows.filter((r) => r.key === k);
            return (
              <div key={k} className="restore-skill">
                <strong>{list[0]?.name}</strong>
                {list.map((r, idx) => (
                  <div key={`${r.agent}-${idx}`} className="restore-target">
                    <Muted>
                      {r.agent} · {r.scope}
                      {r.project ? ` · ${r.project}` : ''}
                    </Muted>
                    <span className="muted">{r.reason}</span>
                  </div>
                ))}
              </div>
            );
          })}
          <Note>Chỉ cài các mục sẵn sàng; không tự ghi đè bản cài đã tồn tại.</Note>
        </>
      ),
      foot: (
        <>
          <Button
            label="Quay lại"
            onClick={() =>
              update((st) => {
                st.draft.stage = 'agents';
              })
            }
          />
          <Button
            label="Cài đặt hàng loạt"
            className="primary"
            disabled={!ready.length}
            onClick={() => cloudApply(clone(d))}
          />
        </>
      ),
    };
  }

  if (m === 'cloudRestoreResult') {
    const resultRows: Array<{
      name: string;
      agent: string;
      project?: string;
      reason: string;
    }> = d.rows || [];
    return {
      title: 'Kết quả khôi phục',
      body: (
        <>
          <Para>
            {s.productionMode
              ? `${d.ok} vị trí đã cài · ${d.linked || 0} liên kết · ${d.skipped} bỏ qua`
              : `${d.ok} vị trí đã cài mẫu · ${d.linked || 0} liên kết · ${d.skipped} bỏ qua`}
          </Para>
          {resultRows.map((r, idx) =>
            renderLine(
              r.name,
              `${r.agent}${r.project ? ` · ${r.project}` : ''} · ${r.reason}`,
              undefined,
              undefined,
              `${r.name}-${r.agent}-${idx}`,
            ),
          )}
          {!s.productionMode ? (
            <Muted>Không ghi file lên máy tính trong prototype.</Muted>
          ) : null}
        </>
      ),
      foot: (
        <>
          <Button label="Quản lý Agent" onClick={() => nav('agents')} />
          {doneBtn}
        </>
      ),
    };
  }

  if (m === 'cloudSuccess') {
    return {
      title: 'Đồng bộ hoàn tất',
      body: (
        <>
          <Para>
            {s.productionMode
              ? 'Thư viện và hồ sơ thiết bị đã được cập nhật với Google Drive.'
              : 'Thư viện và hồ sơ cài đặt mẫu đã được cập nhật.'}
          </Para>
          {renderLine('Thư viện', `${s.items.length} Skill`)}
          {renderLine('Thiết bị', c.device)}
          {!s.productionMode ? (
            <Muted>Không có dữ liệu được gửi lên Google Drive.</Muted>
          ) : null}
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'cloudIssue') {
    const messages: Record<string, [string, string]> = {
      offline: [
        'Không có kết nối',
        'Các thay đổi được giữ trên máy. Đồng bộ lại khi kết nối trở lại.',
      ],
      quota: [
        'Hết dung lượng Google Drive',
        'Giải phóng dung lượng hoặc xuất bản sao lưu. Dữ liệu trên máy không bị ảnh hưởng.',
      ],
      expired: [
        'Cần đăng nhập lại',
        'Phiên Google đã hết hạn. Thư viện cục bộ vẫn sử dụng bình thường.',
      ],
      reset: [
        'Dữ liệu đám mây đã được đặt lại',
        d.message || 'Dữ liệu đám mây đã bị xóa từ thiết bị khác. Đồng bộ tạm dừng để bạn xác nhận lại.',
      ],
      error: [
        'Đồng bộ chưa hoàn tất',
        d.message || 'Không ghi đè dữ liệu cục bộ. Bạn có thể thử lại.',
      ],
      rate: [
        'Tạm giới hạn yêu cầu',
        'Dịch vụ đang giới hạn tốc độ. Thử lại sau.',
      ],
    };
    const [issueTitle, issueMsg] = messages[d.reason] || messages.error;
    return {
      title: issueTitle,
      body: (
        <>
          <Para>{issueMsg}</Para>
          {!s.productionMode ? <Note>Trạng thái lỗi minh họa.</Note> : null}
        </>
      ),
      foot: (
        <>
          <Button label="Để sau" onClick={closeModal} />
          <Button
            label={
              d.reason === 'expired'
                ? 'Đăng nhập lại'
                : s.productionMode
                  ? 'Thử lại'
                  : 'Thử lại mẫu'
            }
            className="primary"
            onClick={() => {
              const reason = d.reason;
              update((st) => {
                st.cloud.net = 'ready';
              });
              if (reason === 'expired') openModal('cloudReauth');
              else if (s.productionMode && reason === 'reset') openModal('cloudFirst', { existing: false });
              else cloudRun();
            }}
          />
        </>
      ),
    };
  }

  if (m === 'cloudReauth') {
    return {
      title: 'Kết nối lại tài khoản',
      body: (
        <Para>Xác thực lại cùng tài khoản Google. Không thay đổi thư viện cục bộ.</Para>
      ),
      foot: footer(
        s.productionMode ? 'Tiếp tục với Google' : 'Tiếp tục với Google (mẫu)',
        () => {
          if (s.productionMode) {
            cloudLogin(false);
            return;
          }
          update((st) => {
            st.cloud.net = 'ready';
          });
          cloudRun();
        },
      ),
    };
  }

  if (m === 'cloudConflict') {
    const plan = s.productionMode ? null : cloudPlan(s);
    const row = plan ? plan.rows.find((x) => x.key === d.key) || plan.conflicts[0]
      : d.key && d.signature ? { key: d.key, signature: d.signature,
        l: d.localDeleted ? null : { n: d.name }, r: d.remoteDeleted ? null : { n: d.name } } : null;
    if (!row) {
      return {
        title: 'Dữ liệu đã thay đổi',
        body: <Para>Không còn xung đột cần xử lý.</Para>,
        foot: footer('Đồng bộ lại', cloudRun),
      };
    }

    const pair = s.productionMode && d.cloudPair;
    const deleted = !row.l || !row.r;
    const activeChoice = d.choice || 'keep';
    const compareData = !d.compare ? null : plan ? cloudCompareLines(s, row.key) : {
      localLines: d.localLines ?? [], remoteLines: d.remoteLines ?? [],
      length: Math.max(d.localLines?.length ?? 0, d.remoteLines?.length ?? 0),
    };

    return {
      title: 'Phát hiện xung đột đồng bộ',
      body: (
        <>
          <Para>
            {deleted
              ? 'Một máy đã xóa Skill, máy khác đã chỉnh sửa.'
              : 'Skill đã được chỉnh sửa trên cả hai thiết bị.'}{' '}
            · {plan ? plan.conflicts.length : d.total} mục chưa xử lý
          </Para>
          {renderLine(row.l?.n || row.r?.n || 'Skill', pair ? 'Nhánh Drive A · Nhánh Drive B' : 'Bản trên máy · Bản đã lưu')}
          <Button
            label={d.compare ? 'Ẩn đối chiếu' : 'Xem đối chiếu'}
            className="full"
            onClick={() =>
              update((st) => {
                st.draft.compare = !st.draft.compare;
              })
            }
          />
          {compareData ? (
            <div className="sync-compare">
              <section>
                <strong>{pair ? 'Nhánh Drive A' : 'Bản trên máy'}</strong>
                <pre tabIndex={0} aria-label={pair ? 'Nội dung Nhánh Drive A' : 'Nội dung bản trên máy'}>
                  {Array.from({ length: compareData.length }, (_, i) => (
                    <span
                      key={i}
                      className={
                        compareData.localLines[i] !== compareData.remoteLines[i]
                          ? 'diff-line'
                          : ''
                      }
                    >
                      {compareData.localLines[i] ?? ''}
                    </span>
                  ))}
                </pre>
              </section>
              <section>
                <strong>{pair ? 'Nhánh Drive B' : 'Bản đã lưu'}</strong>
                <pre tabIndex={0} aria-label={pair ? 'Nội dung Nhánh Drive B' : 'Nội dung bản đã lưu'}>
                  {Array.from({ length: compareData.length }, (_, i) => (
                    <span
                      key={i}
                      className={
                        compareData.localLines[i] !== compareData.remoteLines[i]
                          ? 'diff-line'
                          : ''
                      }
                    >
                      {compareData.remoteLines[i] ?? ''}
                    </span>
                  ))}
                </pre>
              </section>
            </div>
          ) : null}
          <OptionRow
            label={deleted ? 'Giữ bản còn tồn tại' : 'Giữ cả hai bản'}
            checked={activeChoice === 'keep'}
            extra="Khuyến nghị"
            radio
            group="conflict"
            onChange={() =>
              update((st) => {
                st.draft.choice = 'keep';
              })
            }
          />
          <OptionRow
            label={pair ? (row.l ? 'Giữ bản A' : 'Giữ trạng thái xóa của A') : row.l ? 'Giữ bản trên máy' : 'Giữ trạng thái xóa trên máy'}
            checked={activeChoice === 'local'}
            extra="Sao lưu bản cũ"
            radio
            group="conflict"
            onChange={() =>
              update((st) => {
                st.draft.choice = 'local';
              })
            }
          />
          <OptionRow
            label={pair ? (row.r ? 'Giữ bản B' : 'Giữ trạng thái xóa của B') : row.r ? 'Giữ bản đã lưu' : 'Giữ trạng thái xóa trên Drive'}
            checked={activeChoice === 'remote'}
            extra="Sao lưu bản cũ"
            radio
            group="conflict"
            onChange={() =>
              update((st) => {
                st.draft.choice = 'remote';
              })
            }
          />
        </>
      ),
      foot: footer('Áp dụng', () =>
        cloudResolve({
          ...d,
          key: d.key || row.key,
          signature: d.signature || row.signature,
          choice: activeChoice,
        }),
      ),
    };
  }

  if (m === 'cloudData') {
    return {
      title: 'Dữ liệu Google Drive',
      body: (
        <>
          {renderLine('Thư viện đã lưu', `${s.productionMode ? c.remoteSkillCount ?? "—" : c.remote?.items.length || 0} Skill`)}
          {renderLine('Hồ sơ thiết bị', `${devices.length} hồ sơ`)}
          <Note>
            Dung lượng dùng chung với Google Drive. Dữ liệu cục bộ vẫn được giữ khi tắt đồng
            bộ.
          </Note>
          {c.conflictBackups.length ? (
            <Button
              label={`Bản sao xung đột (${c.conflictBackups.length})`}
              className="full"
              onClick={() => openModal('cloudBackups')}
            />
          ) : null}
          <Button
            label={c.paused ? 'Tiếp tục đồng bộ' : 'Tạm dừng đồng bộ'}
            className="full"
            onClick={() => openModal(c.paused ? 'cloudResume' : 'cloudPause')}
          />
          <Button
            label="Xóa dữ liệu đã đồng bộ"
            className="danger full"
            onClick={() => openModal('cloudDelete', { confirmed: false })}
          />
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'cloudBackups') {
    return {
      title: 'Bản sao xung đột',
      body: (
        <>
          <Note>
            {s.productionMode
              ? 'Các bản sao xung đột được lưu an toàn cục bộ (không bị xóa khi xóa dữ liệu Drive). Khôi phục sẽ tạo Skill mới độc lập.'
              : 'Các bản sao mẫu được giữ trong phiên này. Khôi phục tạo Skill mới, không ghi đè thư viện.'}
          </Note>
          {s.productionMode ? (
            c.conflictBackups.length ? (
              c.conflictBackups.map((b) => {
                const snap = b.remote || b.local;
                return (
                  <div key={b.key} className="settingrow cloud-line">
                    <div className="grow">
                      <strong>{snap?.n || 'Skill sao lưu'}</strong>
                      <Muted>{snap?.d || 'Bản sao lưu xung đột'}</Muted>
                    </div>
                    <div className="cloud-actions">
                      <Button
                        label="Khôi phục bản sao"
                        onClick={() => {
                          void runBackend(() => tauriBackend.syncRestoreConflictBackup(b.key), {
                            toast: 'Đã khôi phục bản sao thành Skill mới trong Thư viện.',
                          });
                        }}
                      />
                      <IconButton
                        icon="trash"
                        label={`Xóa bản sao ${snap?.n || ''}`}
                        className="ghost danger"
                        onClick={() => {
                          void runBackend(() => tauriBackend.syncDeleteConflictBackup(b.key), {
                            toast: 'Đã xóa bản sao xung đột.',
                          });
                        }}
                      />
                    </div>
                  </div>
                );
              })
            ) : (
              <Muted>Chưa có bản sao xung đột nào.</Muted>
            )
          ) : (
            c.conflictBackups.map((b, i) =>
              (['local', 'remote'] as const)
                .filter((k) => Boolean(b[k]))
                .map((k) => {
                  const snap = b[k]!;
                  return renderLine(
                    snap.n,
                    `${k === 'local' ? 'Bản trên máy' : 'Bản đã lưu'} · Xung đột ${i + 1}`,
                    'Khôi phục bản sao',
                    () => {
                      update((st) => {
                        cloudPut(st, 'skill:' + generateUUID(), {
                          ...cloudPayload(snap),
                          n: `${snap.n} (bản sao)`,
                        });
                        syncInstallStatus(st);
                      });
                      notify('Đã khôi phục bản sao vào thư viện mẫu.');
                    },
                    `${i}-${k}`,
                  );
                }),
            )
          )}
        </>
      ),
      foot: (
        <>
          <Button label="Quay lại" onClick={() => openModal('cloudData')} />
          {doneBtn}
        </>
      ),
    };
  }

  if (m === 'cloudPause') {
    return {
      title: 'Tạm dừng đồng bộ',
      body: (
        <Para>
          Không gửi thay đổi mới lên Drive. Dữ liệu hiện tại trên máy và Drive vẫn được giữ.
        </Para>
      ),
      foot: footer('Tạm dừng', () => {
        if (s.productionMode) {
          void runBackend(() => tauriBackend.syncSetSettings({ paused: true }), {
            closeModal: true,
            toast: 'Đã tạm dừng đồng bộ đám mây.',
          });
          return;
        }
        update((st) => {
          st.cloud.paused = true;
        });
        closeModal();
        notify('Đã tạm dừng đồng bộ mẫu.');
      }),
    };
  }

  if (m === 'cloudResume') {
    return {
      title: 'Tiếp tục đồng bộ',
      body: <Para>Đối chiếu dữ liệu trên máy và trên Drive trước khi cập nhật.</Para>,
      foot: footer('Tiếp tục', () => {
        if (s.productionMode) {
          void runBackend(() => tauriBackend.syncSetSettings({ paused: false }), {
            onSuccess: () => cloudRun(),
          });
          return;
        }
        update((st) => {
          st.cloud.paused = false;
        });
        cloudRun();
      }),
    };
  }

  if (m === 'cloudSignout') {
    return {
      title: 'Đăng xuất',
      body: (
        <Para>
          Dữ liệu trên máy và bản đã đồng bộ sẽ được giữ lại. Thay đổi mới không được đồng bộ
          cho đến khi đăng nhập lại.
        </Para>
      ),
      foot: footer('Đăng xuất', () => {
        if (s.productionMode) {
          void runBackend(() => tauriBackend.oauthSignOut(), {
            closeModal: true,
            toast: 'Đã đăng xuất Google Drive. Dữ liệu cục bộ vẫn được giữ nguyên.',
          });
          return;
        }
        update((st) => {
          st.cloud.signed = false;
          st.cloud.paused = true;
        });
        closeModal();
        notify('Đã đăng xuất mẫu.');
      }),
    };
  }

  if (m === 'cloudDelete') {
    return {
      title: 'Xóa dữ liệu đã đồng bộ',
      body: (
        <>
          <Note>
            Thao tác này xóa thư viện và hồ sơ đã lưu trên Drive. Không xóa dữ liệu trên máy.
            Đồng bộ sẽ tạm dừng.
          </Note>
          <OptionRow
            label="Tôi hiểu và muốn xóa dữ liệu đã lưu"
            checked={Boolean(d.confirmed)}
            onChange={() =>
              update((st) => {
                st.draft.confirmed = !st.draft.confirmed;
              })
            }
          />
        </>
      ),
      foot: (
        <>
          {cancelBtn}
          <Button
            label="Xóa dữ liệu"
            className="danger"
            disabled={!d.confirmed}
            onClick={() => {
              if (s.productionMode) {
                void runBackend(() => tauriBackend.syncDeleteCloudData(), {
                  progressTitle: 'Đang xóa dữ liệu Google Drive',
                  progressMsg: 'Ghi dấu reset epoch mới trước khi dọn gói trên đám mây.',
                  closeModal: true,
                  onSuccess: (account) => notify(account.status.startsWith('Đã đặt lại Cloud.')
                    ? account.status
                    : 'Đã xóa dữ liệu trên Drive. Bản sao cục bộ và dấu đặt lại được giữ nguyên.'),
                });
                return;
              }
              update((st) => {
                st.cloud.remote = null;
                st.cloud.baseItems = [];
                st.cloud.baseMeta = null;
                st.cloud.decisions = [];
                st.cloud.conflict = false;
                st.cloud.last = '';
                st.cloud.paused = true;
              });
              closeModal();
              notify('Đã xóa dữ liệu Cloud mẫu.');
            }}
          />
        </>
      ),
    };
  }

  return null;
}
