import React, { useEffect, useState } from 'react';
import { marketplaceRetryAt } from '../../services/tauri/marketplaceConnection';
import type { MarketplaceSkill, ModalType } from '../../types/models';
import { MP_CATEGORIES } from '../../data/fixtures';
import { useApp } from '../../state/AppContext';
import { mpRepoUrl, norm } from '../../services/validation';
import { syncInstallStatus } from '../../services/mock/libraryService';
import {
  mpAdd,
  mpGet,
  mpLocal,
  mpRepoAdd,
  mpStatus,
  mpTrash,
} from '../../services/mock/marketplaceService';
import { tauriBackend } from '../../services/tauri/tauriBackend';
import { Icon } from '../icons/Icon';
import {
  Button,
  IconButton,
  Muted,
  Note,
  OptionRow,
  Para,
  SelectField,
  Spacer,
  TextField,
} from '../common/FormControls';
import type { ModalContentResult } from './CoreModals';

export function useMarketplaceModalContent(m: ModalType): ModalContentResult | null {
  const {
    state: s,
    getRawState,
    update,
    runBackend,
    nav,
    openModal,
    closeModal,
    mpOpen,
    mpOpenLocal,
    mpAction,
    mpDownload,
    mpRefresh,
  } = useApp();

  const [clock, setClock] = useState(Date.now);
  const retryAt = marketplaceRetryAt(s.mp.repos) ?? (s.mp.networkError?.retryAt && s.mp.networkError.retryAt > Date.now() ? s.mp.networkError.retryAt : undefined);
  useEffect(() => {
    if (m !== 'mpNetwork' || !retryAt) return;
    const timer = window.setTimeout(() => setClock(Date.now()), Math.min(2_147_000_000, Math.max(50, retryAt - Date.now() + 50)));
    return () => window.clearTimeout(timer);
  }, [m, retryAt, clock]);
  const d = s.draft;
  const p: MarketplaceSkill | undefined = d.snapshot ?? mpGet(s, d.key);

  const cancelBtn = <Button label="Hủy" onClick={closeModal} />;
  const doneBtn = <Button label="Xong" className="primary" onClick={closeModal} />;
  const footer = (label: string, onClick: () => void, disabled = false) => (
    <>
      {cancelBtn}
      <Button label={label} className="primary" disabled={disabled} onClick={onClick} />
    </>
  );

  if (m === 'mpFilter') {
    return {
      title: 'Bộ lọc Marketplace',
      body: (
        <>
          <SelectField
            label="Danh mục"
            fieldKey="mpcat"
            value={d.category || 'Tất cả'}
            options={MP_CATEGORIES}
            onChange={(v) =>
              update((st) => {
                st.draft.category = v;
              })
            }
          />
          <SelectField
            label="Trạng thái"
            fieldKey="mpstatus"
            value={d.status || 'Tất cả'}
            options={[
              'Tất cả',
              'Chưa tải',
              'Đã tải',
              'Có cập nhật',
              'Trong thùng rác',
              'Có trên máy',
            ]}
            onChange={(v) =>
              update((st) => {
                st.draft.status = v;
              })
            }
          />
          <SelectField
            label="Sắp xếp"
            fieldKey="mpsort"
            value={d.sort || 'Mặc định'}
            options={['Mặc định', 'Mới cập nhật', 'Tên A–Z']}
            onChange={(v) =>
              update((st) => {
                st.draft.sort = v;
              })
            }
          />
        </>
      ),
      foot: (
        <>
          <Button
            label="Đặt lại"
            onClick={() =>
              update((st) => {
                Object.assign(st.draft, {
                  category: 'Tất cả',
                  status: 'Tất cả',
                  sort: 'Mặc định',
                });
              })
            }
          />
          <Spacer />
          {footer('Áp dụng', () => {
            update((st) => {
              Object.assign(st.mp, {
                category: st.draft.category,
                status: st.draft.status,
                sort: st.draft.sort,
                limit: 20,
                selected: null,
                file: '',
              });
            });
            closeModal();
          })}
        </>
      ),
    };
  }

  if (m === 'mpMenu') {
    return {
      title: 'Marketplace',
      body: (
        <>
          <Button
            label="Nhập từ URL GitHub"
            icon="download"
            className="menurow"
            onClick={() => openModal('mpUrl', { url: '' })}
          />
          <Button
            label="Quản lý kho Skill"
            icon="library"
            className="menurow"
            onClick={() => openModal('mpRepos')}
          />
          <Button
            label="Kiểm tra cập nhật"
            icon="refresh"
            className="menurow"
            onClick={() => openModal('mpUpdates')}
          />
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'mpRepos') {
    return {
      title: 'Kho Skill GitHub',
      body: (
        <>
          <Para>
            Chỉ lập chỉ mục Agent Skills trong repository đã chọn. Tắt kho không xóa Skill đã
            tải.
          </Para>
          {s.mp.repos.map((r) => (
            <div key={r.repo} className="mp-repo">
              <OptionRow
                label={r.repo}
                checked={r.enabled}
                onChange={() => {
                  if (s.productionMode && r.repoId) {
                    void runBackend(() => tauriBackend.marketplaceToggleRepo(r.repoId!, !r.enabled), { actionKey: `repo:${r.repoId}` });
                    return;
                  }
                  update((st) => {
                    const target = st.mp.repos.find((x) => x.repo === r.repo);
                    if (target) target.enabled = !target.enabled;
                    st.mp.selected = null;
                    st.mp.file = '';
                  });
                }}
              />
              <Muted>
                {r.count} Skill · {r.state}
              </Muted>
              <IconButton
                icon="trash"
                label={`Xóa kho ${r.repo}`}
                className="ghost danger"
                onClick={() => openModal('mpRemove', { repo: r.repo })}
              />
            </div>
          ))}
          <Button
            label="Thêm repository"
            icon="plus"
            className="full"
            onClick={() => openModal('mpAddRepo', { url: '' })}
          />
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'mpAddRepo' || m === 'mpUrl') {
    const add = m === 'mpAddRepo';
    return {
      title: add ? 'Thêm repository GitHub' : 'Nhập từ URL GitHub',
      body: (
        <>
          <TextField
            label={add ? 'URL repository' : 'URL repository hoặc thư mục Skill'}
            fieldKey="mpurl"
            value={d.url || ''}
            placeholder="https://github.com/owner/repo"
            onChange={(v) =>
              update((st) => {
                st.draft.url = v;
                st.draft.err = '';
              })
            }
          />
          <Muted>
            {add
              ? 'Chỉ chấp nhận repository công khai.'
              : s.productionMode
                ? 'Hỗ trợ repository hoặc đường dẫn tree/blob. Tự động xác định nhánh, commit và thư mục SKILL.md.'
                : 'Hỗ trợ repository hoặc đường dẫn tree/blob. Ứng dụng thật sẽ xác định commit và thư mục Skill.'}
          </Muted>
          <Note>
            {s.productionMode
              ? 'Chỉ hỗ trợ repository GitHub công khai qua HTTPS.'
              : 'Bản prototype sử dụng danh mục mẫu; không truy cập GitHub hoặc xác minh URL từ xa.'}
          </Note>
        </>
      ),
      foot: footer(add ? 'Thêm kho' : 'Xem trước', () => {
        const u = mpRepoUrl(d.url || '');
        if (
          !u ||
          (add && u.parts.length) ||
          (!add && u.parts.length && (!['tree', 'blob'].includes(u.parts[0]) || u.parts.length < 3))
        ) {
          update((st) => {
            st.draft.err =
              'Nhập URL HTTPS GitHub hợp lệ' + (add ? ' ở cấp repository.' : '.');
          });
          return;
        }
        if (add) {
          if (s.productionMode) {
            void runBackend(() => tauriBackend.marketplaceAddRepo(d.url || u.repo), {
              toast: `Đã thêm nguồn ${u.repo}.`,
              onSuccess: () => openModal('mpRepos'),
              onError: (err) => {
                update((st) => {
                  st.draft.err = err.message;
                });
              },
            });
            return;
          }
          let added = false;
          update((st) => {
            added = mpRepoAdd(st, u.repo);
            if (!added) st.draft.err = 'Repository đã có trong danh mục.';
          });
          if (added) openModal('mpRepos');
        } else {
          if (s.productionMode) {
            const submittedUrl=d.url || '', workspace=s.backendMeta?.workspaceUuid, root=s.library;
            let progress:typeof d | undefined;
            const owns=()=>{const now=getRawState();return now.modal==='progress' && now.draft===progress && now.backendMeta?.workspaceUuid===workspace && now.library===root;};
            void runBackend(() => {progress=getRawState().draft;return tauriBackend.marketplaceInspectUrl(submittedUrl);}, {
              progressTitle: 'Đang kiểm tra URL GitHub',
              progressMsg: 'Xác định nhánh, commit và tệp SKILL.md từ GitHub.',
              refresh: false,
              onSuccess: (entry) => {
                if(!owns()) return;
                update((st) => {
                  const mapped = {
                    key: entry.key,
                    entryId: entry.entry_id,
                    packageHash: entry.package_hash,
                    commitSha: entry.commit_sha,
                    n: entry.name,
                    d: entry.description,
                    repo: entry.repo,
                    g: entry.category,
                    path: entry.path,
                    date: entry.date,
                    license: entry.license,
                    req: entry.requirements,
                    rev: entry.rev,
                    md: entry.skill_md,
                    files: entry.files,
                    risk: entry.risk,
                    backendStatus: entry.status,
                    statusNote: entry.status_note ?? null,
                    localSkillUuid: entry.local_skill_uuid ?? null,
                  };
                  const idx = st.mp.catalog.findIndex((c) => c.key === mapped.key);
                  if (idx >= 0) st.mp.catalog[idx] = mapped;
                  else st.mp.catalog.unshift(mapped);
                });
                openModal('mpUrlPreview', {
                  repo: entry.repo,
                  keys: [entry.key],
                });
              },
              onError: (err) => {
                if(owns()) openModal('mpUrl',{url:submittedUrl,err:err.message});
              },
            });
            return;
          }
          const matches = s.mp.catalog.filter(
            (x) =>
              norm(x.repo) === norm(u.repo) &&
              (!u.parts.length || u.parts.join('/').includes(x.path)),
          );
          openModal('mpUrlPreview', {
            repo: u.repo,
            keys: matches.map((x) => x.key),
          });
        }
      }),
    };
  }

  if (m === 'mpUrlPreview') {
    const keys: string[] = d.keys || [];
    return {
      title: 'Skill tìm thấy từ URL',
      body: (
        <>
          <Muted>{d.repo}</Muted>
          {keys.length ? (
            keys.map((k) => {
              const x = mpGet(s, k);
              if (!x) return null;
              const status = mpStatus(s, x);
              return (
                <div key={k} className="lineitem">
                  <div className="grow">
                    <strong>{x.n}</strong>
                    <Muted>{x.path}</Muted>
                  </div>
                  <Button
                    label={status === 'Chưa tải' ? 'Tải' : status}
                    onClick={() => {
                      nav('marketplace');
                      mpOpen(x);
                      mpAction(x);
                    }}
                  />
                </div>
              );
            })
          ) : (
            <Para>
              {s.productionMode
                ? 'Không tìm thấy Skill hợp lệ tại URL GitHub này.'
                : 'Không có Skill tương ứng trong dữ liệu mẫu. Bản chính thức sẽ kiểm tra repository, nhánh và SKILL.md qua GitHub.'}
            </Para>
          )}
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'mpRemove') {
    return {
      title: 'Xóa kho khỏi danh mục?',
      body: (
        <>
          <Para>{d.repo}</Para>
          <Muted>Skill đã tải và các bản cài Agent được giữ nguyên.</Muted>
        </>
      ),
      foot: footer('Xóa kho', () => {
        if (s.productionMode) {
          const repoObj = s.mp.repos.find((r) => r.repo === d.repo);
          if (repoObj?.repoId) {
            void runBackend(() => tauriBackend.marketplaceRemoveRepo(repoObj.repoId!), {
              actionKey: `repo:${repoObj.repoId}`,
              toast: `Đã xóa kho ${d.repo}.`,
              onSuccess: () => openModal('mpRepos'),
            });
            return;
          }
        }
        update((st) => {
          st.mp.repos = st.mp.repos.filter((r) => r.repo !== st.draft.repo);
          st.mp.selected = null;
          st.mp.file = '';
        });
        openModal('mpRepos');
      }),
    };
  }

  if (m === 'mpReview' && p) {
    return {
      title: 'Kiểm tra trước khi tải',
      body: (
        <>
          <Para>{p.n}</Para>
          <Muted>{p.repo}</Muted>
          <Note>
            {p.risk === 'review'
              ? s.productionMode
                ? 'Gói Skill có script đi kèm. Hãy đọc mã nguồn trước khi sử dụng.'
                : 'Gói mẫu có script đi kèm. Hãy đọc mã nguồn trước khi sử dụng.'
              : 'Chưa đối chiếu giấy phép. Cần kiểm tra quyền sử dụng tại repository.'}
          </Note>
          <Button
            label="Xem thông tin nguồn"
            icon="info"
            onClick={() => openModal('mpSource', { key: p.key, snapshot: p, back: 'review' })}
          />
          <OptionRow
            label="Tôi đã xem xét và muốn tiếp tục"
            checked={Boolean(d.accepted)}
            onChange={() =>
              update((st) => {
                st.draft.accepted = !st.draft.accepted;
              })
            }
          />
        </>
      ),
      foot: footer('Tải Skill', () => mpDownload(p), !d.accepted),
    };
  }

  if (m === 'mpSource' && p) {
    return {
      title: 'Nguồn GitHub',
      body: (
        <>
          <Para>{p.repo}</Para>
          <Muted>Thư mục: {p.path}</Muted>
          <div className="note wrap">{`https://github.com/${p.repo}`}</div>
          <Muted>
            {s.productionMode
              ? 'Nguồn repository GitHub công khai đã đối chiếu theo commit.'
              : 'URL repository minh họa. Không xác nhận đường dẫn hoặc phiên bản Skill trực tuyến.'}
          </Muted>
        </>
      ),
      foot:
        d.back === 'review' ? (
          <Button
            label="Quay lại"
            className="primary"
            onClick={() => openModal('mpReview', { key: p.key, snapshot: p, accepted: false })}
          />
        ) : (
          doneBtn
        ),
    };
  }

  if (m === 'mpBlocked') {
    return {
      title: 'Không thể tải Skill',
      body: (
        <>
          <Para>{p?.n || 'Skill'}</Para>
          <Note>
            {s.productionMode
              ? 'Gói Skill bị chặn do lỗi cấu trúc hoặc đường dẫn không an toàn. Không có tệp nào được nhập.'
              : 'Gói mẫu bị chặn do lỗi cấu trúc hoặc đường dẫn không an toàn. Không có tệp nào được nhập.'}
          </Note>
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'mpNetwork') {
    return {
      title:
        d.reason === 'rate'
          ? 'Đạt giới hạn truy cập GitHub'
          : d.reason === 'error'
            ? 'Không thể kết nối GitHub'
            : 'Không có kết nối mạng',
      body: (
        <>
          <Para>
            {d.reason === 'rate'
              ? !s.productionMode ? 'Hãy thử lại khi hết thời gian chờ do GitHub cung cấp.' : retryAt ? `GitHub cho phép thử lại từ ${new Date(retryAt).toLocaleString()}. Các nguồn khác và danh mục đã lưu vẫn dùng được.` : 'Thời gian chờ đã hết hoặc chưa được GitHub cung cấp. Có thể thử kiểm tra lại.'
              : 'Danh mục đã lưu vẫn xem được. Thao tác tải cần kết nối GitHub.'}
          </Para>
          <Muted>
            {s.productionMode
              ? 'Kiểm tra kết nối mạng hoặc giới hạn API GitHub rồi thử lại.'
              : 'Trạng thái lỗi mô phỏng. Không có request mạng thật.'}
          </Muted>
        </>
      ),
      foot: (
        <>
          {cancelBtn}
          <Button
            label={s.productionMode ? 'Thử lại' : 'Thử lại mẫu'}
            disabled={s.productionMode && !p && s.mp.repos.some(r => r.enabled) && s.mp.repos.filter(r => r.enabled).every(r => r.lastErrorCode === 'RATE_LIMITED' && Date.parse(r.nextRefreshAt || '') > Date.now())}
            className="primary"
            onClick={() => {
              update((st) => {
                st.mp.connection = 'ready';
              });
              closeModal();
              if (p) mpAction(p);
              else mpRefresh();
            }}
          />
        </>
      ),
    };
  }

  if (m === 'mpUpdates') {
    const list = s.mp.catalog.filter(
      (x) =>
        s.mp.repos.some((r) => r.repo === x.repo && r.enabled) && mpStatus(s, x) === 'Có cập nhật',
    );
    return {
      title: 'Cập nhật Skill',
      body: (
        <>
          <Muted>
            {s.productionMode
              ? `${list.length} Skill có bản nguồn mới.`
              : `${list.length} Skill có bản nguồn mới trong danh mục mẫu.`}
          </Muted>
          {list.length ? (
            list.map((x) => (
              <div key={x.key} className="lineitem">
                <div className="grow">
                  <strong>{x.n}</strong>
                  <Muted>{x.repo}</Muted>
                </div>
                <Button label="Cập nhật" onClick={() => mpAction(x)} />
              </div>
            ))
          ) : (
            <Para>Không có cập nhật trong danh mục đã lưu.</Para>
          )}
        </>
      ),
      foot: doneBtn,
    };
  }

  if (m === 'mpUpdate' && p) {
    const v = mpLocal(s, p);
    const dirty = Boolean(v && v.source && (v.source.locallyModified ?? v.md !== v.source.baseMD));
    const review = d.requiresReview || p.risk === 'review' || ['Chưa đối chiếu', 'Unspecified', 'NOASSERTION', ''].includes(p.license);
    return {
      title: 'Cập nhật Skill',
      body: (
        <>
          <Para>{p.n}</Para>
          <Muted>
            {v?.source?.rev || 'Bản hiện tại'} → {p.rev}
          </Muted>
          <Note>
            {dirty
              ? s.productionMode
                ? 'Bạn đã sửa SKILL.md. Nếu tiếp tục, bản chỉnh sửa được sao lưu an toàn trước khi thay thế.'
                : 'Bạn đã sửa SKILL.md. Nếu tiếp tục, bản chỉnh sửa được giữ dưới dạng snapshot mẫu trước khi thay thế.'
              : 'Bản cập nhật chỉ thay đổi thư viện. Các bản cài Agent sẽ được đánh dấu cần cập nhật.'}
          </Note>
          {review ? (
            <Note>Nguồn mới cần xem xét giấy phép hoặc script trước khi thay thế.</Note>
          ) : null}
          {dirty || review ? (
            <OptionRow
              label={
                dirty ? 'Đồng ý thay thế sau khi sao lưu' : 'Tôi đã xem xét nguồn mới'
              }
              checked={Boolean(d.accepted)}
              onChange={() =>
                update((st) => {
                  st.draft.accepted = !st.draft.accepted;
                })
              }
            />
          ) : null}
        </>
      ),
      foot: footer('Cập nhật', () => mpDownload(p, true), (dirty || review) && !d.accepted),
    };
  }

  if (m === 'mpDuplicate' && p) {
    return {
      title: 'Skill trùng tên',
      body: (
        <>
          <Para>{p.n} đã có một Skill khác nguồn cùng tên.</Para>
          <Note>
            Không ghi đè Skill hiện có. Có thể lưu riêng với tên hiển thị khác.
          </Note>
        </>
      ),
      foot: (
        <>
          {cancelBtn}
          <Button
            label="Lưu riêng"
            className="primary"
            onClick={() => {
              if (s.productionMode) {
                update((st) => {
                  st.draft.conflictAction = 'keep_separate';
                });
                mpDownload(p);
                return;
              }
              update((st) => {
                const base = `${p.n} (GitHub)`;
                let n = base;
                let i = 2;
                while (st.items.some((v) => norm(v.n) === norm(n))) n = `${base} ${i++}`;
                mpAdd(st, p, n);
              });
              openModal('mpSaved', { key: p.key });
            }}
          />
        </>
      ),
    };
  }

  if (m === 'mpTrash' && p) {
    return {
      title: 'Skill đang trong thùng rác',
      body: (
        <>
          <Para>{p.n}</Para>
          <Muted>Khôi phục bản đã lưu thay vì tạo thêm bản trùng.</Muted>
        </>
      ),
      foot: footer('Khôi phục', () => {
        if (s.productionMode) {
          const uuid = p.localSkillUuid || mpTrash(s, p)?.uuid;
          if (uuid) {
            void runBackend(() => tauriBackend.skillRestoreTrash(uuid), {
              toast: `Đã khôi phục ${p.n}.`,
              onSuccess: () => openModal('mpSaved', { key: p.key, snapshot: p }),
            });
            return;
          }
        }
        update((st) => {
          const v = mpTrash(st, p);
          if (v) {
            st.trash = st.trash.filter((x) => x.id !== v.id);
            if (!st.groups.includes(v.g)) v.g = 'Chưa phân nhóm';
            st.items.push(v);
            syncInstallStatus(st);
          }
        });
        openModal('mpSaved', { key: p.key });
      }),
    };
  }

  if (m === 'mpSaved' && p) {
    return {
      title: d.updated ? 'Đã cập nhật Skill' : 'Đã lưu vào thư viện',
      body: (
        <>
          <div className="lineitem">
            <Icon name="check" />
            <strong className="grow">{p.n}</strong>
          </div>
          <Muted>
            {d.updated
              ? 'Bản cài Agent chưa bị thay đổi.'
              : s.productionMode
                ? 'Đã lưu gói Skill vào nhóm Chưa phân nhóm.'
                : 'Đã lưu dữ liệu mẫu vào nhóm Chưa phân nhóm.'}
          </Muted>
          {s.productionMode ? null : <Muted>Không tạo file thật.</Muted>}
        </>
      ),
      foot: (
        <>
          <Button label="Tiếp tục khám phá" onClick={closeModal} />
          <Button label="Mở thư viện" className="primary" onClick={() => mpOpenLocal(p)} />
        </>
      ),
    };
  }

  if (m === 'mpFailure' && p) {
    return {
      title: 'Tải Skill thất bại',
      body: (
        <>
          <Para>{p.n}</Para>
          <Note>
            Không thể hoàn tất tải hoặc kiểm tra toàn vẹn. Không thay đổi thư viện.
          </Note>
        </>
      ),
      foot: footer('Thử lại', () => mpAction(p)),
    };
  }

  return null;
}
