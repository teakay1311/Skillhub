import {qaStart,qaNativeStartup} from '../services/qaPerformance';
import {canInstallAgent} from '../services/agentCapabilities';
import React, { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import type {
  AppState,
  InstallScope,
  MarketplaceSkill,
  ModalDraft,
  ModalType,
  PageId,
} from '../types/models';
import { createCloudFixture, createInitialAppState } from '../data/fixtures';
import { clone, cloudPath, norm } from '../services/validation';
import {
  getRecords,
  getSkill,
  isEditorDirty,
  syncInstallStatus,
} from '../services/mock/libraryService';
import { mpAdd, mpGet, mpLocal, mpStatus, mpTrash } from '../services/mock/marketplaceService';
import {
  cloudCommit,
  cloudConflictDraft,
  cloudDevices,
  cloudPlan,
  cloudProjectErrors,
  cloudProjectIdentity,
  cloudRows,
} from '../services/mock/cloudService';
import {
  SCAN_READY,
  SCAN_SAME,
  SCAN_SHARED,
  canSafelyReplaceInstall,
  scanAt,
  scanCommitInstall,
  scanExternalMP,
  scanLatest,
  scanLoad,
  scanOccupants,
  scanPlan,
  scanRememberInstall,
  scanState,
} from '../services/mock/scanService';

import {
  extractErrorMessage,
  isTauriProductionMode,
  tauriBackend,
  type AppBootstrapDto,
} from '../services/tauri/tauriBackend';
import { applyMarketplaceDetail, mergeReadSections, bindGroupDraft, bootstrapDtoToAppState, buildCloudRestoreRequest } from '../services/tauri/stateBridge';
import { detachCatalogRefresh, refreshMarketplaceCatalog } from '../services/tauri/catalogService';

export interface RunBackendOptions<T> {
  opId?: string;
  progressTitle?: string;
  progressMsg?: string;
  toast?: string;
  refresh?: boolean;
  closeModal?: boolean;
  onSuccess?: (val: T) => void;
  onError?: (err: { title: string; message: string; code?: string }) => void;
}

export interface AppActions {
  state: AppState;
  update: (fn: (s: AppState) => void) => void;
  refreshFromBackend: () => Promise<void>;
  inspectImport: (input: boolean | string[]) => Promise<void>;
  runBackend: <T>(task: () => Promise<T>, opts?: RunBackendOptions<T>) => Promise<T | null>;
  nav: (page: PageId, group?: string) => void;
  guard: (fn: () => void) => void;
  confirmDiscard: () => void;
  openModal: (type: ModalType, draft?: ModalDraft) => void;
  closeModal: () => void;
  notify: (msg: string) => void;
  openDetail: (id: number) => void;
  install: (ids: number[], mode?: 'install' | 'manage') => void;
  exportSkills: (ids: number[]) => void;
  showResult: (title: string, msg: string, lines?: string[]) => void;
  runOperation: (title: string, msg: string, fn: (s: AppState) => void) => void;
  applyInstall: (
    ids: number[],
    targets: string[],
    scope: InstallScope,
    project: string,
    replace?: boolean,
  ) => void;
  // Marketplace actions
  mpOpen: (p: MarketplaceSkill) => void;
  mpClose: () => void;
  mpOpenLocal: (p: MarketplaceSkill) => void;
  mpAction: (p: MarketplaceSkill) => void;
  mpDownload: (p: MarketplaceSkill, update?: boolean) => void;
  mpRefresh: () => void;
  mpEnsureCatalog: () => void;
  mpFilter: () => void;
  mpResetFilter: () => void;
  // Cloud Sync actions
  cloudConnect: (createNew: boolean) => void;
  cloudFinish: (first?: boolean, existing?: boolean) => void;
  cloudRun: () => void;
  cloudResolve: (d: ModalDraft) => void;
  cloudRestore: (id?: string) => void;
  cloudApply: (d: ModalDraft) => void;
  // Scan actions
  scanOpen: () => void;
  scanStart: (d?: { mode?: string; agents?: string[]; projects?: boolean }) => void;
  // Scenario / test hooks
  replaceState: (next: AppState, resetTokens?: boolean, sync?: boolean) => void;
  getRawState: () => AppState;
}

export const AppContext = createContext<AppActions | null>(null);

export const AppProvider: React.FC<{
  children: React.ReactNode;
  onBoot?: (actions: AppActions) => void;
}> = ({ children, onBoot }) => {
  const isProdBoot = isTauriProductionMode();
  const stateRef = useRef<AppState>(
    isProdBoot
      ? {
          ...createInitialAppState(),
          productionMode: true,
          items: [],
          trash: [],
          inst: [],
          logs: [],
          groups: ['Chưa phân nhóm'],
          mp: { ...createInitialAppState().mp, catalog: [], repos: [] },
          scan: { ...createInitialAppState().scan, observed: [], last: 'Chưa quét' },
        }
      : createInitialAppState(),
  );
  const [, setVersion] = useState(0);
  const pendingRef = useRef<(() => void) | null>(null);
  const priorFocusRef = useRef<string | null>(null);
  const opTokenRef = useRef(0);
  const loginToken = useRef(0);
  const lastModalRef = useRef<ModalType | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const refreshInFlightRef = useRef<Promise<void> | null>(null);
  const pendingActions = useRef(new WeakSet<object>());
  const writesInFlight = useRef(0);
  const deferredRefresh = useRef(false);
  const signingIn = useRef(false);
  const catalogRevision = useRef(0);
  const readSequence = useRef(0);
  const queuedReadSections = useRef<string[]>([]);
  const backendSnapshot = useRef<AppBootstrapDto|undefined>(undefined);
  const refreshQueuedRef = useRef<boolean>(false);

  const rerender = useCallback(() => {
    setVersion((v) => v + 1);
  }, []);

  const update = useCallback(
    (fn: (s: AppState) => void) => {
      fn(stateRef.current);
      rerender();
    },
    [rerender],
  );

  const openModalInternal = useCallback((s: AppState, type: ModalType, d: ModalDraft = {}) => {
    if (!s.modal && typeof document !== 'undefined') {
      const ae = document.activeElement as HTMLElement | null;
      priorFocusRef.current = ae?.dataset?.focus || ae?.id || null;
    }
    s.modal = type;
    s.draft = { ...d };
    if(d.snapshot)s.draft.snapshot={...d.snapshot,files:[...d.snapshot.files]};
    if (s.productionMode && (type === 'group' || type === 'move' ||
        (type === 'import' && d.stage === 'source' && d.caller !== 'editor'))) {
      bindGroupDraft(s, type, s.draft);
    }
    if (s.productionMode && type === 'metadata') {
      const original = getSkill(s, d.id);
      s.draft.workspaceUuid = s.backendMeta?.workspaceUuid;
      s.draft.skillUuid = original?.uuid;
      s.draft.originalGroupUuid = original?.groupUuid;
      s.draft.selectedGroupUuid = original?.groupUuid;
      s.draft.expectedRevision = original?.revision;
    }
    if (s.productionMode && type.startsWith('mp') && d.key && !d.snapshot) {
      const item=mpGet(s,d.key);s.draft.snapshot=item?{...item,files:[...item.files]}:undefined;
    }
    s.toast = '';
    if (s.productionMode && type === 'cloudFirst') {
      const currentDraft = s.draft;
      currentDraft.probing = true;
      const account = s.cloud.storeUuid;
      void tauriBackend.syncProbe().then(([existing,count]) => {
        const latest = stateRef.current;
        if (latest.modal !== 'cloudFirst' || latest.draft !== currentDraft || latest.cloud.storeUuid !== account) return;
        latest.cloud.remoteSkillCount = count;
        Object.assign(currentDraft, { existing, remoteCount: count, probing: false });
        rerender();
      }).catch(error => {
        if (stateRef.current.draft !== currentDraft || stateRef.current.cloud.storeUuid !== account) return;
        stateRef.current.modal = 'error';
        stateRef.current.draft = extractErrorMessage(error);
        rerender();
      });
    }
    if (type === 'filter') {
      Object.assign(s.draft, { filter: s.filter, sort: s.sort });
    }
    if (type === 'cloudConflict' && !s.draft.key) {
      const firstConflict = cloudPlan(s).conflicts[0];
      if (firstConflict) {
        const prevChoice = s.draft.choice;
        Object.assign(s.draft, cloudConflictDraft(firstConflict, Boolean(s.draft.compare)));
        if (prevChoice) s.draft.choice = prevChoice;
      }
    }
  }, []);

  // Closing a dialog drops its draft. Retain failed cancellations until the
  // next import or storage change in this workspace, never replay a commit.
  const pendingCancels = useRef(new Map<string, {
    id: string;
    workspace: string;
    inFlight?: Promise<void>;
  }>());
  const cancelPreview = useCallback((id: string, workspace: string) => {
    const key = JSON.stringify([workspace, id]);
    const pending = pendingCancels.current;
    const entry = pending.get(key) ?? { id, workspace };
    if (entry.inFlight) return entry.inFlight;
    pending.set(key, entry);
    entry.inFlight = tauriBackend.importCancel(id, workspace).then(
      () => { pending.delete(key); },
      (error: unknown) => {
        // An IPC failure says nothing about ownership. Retry on the next user action.
        if (extractErrorMessage(error).code === 'IMPORT_NOT_OWNED') pending.delete(key);
        entry.inFlight = undefined;
        throw error;
      },
    );
    return entry.inFlight;
  }, []);

  const closeModalInternal = useCallback((s: AppState) => {
    const clearedDraft = {};
    if (s.productionMode && s.draft.stagingId) {
      const workspace = s.draft.workspaceUuid;
      void cancelPreview(String(s.draft.stagingId), workspace).catch(error => {
        if (stateRef.current === s && !s.modal && s.draft === clearedDraft && s.backendMeta?.workspaceUuid === workspace) {
          openModalInternal(s, 'error', extractErrorMessage(error));
          rerender();
        }
      });
    }
    if (s.modal === 'cloudConflict' || (s.modal === 'progress' && s.cloud.decisions.length)) {
      s.cloud.decisions = [];
    }
    if (s.modal === 'discard') pendingRef.current = null;
    if (s.modal === 'progress') opTokenRef.current++;
    s.modal = null;
    s.draft = clearedDraft;
  }, [cancelPreview, openModalInternal, rerender]);

  const notifyInternal = useCallback(
    (s: AppState, t: string) => {
      s.toast = t;
      s.logs.push({ title: s.productionMode ? 'Hoạt động' : 'Thao tác mẫu', msg: t });
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
      const owner = s;
      toastTimerRef.current = window.setTimeout(() => {
        if (stateRef.current === owner && owner.toast === t) {
          owner.toast = '';
          rerender();
        }
      }, 5500);
    },
    [rerender],
  );

  const retryCancels = useCallback((workspace?: string) => {
    const origin = stateRef.current.draft;
    const retries: Promise<void>[] = [];
    for (const { id, workspace: owner } of pendingCancels.current.values()) {
      if (owner !== workspace || stateRef.current.backendMeta?.workspaceUuid !== owner) continue;
      // cancelPreview shares the in-flight request for this workspace and ID.
      retries.push(cancelPreview(id, owner).catch((error) => {
        const current = stateRef.current;
        if (current.draft === origin && current.backendMeta?.workspaceUuid === owner) {
          notifyInternal(current, extractErrorMessage(error).message);
        }
      }));
    }
    return Promise.all(retries);
  }, [cancelPreview, notifyInternal]);

  const navInternal = useCallback((s: AppState, p: PageId, g = 'Tất cả') => {
    qaStart('navigation_paint');
    Object.assign(s, {
      page: p,
      group: g,
      q: '',
      filter: 'all',
      selected: [],
      detail: null,
      agent: null,
      editor: null,
      modal: null,
      toast: '',
      expanded: false,
    });
  }, []);

  const showResultInternal = useCallback(
    (s: AppState, title: string, msg: string, lines: string[] = []) => {
      s.logs.push({ title, msg });
      openModalInternal(s, 'result', { title, msg, lines });
    },
    [openModalInternal],
  );

  const runOperationInternal = useCallback(
    (title: string, msg: string, fn: (s: AppState) => void) => {
      const token = ++opTokenRef.current;
      openModalInternal(stateRef.current, 'progress', { title, msg, percent: 25 });
      rerender();
      window.setTimeout(() => {
        if (token !== opTokenRef.current) return;
        stateRef.current.draft.percent = 70;
        rerender();
      }, 500);
      window.setTimeout(() => {
        if (token !== opTokenRef.current) return;
        fn(stateRef.current);
        rerender();
      }, 1500);
    },
    [openModalInternal, rerender],
  );

  const openDetailInternal = useCallback((s: AppState, id: number) => {
    s.detail = id;
    s.editor = null;
    s.modal = null;
    s.toast = '';
  }, []);

  const scanOpenInternal = useCallback(
    (s: AppState) => {
      openModalInternal(s, 'scanResults', {
        q: '',
        filter: 'Tất cả',
        selected: scanLatest(s)
          .filter((o) => scanState(s, o) === 'new')
          .map((o) => o.key),
      });
    },
    [openModalInternal],
  );

  const refreshFromBackendInternal = useCallback(async (propagate = false, sections:string[] = []) => {
    if (!stateRef.current.productionMode) return;
    if (refreshInFlightRef.current) {
      queuedReadSections.current=mergeReadSections(queuedReadSections.current,sections);
      refreshQueuedRef.current = true;
    } else {
      queuedReadSections.current=[...sections];
      refreshInFlightRef.current = (async () => {
        try {
          do {
            refreshQueuedRef.current = false;
            deferredRefresh.current = false;
            const revision = catalogRevision.current;
            const id=++readSequence.current;
            const requestedSections=backendSnapshot.current?queuedReadSections.current:[];
            const envelope=await tauriBackend.appReadState(requestedSections,id);
            if(envelope.request_id!==id || id!==readSequence.current)continue;
            const same=backendSnapshot.current?.workspace_uuid===envelope.workspace_uuid && backendSnapshot.current?.storage_root===envelope.storage_root;
            if(requestedSections.length && !same){backendSnapshot.current=undefined;refreshQueuedRef.current=true;continue;}
            const dto={...(same?backendSnapshot.current:{}),...envelope.data,capabilities:{...(same?backendSnapshot.current?.capabilities:{}),...envelope.data.capabilities}} as AppBootstrapDto;
            if (refreshQueuedRef.current || revision !== catalogRevision.current) {
              refreshQueuedRef.current = true;
              continue;
            }
            backendSnapshot.current=dto;
            stateRef.current = bootstrapDtoToAppState(dto, stateRef.current);
            rerender();
          } while (refreshQueuedRef.current && stateRef.current.productionMode);
        } finally {
          refreshInFlightRef.current = null;
        }
      })();
    }
    try {
      await refreshInFlightRef.current;
    } catch (err) {
      if (propagate) throw err;
      const info = extractErrorMessage(err);
      openModalInternal(stateRef.current, 'error', { title: info.title, message: info.message });
      rerender();
    }
  }, [openModalInternal, rerender]);

  const runBackendInternal = useCallback(
    async <T,>(task: () => Promise<T>, opts: RunBackendOptions<T> = {}): Promise<T | null> => {
      const origin = stateRef.current.draft;
      const modal = stateRef.current.modal;
      const seedWarning='Đã lưu cấu hình, chưa nạp được danh mục.';
      const priorSeedWarnings=new Set(stateRef.current.mp.repos.filter(r=>r.state===seedWarning).map(r=>r.repo));
      if (pendingActions.current.has(origin) || (stateRef.current.modal === 'progress' && opts.progressTitle)) return null;
      pendingActions.current.add(origin);
      if (opts.refresh !== false) { writesInFlight.current++; catalogRevision.current++; }
      if (opts.progressTitle) {
        openModalInternal(stateRef.current, 'progress', {
          title: opts.progressTitle,
          msg: opts.progressMsg || 'Đang xử lý...',
          opId: opts.opId,
        });
        rerender();
      }
      const progress = opts.progressTitle ? stateRef.current.draft : null;
      try {
        if (modal === 'storage' && pendingCancels.current.size) {
          const workspace = stateRef.current.backendMeta?.workspaceUuid;
          await retryCancels(workspace);
          if (stateRef.current.backendMeta?.workspaceUuid !== workspace) {
            throw new Error('Thư viện đã thay đổi. Vui lòng mở lại thao tác.');
          }
        }
        const res = await task();
        if (opts.refresh !== false) catalogRevision.current++;
        if (opts.refresh !== false && stateRef.current.productionMode) {
          await refreshFromBackendInternal(true);
        }
        if (opts.closeModal) {
          closeModalInternal(stateRef.current);
        }
        if (opts.toast) {
          notifyInternal(stateRef.current, opts.toast);
        }
        pendingActions.current.delete(origin);
        opts.onSuccess?.(res);
        if(stateRef.current.mp.repos.some(r=>r.state===seedWarning&&!priorSeedWarnings.has(r.repo)))notifyInternal(stateRef.current,seedWarning);
        if (progress && stateRef.current.modal === 'progress' && stateRef.current.draft === progress) {
          closeModalInternal(stateRef.current);
        }
        rerender();
        return res;
      } catch (err) {
        if (modal === 'import' && origin.stagingId && origin.workspaceUuid) {
          // A failed claim can leave a preview live after progress replaces it.
          await cancelPreview(String(origin.stagingId), origin.workspaceUuid).catch((error) => {
            const info = extractErrorMessage(error);
            if (info.code !== 'IMPORT_NOT_OWNED' && stateRef.current.backendMeta?.workspaceUuid === origin.workspaceUuid) {
              notifyInternal(stateRef.current, info.message);
            }
          });
        }
        const info = extractErrorMessage(err);
        if (info.code === 'ICLOUD_WAITING') await refreshFromBackendInternal();
        if (info.code === 'CANCELLED' && opts.opId && stateRef.current.draft.opId === opts.opId) {
          closeModalInternal(stateRef.current);
          notifyInternal(stateRef.current, 'Đã hủy thao tác.');
        } else if (opts.onError) {
          opts.onError(info);
        } else {
          openModalInternal(stateRef.current, 'error', {
            title: info.title,
            message: info.message,
          });
        }
        rerender();
        return null;
      } finally {
        if (opts.refresh !== false) writesInFlight.current--;
        if (!writesInFlight.current && deferredRefresh.current) void refreshFromBackendInternal();
        pendingActions.current.delete(origin);
      }
    },
    [cancelPreview, retryCancels, closeModalInternal, notifyInternal, openModalInternal, rerender, refreshFromBackendInternal],
  );

  const scanStartInternal = useCallback(
    (d: { mode?: string; agents?: string[]; projects?: boolean } = {}) => {
      if (stateRef.current.productionMode) {
        const meta = stateRef.current.backendMeta;
        const agentUuids = d.agents?.length
          ? d.agents
              .map((name) => meta?.agentUuidByName[name])
              .filter((x): x is string => Boolean(x))
          : undefined;
        const opId = crypto.randomUUID();
        void runBackendInternal(
          () =>
            tauriBackend.scanStart({
              agent_uuids: agentUuids,
              include_projects: d.projects !== false,
            }, opId),
          {
            opId,
            progressTitle: 'Đang quét Skill',
            progressMsg: 'Kiểm tra thư mục AI Agent và Project đã đăng ký. Không thực thi script.',
            onSuccess: (scan) => {
              if (scan.cancelled) {
                closeModalInternal(stateRef.current);
                notifyInternal(stateRef.current, `Đã dừng quét sau ${scan.total_locations} vị trí.`);
                return;
              }
              scanOpenInternal(stateRef.current);
            },
          },
        );
        return;
      }
      runOperationInternal(
        'Đang quét Skill',
        'Kiểm tra thư mục Agent và Project đã đăng ký. Không thực thi script.',
        (s) => {
          scanLoad(
            s,
            d.mode || 'normal',
            d.agents || s.agents.filter((a) => a.found).map((a) => a.n),
            d.projects !== false,
          );
          scanOpenInternal(s);
        },
      );
    },
    [runBackendInternal, runOperationInternal, scanOpenInternal],
  );

  const cloudFinishInternal = useCallback(
    (s: AppState, first = false, existing = false) => {
      const c = s.cloud;
      if (!c.connected || c.paused) {
        c.decisions = [];
        closeModalInternal(s);
        return;
      }
      if (c.net !== 'ready' || (!c.remote && c.baseItems.length)) {
        c.decisions = [];
        openModalInternal(s, 'cloudIssue', {
          reason: c.net !== 'ready' ? c.net : 'error',
        });
        return;
      }
      const plan = cloudPlan(s);
      if (plan.conflicts.length) {
        c.conflict = true;
        openModalInternal(s, 'cloudConflict', {
          ...cloudConflictDraft(plan.conflicts[0]),
          first,
          existing,
        });
        return;
      }
      cloudCommit(s, plan);
      if (first) openModalInternal(s, 'cloudFirstResult', { existing });
      else {
        closeModalInternal(s);
        notifyInternal(s, 'Đã đồng bộ thư viện và hồ sơ mẫu.');
      }
    },
    [closeModalInternal, notifyInternal, openModalInternal],
  );

  const cloudRunInternal = useCallback(
    (s: AppState) => {
      if (s.productionMode) {
        if (!s.cloud.connected) {
          openModalInternal(s, 'cloudConnect');
          return;
        }
        if (s.cloud.needsFirstSetup) {
          openModalInternal(s, 'cloudFirst', { existing: (s.cloud.remoteSkillCount ?? 0) > 0 });
          return;
        }
        if (s.cloud.paused) {
          openModalInternal(s, 'cloudResume');
          return;
        }
        void runBackendInternal(() => tauriBackend.syncNow(), {
          progressTitle: 'Đang đồng bộ',
          progressMsg: 'Đối chiếu thư viện và hồ sơ thiết bị với thư mục iCloud.',
          onSuccess: (res) => {
            const st = stateRef.current;
            if (res.status === 'conflicts' && res.conflicts.length > 0) {
              const cf = res.conflicts[0];
              st.cloud.conflict = true;
              openModalInternal(st, 'cloudConflict', {
                cloudPair: cf.cloud_pair,
                key: cf.conflict_id,
                skillUuid: cf.skill_uuid,
                name: cf.display_name,
                signature: cf.signature,
                localLines: cf.local_lines,
                remoteLines: cf.remote_lines,
                choice: 'keep',
                localDeleted: cf.local_deleted, remoteDeleted: cf.remote_deleted,
                compare: false,
                total: cf.total_conflicts,
              });
            } else if (res.status === 'reset_detected') {
              openModalInternal(st, 'cloudIssue', {
                reason: 'reset',
                message: res.message,
              });
            } else if (res.status === 'first_setup_required') {
              openModalInternal(st, 'cloudFirst', { existing: true });
            } else {
              closeModalInternal(st);
              notifyInternal(st, res.message);
            }
          },
        });
        return;
      }
      const c = s.cloud;
      if (!c.connected) {
        openModalInternal(s, 'cloudConnect');
        return;
      }
      if (c.paused) {
        openModalInternal(s, 'cloudResume');
        return;
      }
      if (c.net !== 'ready' || (!c.remote && c.baseItems.length)) {
        openModalInternal(s, 'cloudIssue', {
          reason: c.net !== 'ready' ? c.net : 'error',
        });
        return;
      }
      const plan = cloudPlan(s);
      if (plan.conflicts.length) {
        c.conflict = true;
        openModalInternal(s, 'cloudConflict', cloudConflictDraft(plan.conflicts[0]));
        return;
      }
      runOperationInternal('Đang đồng bộ', 'Đối chiếu thư viện và hồ sơ thiết bị mẫu.', (st) =>
        cloudFinishInternal(st),
      );
    },
    [closeModalInternal, cloudFinishInternal, notifyInternal, openModalInternal, runBackendInternal, runOperationInternal],
  );

  const cloudRestoreInternal = useCallback(
    (s: AppState, id?: string) => {
      const devs = cloudDevices(s);
      const currentDevId = s.productionMode ? s.cloud.deviceUuid : 'current';
      const p =
        devs.find((d) => d.id === id && d.id !== currentDevId) ||
        devs.find((d) => d.id !== currentDevId);
      if (!p) {
        openModalInternal(s, 'cloudDevices');
        return;
      }
      openModalInternal(s, 'cloudRestore', {
        device: p.id,
        keys: [...new Set(p.records.map((r) => r.key))],
        agents: s.agents.filter((a) => canInstallAgent(s,a)).map((a) => a.n),
        agentMappings: {},
        projects: {},
        stage: 'choose',
      });
    },
    [openModalInternal],
  );

  const catalogLoads = useRef(new Map<string, Promise<MarketplaceSkill>>());
  const ensureCatalogContent = useCallback((p: MarketplaceSkill): Promise<MarketplaceSkill> => {
    const state = stateRef.current;
    if (!state.productionMode || p.contentLoaded !== false) return Promise.resolve(p);
    const workspace = state.backendMeta?.workspaceUuid;
    const root = state.library;
    const discovery=p.entryId?.startsWith('discovery:')===true;
    const session=discovery?state.mp.discoverySessionId:undefined;
    const id = `${workspace}:${root}:${session||''}:${p.key}:${p.commitSha}`;
    const running = catalogLoads.current.get(id);
    if (running) return running;
    const job = tauriBackend.marketplaceEntryDetail(p.key, p.commitSha || '',session).then(detail => {
      const loaded=applyMarketplaceDetail(stateRef.current,p,detail,{workspace,root,session});
      rerender();return loaded;
    }).finally(() => catalogLoads.current.delete(id));
    catalogLoads.current.set(id,job); return job;
  }, [rerender]);

  const mpDownloadInternal = useCallback(
    async (p: MarketplaceSkill, isUpdate = false) => {
      if (stateRef.current.productionMode && p.contentLoaded === false) {
        try { p = await ensureCatalogContent(p); }
        catch (error) { notifyInternal(stateRef.current, extractErrorMessage(error).message); rerender(); return; }
      }
      if (stateRef.current.productionMode) {
        const s = stateRef.current;
        const accepted = s.draft.key === p.key && s.draft.accepted === true;
        if (isUpdate && p.localSkillUuid) {
          void runBackendInternal(
            () => tauriBackend.marketplaceUpdateSkill(p.localSkillUuid!, p.commitSha || p.rev, mpLocal(s, p)?.packageHash || '', accepted),
            {
              onError: (err) => {
                if (err.code === 'REVIEW_REQUIRED') {
                  openModalInternal(stateRef.current, 'mpUpdate', { key: p.key, requiresReview: true });
                } else {
                  openModalInternal(stateRef.current, 'error', { title: err.title, message: err.message });
                }
              },
              progressTitle: 'Đang cập nhật Skill',
              progressMsg: 'Đang sao lưu bản cũ và tải bản mới từ GitHub.',
              onSuccess: (result) => {
                openModalInternal(stateRef.current, 'mpSaved', { key: p.key, snapshot: {...p,localSkillUuid: result.skill_uuid}, updated: true });
              },
            },
          );
          return;
        }
        const conflictAction =
          s.draft?.conflictAction === 'replace' || s.draft?.conflictAction === 'keep_separate'
            ? s.draft.conflictAction
            : null;
        void runBackendInternal(
          () =>
            tauriBackend.marketplaceDownload({
              repo: p.repo,
              path: p.path,
              commit_sha: p.commitSha || p.rev,
              files: p.files,
              license: p.license,
              requirements: p.req,
              accept_review_risk: accepted,
              conflict_action: conflictAction,
            }),
          {
            progressTitle: 'Đang tải Skill',
            progressMsg: 'Đang tải và xác minh toàn vẹn gói Skill từ GitHub.',
            onSuccess: (result) => {
              openModalInternal(stateRef.current, 'mpSaved', { key: p.key, snapshot: {...p,localSkillUuid: result.skill_uuid}, updated: false });
            },
            onError: (err) => {
              if (err.code === 'REVIEW_REQUIRED') {
                openModalInternal(stateRef.current, 'mpReview', { key: p.key, snapshot:p });
              } else if (err.code === 'DOWNLOAD_SLUG_CONFLICT') {
                openModalInternal(stateRef.current, 'mpDuplicate', { key: p.key, accepted, snapshot:p });
              } else {
                openModalInternal(stateRef.current, 'error', {
                  title: err.title,
                  message: err.message,
                });
              }
            },
          },
        );
        return;
      }
      runOperationInternal(
        isUpdate ? 'Đang cập nhật Skill' : 'Đang tải Skill',
        'Đang kiểm tra gói dữ liệu mẫu từ GitHub.',
        (s) => {
          if (p.risk === 'blocked') {
            openModalInternal(s, 'mpBlocked', { key: p.key });
            return;
          }
          const v = mpLocal(s, p);
          if (!v && scanExternalMP(s, p)) {
            openModalInternal(s, 'scanMP', { key: p.key });
            return;
          }
          if (mpTrash(s, p)) {
            openModalInternal(s, 'mpTrash', { key: p.key });
            return;
          }
          if (v && !isUpdate) {
            openModalInternal(s, 'mpSaved', { key: p.key });
            return;
          }
          if (isUpdate && v) {
            v.previousMD = v.md;
            v.md = p.md;
            v.source = {
              repo: p.repo,
              path: p.path,
              rev: p.rev,
              baseMD: p.md,
              key: p.key,
            };
            getRecords(s, v.id).forEach((r) => {
              if (r.status !== 'conflict') r.status = 'update';
            });
            syncInstallStatus(s);
          } else if (!v) {
            if (s.items.some((x) => norm(x.n) === norm(p.n))) {
              openModalInternal(s, 'mpDuplicate', { key: p.key });
              return;
            }
            mpAdd(s, p);
          }
          openModalInternal(s, 'mpSaved', { key: p.key, updated: isUpdate });
        },
      );
    },
    [ensureCatalogContent, openModalInternal, runBackendInternal, runOperationInternal],
  );

  const actionsRef = useRef<AppActions | null>(null);

  // Picker and drop share the same draft. Only the owning progress dialog may publish a preview.
  const inspectImport = useCallback(async (input: boolean | string[]) => {
    const start = stateRef.current;
    const origin = start.draft;
    const workspace = origin.workspaceUuid;
    if (start.modal !== 'import' || origin.stage !== 'source' || pendingActions.current.has(origin)) return;
    if (!workspace || workspace !== start.backendMeta?.workspaceUuid) {
      notifyInternal(start, 'Thư viện đã thay đổi. Vui lòng mở lại thao tác.');
      rerender();
      return;
    }
    pendingActions.current.add(origin);
    let owner = origin;
    try {
      const picked = typeof input === 'boolean' ? await tauriBackend.pickImportFiles(input) : input;
      if (!picked || stateRef.current.draft !== origin) return;
      const paths = Array.isArray(picked) ? picked : [picked];
      if (!paths.length) return;
      if (stateRef.current.backendMeta?.workspaceUuid !== workspace) {
        notifyInternal(stateRef.current, 'Thư viện đã thay đổi. Vui lòng mở lại thao tác.');
        rerender();
        return;
      }
      // A new inspect owns separate staging. Only migration needs the old locks released.
      if (pendingCancels.current.size) void retryCancels(workspace);
      openModalInternal(stateRef.current, 'progress', {
        title: 'Đang kiểm tra gói Skill',
        msg: 'Xác minh SKILL.md, giới hạn dung lượng và quét bí mật tĩnh.',
      });
      owner = stateRef.current.draft;
      rerender();
      const result = await tauriBackend.importInspect(paths, workspace);
      const current = stateRef.current;
      if (current.draft !== owner || current.modal !== 'progress' || current.backendMeta?.workspaceUuid !== workspace) {
        if (current.draft === owner) {
          closeModalInternal(current);
          notifyInternal(current, 'Thư viện đã thay đổi. Vui lòng mở lại thao tác.');
          rerender();
        }
        if (current.draft.stagingId !== result.staging_id) {
          await cancelPreview(result.staging_id, workspace).catch(() => {});
        }
        return;
      }
      openModalInternal(current, 'import', {
        ...origin, stage: 'preview', source: result.source_summary, stagingId: result.staging_id,
        candidates: result.candidates, choice: 0,
      });
      rerender();
    } catch (error) {
      if (stateRef.current.draft !== owner) return;
      openModalInternal(stateRef.current, 'error', extractErrorMessage(error));
      rerender();
    } finally {
      pendingActions.current.delete(origin);
    }
  }, [cancelPreview, retryCancels, closeModalInternal, notifyInternal, openModalInternal, rerender]);

  const actions: AppActions = {
    inspectImport,
    state: stateRef.current,
    update,
    refreshFromBackend: refreshFromBackendInternal,
    runBackend: runBackendInternal,
    nav: (p, g = 'Tất cả') => {
      navInternal(stateRef.current, p, g);
      rerender();
    },
    guard: (fn) => {
      const s = stateRef.current;
      if (isEditorDirty(s)) {
        pendingRef.current = fn;
        openModalInternal(s, 'discard');
        rerender();
      } else {
        fn();
      }
    },
    confirmDiscard: () => {
      const fn = pendingRef.current;
      pendingRef.current = null;
      const editor = stateRef.current.editor;
      if (stateRef.current.productionMode && editor?.skillUuid) void tauriBackend.editorDiscardDraft(editor.skillUuid);
      stateRef.current.editor = null;
      closeModalInternal(stateRef.current);
      if (fn) fn();
      rerender();
    },
    openModal: (type, d = {}) => {
      openModalInternal(stateRef.current, type, d);
      if (stateRef.current.productionMode && (type === 'scanDetail' || type === 'scanCompare') && d.key) {
        const origin = stateRef.current.draft;
        const workspace = stateRef.current.backendMeta?.workspaceUuid;
        const run = stateRef.current.backendMeta?.lastScanRunUuid || '';
        void tauriBackend.scanObservationDetail(run, String(d.key)).then(detail => {
          if (stateRef.current.draft !== origin || stateRef.current.backendMeta?.workspaceUuid !== workspace || stateRef.current.backendMeta?.lastScanRunUuid !== run) return;
          const item = stateRef.current.scan.observed.find(o => o.key === d.key);
          if (item) Object.assign(item, {md:detail.skill_md,files:detail.files,contentReadable:detail.content_readable,contentBlockReason:detail.content_block_reason,contentLoaded:true});
          rerender();
        }).catch(error => { if (stateRef.current.draft === origin) { notifyInternal(stateRef.current,extractErrorMessage(error).message); rerender(); } });
      }
      rerender();
    },
    closeModal: () => {
      const s = stateRef.current;
      if (s.modal === 'cloudConnect') loginToken.current++;
      if (s.productionMode && s.modal === 'progress') {
        const draft = s.draft;
        if (draft.cancelling || !draft.opId) return;
        draft.cancelling = true;
        rerender();
        void tauriBackend.operationCancel(draft.opId).catch(error => {
          if (stateRef.current.draft !== draft) return;
          draft.cancelling = false;
          notifyInternal(stateRef.current, extractErrorMessage(error).message);
          rerender();
        });
        return;
      }
      closeModalInternal(stateRef.current);
      rerender();
    },
    notify: (msg) => {
      notifyInternal(stateRef.current, msg);
      rerender();
    },
    openDetail: (id) => {
      openDetailInternal(stateRef.current, id);
      rerender();
    },
    install: (ids, mode = 'install') => {
      openModalInternal(stateRef.current, 'install', {
        ids,
        mode,
        targets: [],
        scope: 'Global',
        project: '',
        stage: 'choose',
      });
      rerender();
    },
    exportSkills: (ids) => {
      openModalInternal(stateRef.current, 'export', {
        ids,
        format: 'ZIP',
        location: '~/Downloads/',
      });
      rerender();
    },
    showResult: (title, msg, lines = []) => {
      showResultInternal(stateRef.current, title, msg, lines);
      rerender();
    },
    runOperation: runOperationInternal,
    applyInstall: (ids, targets, scope, project, replace = false) => {
      const sNow = stateRef.current;
      if (sNow.productionMode) {
        const meta = sNow.backendMeta;
        const skillUuids = ids
          .map((id) => meta?.skillUuidById[id])
          .filter((u): u is string => Boolean(u));
        const targetSpecs = targets
          .map((name) => meta?.agentUuidByName[name])
          .filter((u): u is string => Boolean(u))
          .map((agent_uuid) => ({
            agent_uuid,
            scope,
            project_path: scope === 'Project' ? project : null,
          }));
        const planId = sNow.draft.livePlan?.plan_id;
        const replacements = sNow.inst.filter(r =>
          (ids.includes(r.id) || (r.ownership === 'unmanaged' && r.physical === sNow.draft.targetPath)) &&
          targets.includes(r.agent) && r.scope === scope &&
          (scope !== 'Project' || r.project.replace(/\/+$/, '') === project.replace(/\/+$/, '')) && r.physicalKey);
        if (replace && (replacements.length !== 1 || skillUuids.length !== 1)) {
          notifyInternal(sNow, 'Vui lòng chọn đúng một vị trí cần thay thế.');
          rerender();
          return;
        }
        const opId = replace ? undefined : crypto.randomUUID();
        void runBackendInternal(
          () => replace ? tauriBackend.updateConflictApply({ targets: replacements.map(r => ({
            physical_key: r.physicalKey!, skill_uuid: skillUuids[0], confirm_unmanaged_overwrite: Boolean(sNow.draft.confirmUnmanaged),
          })) }) : tauriBackend.installApply({
              plan_id: planId,
              skill_uuids: skillUuids,
              targets: targetSpecs,
            }, opId),
          {
            opId,
            progressTitle: 'Đang cài đặt Skill',
            progressMsg: 'Xác minh đĩa trực tiếp và cài đặt nguyên tử (không ghi đè).',
            onSuccess: (summary) => {
              stateRef.current.selected = [];
              showResultInternal(
                stateRef.current,
                summary.title,
                summary.message,
                summary.lines.length
                  ? summary.lines
                  : summary.rows.map((r) => `${r.label} · ${r.agent} · ${r.reason}`),
              );
            },
          },
        );
        return;
      }
      const resolvedProject = scope === 'Project' ? cloudPath(project) || '' : '';
      runOperationInternal(
        'Đang cài đặt Skill',
        'Kiểm tra lại vị trí đích và toàn vẹn dữ liệu mẫu.',
        (s) => {
          const rows = scanPlan(s, ids, targets, scope, resolvedProject);
          const lines: string[] = [];
          let ok = 0;
          let linked = 0;
          for (const r of rows) {
            let reason = r.reason;
            if (replace) {
              const v = getSkill(s, r.id);
              const rs = scanOccupants(s, r.path);
              const hit = scanAt(s, v, r.agent, r.scope, r.project);
              if (v && canSafelyReplaceInstall(s, v, rs, hit, r.path)) {
                s.scan.installBackups ??= [];
                s.scan.installBackups.push({
                  path: r.path,
                  records: clone(rs),
                  observed: hit ? clone(hit.o) : null,
                });
                scanRememberInstall(s, v, r.agent, r.scope, r.project);
                reason = 'Đã thay bản mẫu (lưu hồ sơ sao lưu)';
              } else {
                reason = 'Không thể thay thế an toàn — cần xem lại';
              }
            } else if ([SCAN_READY, SCAN_SHARED, SCAN_SAME].includes(reason)) {
              reason = scanCommitInstall(s, r);
            }
            if (reason.startsWith('Đã cài') || reason.startsWith('Đã thay')) ok++;
            else if (reason.startsWith('Đã liên kết')) linked++;
            lines.push((r.v?.n || 'Skill') + ' · ' + r.agent + ' · ' + reason);
          }
          syncInstallStatus(s);
          s.selected = [];
          showResultInternal(
            s,
            'Kết quả cài đặt',
            'Đã kiểm tra và xử lý các vị trí trong bản mô phỏng.',
            [
              ok +
                ' vị trí cài / cập nhật · ' +
                linked +
                ' liên kết · ' +
                (rows.length - ok - linked) +
                ' bỏ qua / cần xử lý',
              'Không ghi vào máy tính.',
              ...lines,
            ],
          );
        },
      );
    },
    mpOpen: (p) => {
      const s = stateRef.current;
      s.mp.selected = p.key;
      void ensureCatalogContent(p).catch(error => { if (stateRef.current.mp.selected === p.key) { notifyInternal(stateRef.current, extractErrorMessage(error).message); rerender(); } });
      s.mp.section = 'info';
      s.mp.file = '';
      s.toast = '';
      rerender();
    },
    mpClose: () => {
      const s = stateRef.current;
      for(const entry of s.mp.discovery||[]){entry.md='';entry.files=[];entry.contentLoaded=false;}
      s.mp.selected = null;
      s.mp.file = '';
      rerender();
    },
    mpOpenLocal: (p) => {
      const s = stateRef.current;
      const v = mpLocal(s, p);
      if (v) {
        navInternal(s, 'library');
        openDetailInternal(s, v.id);
        rerender();
      }
    },
    mpAction: (p) => {
      const s = stateRef.current;
      const status = mpStatus(s, p);
      if (status === 'Có trên máy') {
        const local = p.localSkillUuid && s.items.find(v => v.uuid === p.localSkillUuid);
        if (local) {
          navInternal(s,'library');
          openDetailInternal(s,local.id);
        } else openModalInternal(s, 'scanMP', { key: p.key });
        rerender();
        return;
      }
      if (status === 'Đã tải') {
        const v = mpLocal(s, p);
        if (v) {
          navInternal(s, 'library');
          openDetailInternal(s, v.id);
          rerender();
        }
        return;
      }
      if (status === 'Trong thùng rác') {
        openModalInternal(s, 'mpTrash', { key: p.key });
        rerender();
        return;
      }
      if (!s.productionMode && s.mp.connection !== 'ready') {
        openModalInternal(s, 'mpNetwork', { key: p.key, reason: s.mp.connection });
        rerender();
        return;
      }
      if (p.risk === 'blocked') {
        openModalInternal(s, 'mpBlocked', { key: p.key });
        rerender();
        return;
      }
      if (status === 'Có cập nhật') {
        openModalInternal(s, 'mpUpdate', { key: p.key });
        rerender();
        return;
      }
      if (p.risk === 'review' || ['Chưa đối chiếu', 'Unspecified', 'NOASSERTION', ''].includes(p.license)) {
        openModalInternal(s, 'mpReview', { key: p.key, accepted: false });
        rerender();
        return;
      }
      mpDownloadInternal(p);
    },
    mpDownload: mpDownloadInternal,
    mpRefresh: () => {
      const s = stateRef.current;
      if (s.productionMode) {
        const workspace = s.backendMeta?.workspaceUuid;
        const root = s.library;
        void refreshMarketplaceCatalog(stateRef, () => refreshFromBackendInternal(true,["catalog"]),
          () => { catalogRevision.current++; }, rerender, true).then(result => {
          if (result === 'updated' && stateRef.current.backendMeta?.workspaceUuid === workspace && stateRef.current.library === root) {
            notifyInternal(stateRef.current, 'Đã kiểm tra danh mục Marketplace từ GitHub.');
            rerender();
          }
        });
        return;
      }
      if (s.mp.connection !== 'ready') {
        openModalInternal(s, 'mpNetwork', { reason: s.mp.connection });
        rerender();
        return;
      }
      runOperationInternal(
        'Đang làm mới danh mục',
        'Đối chiếu các repository mẫu. Không tải toàn bộ kho.',
        (st) => {
          st.mp.refreshed = true;
          closeModalInternal(st);
          notifyInternal(st, 'Đã làm mới danh mục mẫu. Không kết nối GitHub.');
        },
      );
    },
    mpEnsureCatalog: () => {
      void refreshMarketplaceCatalog(stateRef, () => refreshFromBackendInternal(true,["catalog"]),
        () => { catalogRevision.current++; }, rerender);
    },
    mpFilter: () => {
      const s = stateRef.current;
      openModalInternal(s, 'mpFilter', {
        category: s.mp.category,
        status: s.mp.status,
        sort: s.mp.sort,
      });
      rerender();
    },
    mpResetFilter: () => {
      const s = stateRef.current;
      Object.assign(s.mp, {
        category: 'Tất cả',
        status: 'Tất cả',
        sort: 'Mặc định',
        limit: 20,
        selected: null,
        file: '',
      });
      rerender();
    },
    cloudConnect: (createNew) => {
      if (signingIn.current) return;
      const token = ++loginToken.current;
      const s = stateRef.current;
      if (s.productionMode) {
        void (async () => {
          const workspace = s.backendMeta?.workspaceUuid;
          try {
            signingIn.current = true;
            s.draft.connecting = true;
            rerender();
            const folder = await tauriBackend.pickDirectory(createNew ? 'Chọn thư mục cha trong iCloud Drive' : 'Chọn kho Skillhub trong iCloud Drive');
            if (!folder || Array.isArray(folder) || token !== loginToken.current) return;
            if (stateRef.current.backendMeta?.workspaceUuid !== workspace) throw new Error('Thư viện đã thay đổi; hãy chọn thư mục lại.');
            await (createNew ? tauriBackend.syncFolderCreate(folder) : tauriBackend.syncFolderConnect(folder));
            if (token !== loginToken.current) return;
            await refreshFromBackendInternal(true);
            openModalInternal(stateRef.current, 'cloudFirst', { existing: !createNew });
            rerender();
          } catch (error) {
            if (token === loginToken.current) {
              openModalInternal(stateRef.current, 'cloudAuthError', { message: extractErrorMessage(error).message });
              rerender();
            }
          } finally {
            signingIn.current = false;
            if (stateRef.current.draft) stateRef.current.draft.connecting = false;
            rerender();
          }
        })();
        return;
      }
      s.cloud.connected = true;
      const existing = !createNew;
      if (!s.cloud.known) {
        s.cloud.remote = existing ? createCloudFixture(s) : null;
        s.cloud.known = true;
      }
      openModalInternal(s, 'cloudFirst', { existing: Boolean(s.cloud.remote) });
      rerender();
    },
    cloudFinish: (first = false, existing = false) => {
      cloudFinishInternal(stateRef.current, first, existing);
      rerender();
    },
    cloudRun: () => {
      cloudRunInternal(stateRef.current);
      rerender();
    },
    cloudResolve: (d) => {
      const s = stateRef.current;
      if (s.productionMode) {
        const mappedChoice =
          d.choice === 'remote' ? 'keep_remote' : d.choice === 'keep' ? 'keep_both' : 'keep_local';
        const choices = [...(d.reviewedChoices ?? []), {
          conflict_id: String(d.key),
          signature: String(d.signature || ''),
          choice: mappedChoice,
        }];
        void runBackendInternal(
          () => tauriBackend.syncResolveConflict(choices, d.setupMode),
          {
            progressTitle: 'Đang xác minh phiên bản',
            progressMsg: 'Đối chiếu dữ liệu thư viện và thư mục iCloud.',
            onSuccess: (result) => {
              const st = stateRef.current;
              const cf = result.conflicts[0];
              if (result.status === 'conflicts' && cf) {
                openModalInternal(st, 'cloudConflict', {
                  key: cf.conflict_id, signature: cf.signature, name: cf.display_name,
                  cloudPair: cf.cloud_pair, localDeleted: cf.local_deleted, remoteDeleted: cf.remote_deleted,
                  localLines: cf.local_lines, remoteLines: cf.remote_lines, choice: 'keep',
                  reviewedChoices: choices, setupMode: d.setupMode, total: cf.total_conflicts,
                });
              } else if (result.status === 'synced') {
                st.cloud.conflict = false;
                if (d.setupMode) openModalInternal(st, 'cloudFirstResult', {existing: true});
                else {
                  closeModalInternal(st);
                  notifyInternal(st, result.message);
                }
              } else {
                closeModalInternal(st);
                notifyInternal(st, result.message);
              }
            },
            onError: (err) => {
              closeModalInternal(stateRef.current);
              notifyInternal(stateRef.current, err.message);
            },
          },
        );
        return;
      }
      const c = s.cloud;
      const { first, existing } = d;
      const plan = cloudPlan(s);
      const row = plan.conflicts.find((x) => x.key === d.key);
      if (!row || row.signature !== d.signature) {
        s.draft.err = 'Dữ liệu đã thay đổi. Vui lòng xem lại phiên bản mới.';
        if (plan.conflicts.length) {
          Object.assign(s.draft, cloudConflictDraft(plan.conflicts[0], true));
          rerender();
          return;
        }
        cloudFinishInternal(s, first, existing);
        rerender();
        return;
      }
      c.decisions.push({ signature: row.signature!, choice: d.choice });
      const next = cloudPlan(s).conflicts[0];
      if (next) {
        openModalInternal(s, 'cloudConflict', {
          ...cloudConflictDraft(next),
          first,
          existing,
        });
        rerender();
        return;
      }
      runOperationInternal('Đang đồng bộ', 'Áp dụng các lựa chọn và giữ bản sao mẫu.', (st) =>
        cloudFinishInternal(st, first, existing),
      );
    },
    cloudRestore: (id) => {
      cloudRestoreInternal(stateRef.current, id);
      rerender();
    },
    cloudApply: (d) => {
      const s = stateRef.current;
      if (s.productionMode) {
        const opId = crypto.randomUUID();
        void runBackendInternal(
          () => tauriBackend.cloudRestoreApply(buildCloudRestoreRequest(s, d), opId, d.livePlan?.plan_id),
          {
            opId,
            progressTitle: 'Đang cài đặt lại từ hồ sơ thiết bị',
            progressMsg: 'Kiểm tra đĩa trực tiếp và cài đặt nguyên tử lên AI Agents.',
            onSuccess: (summary) => {
              openModalInternal(stateRef.current, 'cloudRestoreResult', {
                ok: summary.ok_count,
                linked: summary.linked_count,
                skipped: summary.skipped_count + summary.error_count,
                rows: summary.rows.map((r) => ({
                  name: r.label,
                  agent: r.agent,
                  project: r.target_path,
                  reason: r.reason,
                })),
              });
            },
          },
        );
        return;
      }
      if (cloudProjectErrors(s, d).length) return;
      const snapshotDraft = clone(d);
      runOperationInternal(
        'Đang cài đặt lại',
        'Kiểm tra lại vị trí đích và sao chép gói Skill mẫu.',
        (st) => {
          const rows = cloudRows(st, snapshotDraft);
          let ok = 0;
          let linked = 0;
          for (const r of rows) {
            if (![SCAN_READY, SCAN_SHARED, SCAN_SAME].includes(r.reason)) continue;
            r.reason = scanCommitInstall(st, r);
            if (r.reason === 'Đã cài mẫu') ok++;
            else if (r.reason === 'Đã liên kết vị trí dùng chung') linked++;
            else continue;
            if (r.scope === 'Project') {
              cloudProjectIdentity(st, r.project, r.projectName);
            }
          }
          syncInstallStatus(st);
          openModalInternal(st, 'cloudRestoreResult', {
            ok,
            linked,
            skipped: rows.length - ok - linked,
            rows: rows.map((r) => ({
              name: r.name,
              agent: r.agent,
              project: r.project,
              reason: r.reason,
            })),
          });
        },
      );
    },
    scanOpen: () => {
      scanOpenInternal(stateRef.current);
      rerender();
    },
    scanStart: scanStartInternal,
    replaceState: (next, resetTokens = true, sync = false) => {
      if (resetTokens) {
        opTokenRef.current++;
        pendingRef.current = null;
        lastModalRef.current = null;
      }
      stateRef.current = next;
      if (sync) {
        flushSync(() => {
          setVersion((v) => v + 1);
        });
      } else {
        rerender();
      }
    },
    getRawState: () => stateRef.current,
  };

  actionsRef.current = actions;

  // Boot effect (runs once) + Tauri Production bootstrap & live events + cleanup timers on unmount
  useEffect(() => {
    if (onBoot && actionsRef.current) {
      onBoot(actionsRef.current);
    }

    let cancelled = false;
    let unlisteners: Array<() => void> = [];

    if (isTauriProductionMode()) {
      void (async () => {
        try {
          const id=++readSequence.current;const revision=catalogRevision.current;
          const envelope=await tauriBackend.appReadState([],id);const dto=envelope.data as AppBootstrapDto;
          if (cancelled || envelope.request_id!==id || id!==readSequence.current) return;
          if(revision!==catalogRevision.current){await refreshFromBackendInternal();return;}
          qaNativeStartup(envelope.startup_elapsed_ms);
          backendSnapshot.current=dto;
          stateRef.current = bootstrapDtoToAppState(dto, stateRef.current);
          // Crash-safe editor draft recovery banner/restore (§22.1)
          const pending = stateRef.current.backendMeta?.pendingDraft;
          if (pending && pending.dirty) {
            const skillId = stateRef.current.backendMeta?.idBySkillUuid[pending.skillUuid];
            if (skillId !== undefined) {
              stateRef.current.detail = skillId;
              stateRef.current.editor = {
                id: skillId,
                mode: 'edit',
                text: pending.draftText, baseHash: pending.baseHash, skillUuid: pending.skillUuid,
              };
              notifyInternal(
                stateRef.current,
                'Đã khôi phục bản nháp SKILL.md chưa lưu từ phiên trước.',
              );
            }
          }
          rerender();

          const { getCurrentWebview } = await import('@tauri-apps/api/webview');
          const stopDrop = await getCurrentWebview().onDragDropEvent(event => {
            const st = stateRef.current;
            if (cancelled || event.payload.type !== 'drop' || st.modal !== 'import' || st.draft.stage !== 'source') return;
            void inspectImport(event.payload.paths);
          });
          if (cancelled) {stopDrop(); return;}
          unlisteners = await tauriBackend.subscribeEvents({
            onLibraryChanged: () => {
              if (cancelled) return;
              catalogRevision.current++;
              if (writesInFlight.current && !refreshInFlightRef.current) deferredRefresh.current = true;
              else void refreshFromBackendInternal();
            },
            onSyncChanged: (account) => {
              if (cancelled) return;
              catalogRevision.current++;
              if (account.connected && account.store_uuid === stateRef.current.cloud.storeUuid &&
                  account.pending_conflict && !stateRef.current.cloud.conflict) {
                notifyInternal(stateRef.current, 'Có xung đột cần xử lý. Mở Đồng bộ ngay để đối chiếu.');
              }
              if (writesInFlight.current && !refreshInFlightRef.current) deferredRefresh.current = true;
              else void refreshFromBackendInternal();
            },
            onExternalChanges: (ev) => {
              if (cancelled) return;
              const st = stateRef.current;
              const additions = ev.changed_paths.map((p) => ({
                name: p.split('/').pop() || p,
                path: p,
                reason: ev.overflow
                  ? 'Nhiều thay đổi ngoài ứng dụng — cần quét lại'
                  : 'Thay đổi tệp bên ngoài ứng dụng',
              }));
              st.scan.changes = [...additions, ...st.scan.changes].slice(0, 50);
              notifyInternal(
                st,
                'Phát hiện thay đổi Skill bên ngoài ứng dụng. Mở AI Agents -> Quét để cập nhật.',
              );
              rerender();
            },
          });
          unlisteners.push(stopDrop);
          if (cancelled) unlisteners.forEach(stop => stop());
        } catch (err) {
          if (cancelled) return;
          const info = extractErrorMessage(err);
          openModalInternal(stateRef.current, 'error', {
            title: info.title,
            message: info.message,
          });
          rerender();
        }
      })();
    }

    return () => {
      cancelled = true;
      detachCatalogRefresh(stateRef);
      unlisteners.forEach((fn) => fn());
      opTokenRef.current++;
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
        toastTimerRef.current = null;
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Focus transition when modal opens/closes
  const currentModal = stateRef.current.modal;
  const currentStage = stateRef.current.draft.stage;
  useEffect(() => {
    const changed = lastModalRef.current !== currentModal;
    lastModalRef.current = currentModal;
    if (!changed && !currentModal) return;
    const root = document.getElementById('app');
    if (!root) return;

    const findFocus = (k: string | null) =>
      k
        ? ([...root.querySelectorAll<HTMLElement>('[data-focus]')].find(
            (e) =>
              e.dataset.focus === k &&
              !(e as HTMLButtonElement).disabled &&
              e.getClientRects().length > 0,
          ) ?? null)
        : null;

    const target = currentModal
      ? root.querySelector<HTMLElement>(
          '.dialog input:not([type=hidden]):not(.fileinput):not(:disabled), .dialog select, .dialog textarea',
        ) || root.querySelector<HTMLElement>('.dialoghead button') || root.querySelector<HTMLElement>('.dialog')
      : findFocus(priorFocusRef.current) ||
        root.querySelector<HTMLElement>('#field-mpsearch, #field-search');

    if (target && !target.closest('[inert]')) {
      target.focus({ preventScroll: true });
    }
  }, [currentModal, currentStage]);

  // Global keyboard shortcuts (Tab trap, Escape cascade, Cmd/Ctrl+K)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const s = stateRef.current;
      const root = document.getElementById('app');
      if (!root) return;

      if (e.key === 'Tab' && s.modal) {
        const focusables = [
          ...root.querySelectorAll<HTMLElement>(
            '.dialog button:not(:disabled), .dialog input:not(:disabled):not(.fileinput), .dialog select, .dialog textarea, .dialog [tabindex="0"]',
          ),
        ].filter((x) => x.getClientRects().length > 0);
        if (!focusables.length) { e.preventDefault(); return; }
        if (!focusables.includes(document.activeElement as HTMLElement) ||
          ((e.shiftKey && document.activeElement === focusables[0]) ||
            (!e.shiftKey && document.activeElement === focusables.at(-1)))
        ) {
          e.preventDefault();
          focusables[e.shiftKey ? focusables.length - 1 : 0].focus();
        }
      }

      if (e.key === 'Escape') {
        e.preventDefault();
        if (s.modal) {
          if (s.productionMode && s.modal === 'progress') {
            actionsRef.current?.closeModal();
            return;
          }
          closeModalInternal(s);
          rerender();
        } else if (s.editor) {
          actionsRef.current?.guard(() => {
            s.editor = null;
            rerender();
          });
        } else if (s.page === 'marketplace' && s.mp.selected) {
          s.mp.selected = null;
          s.mp.file = '';
          rerender();
        } else if (s.detail) {
          s.detail = null;
          rerender();
        } else if (s.expanded) {
          s.expanded = false;
          rerender();
        } else {
          s.selected = [];
          rerender();
        }
      }

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        if (s.modal) return;
        if (s.page === 'marketplace') {
          s.mp.selected = null;
          s.mp.file = '';
          rerender();
          queueMicrotask(() => document.getElementById('field-mpsearch')?.focus());
          return;
        }
        if (isEditorDirty(s)) {
          actionsRef.current?.guard(() => {
            navInternal(s, 'library');
            rerender();
            queueMicrotask(() => document.getElementById('field-search')?.focus());
          });
        } else {
          navInternal(s, 'library');
          rerender();
          queueMicrotask(() => document.getElementById('field-search')?.focus());
        }
      }
    };

    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [closeModalInternal, navInternal, rerender]);

  return <AppContext.Provider value={actions}>{children}</AppContext.Provider>;
};

export function useApp(): AppActions {
  const ctx = useContext(AppContext);
  if (!ctx) throw new Error('useApp must be used inside AppProvider');
  return ctx;
}
