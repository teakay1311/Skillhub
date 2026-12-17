import type { AppState, ModalDraft, ModalType, PageId } from '../types/models';
import {
  createCloudFixture,
  createInitialAppState,
  DEFAULT_AGENTS,
  INITIAL_SKILLS,
  MP_REPOS,
} from '../data/fixtures';
import { clone } from '../services/validation';
import { getSkill } from '../services/mock/libraryService';
import { mpAdd, mpGet, mpLocal } from '../services/mock/marketplaceService';
import {
  cloudCommit,
  cloudConflictDraft,
  cloudDevices,
  cloudMerge,
  cloudPlan,
  cloudProjectErrors,
  cloudSave,
} from '../services/mock/cloudService';
import {
  scanImport,
  scanLatest,
  scanLoad,
  scanReconcile,
  scanSlug,
  scanState,
} from '../services/mock/scanService';

export type ScenarioBuilder = (s: AppState) => void;

function navTo(s: AppState, page: PageId, group = 'Tất cả') {
  Object.assign(s, {
    page,
    group,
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
}

function setModal(s: AppState, type: ModalType, d: ModalDraft = {}) {
  s.modal = type;
  s.draft = { ...d };
  s.toast = '';
  if (type === 'filter') Object.assign(s.draft, { filter: s.filter, sort: s.sort });
}

function openDetailState(s: AppState, id: number) {
  s.detail = id;
  s.editor = null;
  s.modal = null;
  s.toast = '';
}

function installState(s: AppState, ids: number[], mode: 'install' | 'manage' = 'install') {
  setModal(s, 'install', {
    ids,
    mode,
    targets: [],
    scope: 'Global',
    project: '',
    stage: 'choose',
  });
}

function exportState(s: AppState, ids: number[]) {
  setModal(s, 'export', { ids, format: 'ZIP', location: '~/Downloads/' });
}

function mpOpenState(s: AppState, key: string) {
  s.mp.selected = key;
  s.mp.section = 'info';
  s.mp.file = '';
  s.toast = '';
}

function mpScene(s: AppState, fn: () => void = () => {}) {
  navTo(s, 'marketplace');
  fn();
}

function cloudConnectState(s: AppState, existing: boolean) {
  s.cloud.connected = true;
  if (!s.cloud.known) {
    s.cloud.remote = existing ? createCloudFixture(s) : null;
    s.cloud.known = true;
  }
  setModal(s, 'cloudFirst', { existing: Boolean(s.cloud.remote) });
}

function cloudScene(s: AppState, fn: () => void = () => {}) {
  navTo(s, 'settings');
  s.cloud.connected = true;
  s.cloud.known = true;
  s.inst = [];
  s.cloud.remote = createCloudFixture(s);
  cloudMerge(s);
  cloudSave(s);
  fn();
}

function cloudRestoreState(s: AppState, id?: string) {
  const devs = cloudDevices(s);
  const p =
    devs.find((d) => d.id === id && d.id !== 'current') ||
    devs.find((d) => d.id !== 'current');
  if (!p) {
    setModal(s, 'cloudDevices');
    return;
  }
  setModal(s, 'cloudRestore', {
    device: p.id,
    keys: [...new Set(p.records.map((r) => r.key))],
    agents: s.agents.filter((a) => a.found).map((a) => a.n),
    projects: {},
    stage: 'choose',
  });
}

function cloudMultiProject(s: AppState) {
  const d = cloudDevices(s).find((x) => x.id === 'mac');
  const projRec = d?.records.find((r) => r.scope === 'Project');
  if (d && projRec) {
    d.records.push({ ...projRec, project: 'Ứng dụng Desktop', projectId: 'desktop' });
  }
}

function cloudConflictFixture(s: AppState) {
  s.cloud.conflict = true;
  const v = s.cloud.remote?.items.find((x) => x.n === 'Prompt Engineer');
  const l = s.items.find((x) => x.cloudKey === v?.cloudKey);
  if (v) v.md += '\n\n## Cập nhật từ thiết bị khác\n- Kiểm tra định dạng đầu ra.';
  if (l) l.md += '\n\n## Chỉnh sửa trên máy này';
}

function scanOpenState(s: AppState) {
  setModal(s, 'scanResults', {
    q: '',
    filter: 'Tất cả',
    selected: scanLatest(s)
      .filter((o) => scanState(s, o) === 'new')
      .map((o) => o.key),
  });
}

function scanScene(s: AppState, fn: () => void = () => {}, mode = 'normal') {
  navTo(s, 'agents');
  scanLoad(s, mode);
  fn();
}

export const SCENARIOS: Record<string, ScenarioBuilder> = {
  // === CORE (63) ===
  library: () => {},
  'prompt-ai': (s) => {
    s.group = 'Prompt AI';
  },
  'sidebar-collapsed': (s) => {
    s.collapsed = true;
  },
  'search-results': (s) => {
    s.q = 'prompt';
  },
  'empty-search': (s) => {
    s.q = 'không tồn tại';
  },
  'multi-select': (s) => {
    s.selected = [1, 3, 4];
  },
  filter: (s) => setModal(s, 'filter'),
  detail: (s) => openDetailState(s, 3),
  'skill-menu': (s) => setModal(s, 'skillMenu', { ids: [3] }),
  metadata: (s) => {
    const v = getSkill(s, 3)!;
    setModal(s, 'metadata', { id: 3, name: v.n, description: v.d, group: v.g });
  },
  markdown: (s) => {
    openDetailState(s, 3);
    s.editor = { id: 3, mode: 'view', text: getSkill(s, 3)!.md };
  },
  editor: (s) => {
    openDetailState(s, 3);
    s.editor = { id: 3, mode: 'edit', text: getSkill(s, 3)!.md };
  },
  'discard-edit': (s) => {
    openDetailState(s, 3);
    s.editor = { id: 3, mode: 'edit', text: getSkill(s, 3)!.md + '\nedit' };
    setModal(s, 'discard');
  },
  'import-source': (s) =>
    setModal(s, 'import', { stage: 'source', group: 'Chưa phân nhóm' }),
  'import-preview': (s) =>
    setModal(s, 'import', {
      stage: 'preview',
      source: 'skills.zip',
      group: 'Chưa phân nhóm',
    }),
  'import-conflict': (s) =>
    setModal(s, 'import', {
      stage: 'conflict',
      source: 'skills.zip',
      group: 'Chưa phân nhóm',
    }),
  'import-result': (s) =>
    setModal(s, 'result', {
      title: 'Kết quả nhập',
      msg: 'Đã nhập Skill mẫu.',
      lines: [
        '1 Skill đã nhập',
        '1 Skill trùng đã bỏ qua',
        '1 Skill không hợp lệ đã bỏ qua',
      ],
    }),
  'export-single': (s) => exportState(s, [3]),
  'export-bulk': (s) => exportState(s, [1, 3, 4]),
  'install-single': (s) => installState(s, [3]),
  'install-bulk': (s) => installState(s, [1, 3, 4]),
  'install-project': (s) =>
    setModal(s, 'install', {
      ids: [3],
      mode: 'install',
      targets: ['Codex'],
      scope: 'Project',
      project: '/Users/kien/Projects/demo',
      stage: 'choose',
    }),
  'install-review': (s) =>
    setModal(s, 'install', {
      ids: [1, 3],
      mode: 'install',
      targets: ['Codex'],
      scope: 'Global',
      stage: 'review',
    }),
  'install-result': (s) =>
    setModal(s, 'result', {
      title: 'Kết quả cài đặt',
      msg: 'Đã áp dụng thay đổi trong bản mô phỏng.',
      lines: ['2 Skill · 1 Agent', 'Phạm vi: Global', 'Không ghi vào máy tính.'],
    }),
  'update-conflict': (s) =>
    setModal(s, 'conflict', { ids: [5], target: 'Codex', mode: 'update' }),
  uninstall: (s) => setModal(s, 'uninstall', { ids: [3], target: 'Codex' }),
  'delete-skill': (s) => setModal(s, 'delete', { ids: [3] }),
  'add-group': (s) => setModal(s, 'group', { mode: 'add', name: '' }),
  'edit-group': (s) =>
    setModal(s, 'group', { mode: 'edit', old: 'Prompt AI', name: 'Prompt AI' }),
  'delete-group': (s) => setModal(s, 'groupDelete', { old: 'Prompt AI' }),
  'bulk-menu': (s) => setModal(s, 'bulk', { ids: [1, 3] }),
  'move-group': (s) => setModal(s, 'move', { ids: [1, 3], group: 'Chưa phân nhóm' }),
  agents: (s) => navTo(s, 'agents'),
  'agent-detail': (s) => {
    navTo(s, 'agents');
    s.agent = 'Codex';
  },
  'agent-config': (s) => {
    navTo(s, 'agents');
    setModal(s, 'agentEdit', {
      old: 'Codex',
      name: 'Codex',
      path: DEFAULT_AGENTS[1].path,
    });
  },
  'agent-custom': (s) => {
    navTo(s, 'agents');
    setModal(s, 'agentEdit', { name: '', path: '', custom: true });
  },
  scan: (s) => {
    navTo(s, 'agents');
    setModal(s, 'scan', { stage: 'choose' });
  },
  'scan-result': (s) => {
    navTo(s, 'agents');
    setModal(s, 'result', {
      title: 'Kết quả quét',
      msg: 'Đã mô phỏng quét các Agent.',
      lines: ['3 Agent nhận diện', '1 Agent cần cấu hình'],
    });
  },
  settings: (s) => navTo(s, 'settings'),
  storage: (s) => {
    navTo(s, 'settings');
    setModal(s, 'storage', { path: s.library });
  },
  language: (s) => {
    navTo(s, 'settings');
    setModal(s, 'language', { value: s.lang });
  },
  backup: (s) => {
    navTo(s, 'settings');
    setModal(s, 'backup', { location: '~/Downloads/' });
  },
  restore: (s) => {
    navTo(s, 'settings');
    setModal(s, 'restore', { stage: 'source', file: '' });
  },
  'restore-review': (s) => {
    navTo(s, 'settings');
    setModal(s, 'restore', { stage: 'review', file: 'skill-manager-backup.zip' });
  },
  trash: (s) => {
    navTo(s, 'settings');
    s.trash = [getSkill(s, 6)!];
    s.items = s.items.filter((v) => v.id !== 6);
    setModal(s, 'trash');
  },
  'purge-trash': (s) => {
    navTo(s, 'settings');
    s.trash = [getSkill(s, 6)!];
    s.items = s.items.filter((v) => v.id !== 6);
    setModal(s, 'purge', { id: 6 });
  },
  logs: (s) => {
    navTo(s, 'settings');
    s.logs = [
      { title: 'Cài đặt Skill', msg: 'Đã áp dụng thay đổi mẫu.' },
      { title: 'Quét Agent', msg: 'Gemini CLI cần cấu hình.' },
    ];
    setModal(s, 'logs');
  },
  'error-state': (s) =>
    setModal(s, 'error', {
      title: 'Không thể cài đặt',
      message: 'Không có quyền ghi vào thư mục Agent.',
    }),
  files: (s) => {
    openDetailState(s, 3);
    setModal(s, 'files', { id: 3, folder: 'references/' });
  },
  'empty-library': (s) => {
    s.items = [];
  },
  'backup-result': (s) => {
    navTo(s, 'settings');
    setModal(s, 'result', {
      title: 'Kết quả sao lưu',
      msg: 'Đã mô phỏng sao lưu thư viện.',
      lines: ['~/Downloads/', 'Không tạo file ZIP thật.'],
    });
  },
  'import-progress': (s) =>
    setModal(s, 'progress', {
      title: 'Đang nhập Skill',
      msg: 'Đang kiểm tra cấu trúc và tệp tài nguyên.',
      percent: 60,
    }),
  'install-progress': (s) =>
    setModal(s, 'progress', {
      title: 'Đang cài đặt Skill',
      msg: 'Đang sao chép và kiểm tra toàn vẹn.',
      percent: 75,
    }),
  'export-progress': (s) =>
    setModal(s, 'progress', {
      title: 'Đang xuất Skill',
      msg: 'Đang chuẩn bị toàn bộ tệp và tài nguyên.',
      percent: 45,
    }),
  'scan-progress': (s) => {
    navTo(s, 'agents');
    setModal(s, 'progress', {
      title: 'Đang quét Agent',
      msg: 'Đang kiểm tra thư mục đã cấu hình.',
      percent: 50,
    });
  },
  'backup-progress': (s) => {
    navTo(s, 'settings');
    setModal(s, 'progress', {
      title: 'Đang sao lưu',
      msg: 'Đang đóng gói thư viện và cấu hình.',
      percent: 65,
    });
  },
  'restore-progress': (s) => {
    navTo(s, 'settings');
    setModal(s, 'progress', {
      title: 'Đang khôi phục',
      msg: 'Đang kiểm tra tính toàn vẹn của bản sao.',
      percent: 35,
    });
  },
  'export-result': (s) =>
    setModal(s, 'result', {
      title: 'Kết quả xuất',
      msg: 'Mô phỏng xuất 3 Skill dạng ZIP.',
      lines: ['Đích: ~/Downloads/', 'Không tạo file thật trong prototype.'],
    }),
  'restore-result': (s) => {
    navTo(s, 'settings');
    setModal(s, 'result', {
      title: 'Kết quả khôi phục',
      msg: 'Đã mô phỏng khôi phục dữ liệu.',
    });
  },
  'invalid-import': (s) =>
    setModal(s, 'error', {
      title: 'Không thể nhập Skill',
      message: 'Gói ZIP không hợp lệ hoặc chứa đường dẫn nguy hiểm.',
    }),
  'empty-trash': (s) => {
    navTo(s, 'settings');
    setModal(s, 'trash');
  },
  'agent-unavailable': (s) =>
    setModal(s, 'error', {
      title: 'Agent chưa sẵn sàng',
      message: 'Cần cấu hình đường dẫn Agent trước khi cài đặt.',
    }),
  'install-destination-conflict': (s) => {
    const a = {
      ...clone(INITIAL_SKILLS[2]),
      id: s.nextId++,
      n: 'Prompt Workflow',
      md: '---\nname: prompt-workflow\ndescription: Quy trình mẫu\n---\n# Bản A',
    };
    const b = {
      ...clone(a),
      id: s.nextId++,
      n: 'Prompt Workflow (bản khác)',
      md: a.md + '\n# Bản B',
    };
    s.items.push(a, b);
    installState(s, [a.id, b.id]);
    Object.assign(s.draft, { targets: ['Codex'], scope: 'Global', stage: 'review' });
  },

  // === MARKETPLACE (39) ===
  marketplace: (s) => mpScene(s),
  'mp-search': (s) =>
    mpScene(s, () => {
      s.mp.q = 'design';
    }),
  'mp-filter': (s) =>
    mpScene(s, () =>
      setModal(s, 'mpFilter', {
        category: s.mp.category,
        status: s.mp.status,
        sort: s.mp.sort,
      }),
    ),
  'mp-filtered': (s) =>
    mpScene(s, () => {
      s.mp.category = 'Coding';
      s.mp.status = 'Có cập nhật';
    }),
  'mp-empty-search': (s) =>
    mpScene(s, () => {
      s.mp.q = 'no matching skill';
    }),
  'mp-empty-catalog': (s) =>
    mpScene(s, () => {
      s.mp.catalog = [];
    }),
  'mp-detail': (s) => mpScene(s, () => mpOpenState(s, 'frontend-design')),
  'mp-content': (s) =>
    mpScene(s, () => {
      mpOpenState(s, 'frontend-design');
      s.mp.section = 'content';
    }),
  'mp-files': (s) =>
    mpScene(s, () => {
      mpOpenState(s, 'art');
      s.mp.section = 'files';
    }),
  'mp-file-preview': (s) =>
    mpScene(s, () => {
      mpOpenState(s, 'art');
      s.mp.section = 'files';
      s.mp.file = 'scripts/example.py';
    }),
  'mp-menu': (s) => mpScene(s, () => setModal(s, 'mpMenu')),
  'mp-repos': (s) => mpScene(s, () => setModal(s, 'mpRepos')),
  'mp-add-repo': (s) => mpScene(s, () => setModal(s, 'mpAddRepo', { url: '' })),
  'mp-invalid-url': (s) =>
    mpScene(s, () =>
      setModal(s, 'mpUrl', {
        url: 'https://example.com/skills',
        err: 'Nhập URL HTTPS GitHub hợp lệ.',
      }),
    ),
  'mp-remove-repo': (s) =>
    mpScene(s, () => setModal(s, 'mpRemove', { repo: MP_REPOS[0] })),
  'mp-url': (s) => mpScene(s, () => setModal(s, 'mpUrl', { url: '' })),
  'mp-url-preview': (s) =>
    mpScene(s, () =>
      setModal(s, 'mpUrlPreview', {
        repo: MP_REPOS[0],
        keys: ['frontend-design', 'pdf', 'art'],
      }),
    ),
  'mp-url-empty': (s) =>
    mpScene(s, () =>
      setModal(s, 'mpUrlPreview', { repo: 'example/skills', keys: [] }),
    ),
  'mp-refreshing': (s) =>
    mpScene(s, () =>
      setModal(s, 'progress', {
        title: 'Đang làm mới danh mục',
        msg: 'Đang đối chiếu các repository mẫu.',
        percent: 45,
      }),
    ),
  'mp-refreshed': (s) =>
    mpScene(s, () => {
      s.mp.refreshed = true;
      s.toast = 'Đã làm mới danh mục mẫu.';
    }),
  'mp-download': (s) =>
    mpScene(s, () =>
      setModal(s, 'progress', {
        title: 'Đang tải Skill',
        msg: 'Đang tải gói dữ liệu mẫu.',
        percent: 35,
      }),
    ),
  'mp-validating': (s) =>
    mpScene(s, () =>
      setModal(s, 'progress', {
        title: 'Đang kiểm tra Skill',
        msg: 'Kiểm tra SKILL.md và toàn vẹn gói mẫu.',
        percent: 85,
      }),
    ),
  'mp-review': (s) =>
    mpScene(s, () => setModal(s, 'mpReview', { key: 'art', accepted: false })),
  'mp-source': (s) =>
    mpScene(s, () => setModal(s, 'mpSource', { key: 'frontend-design' })),
  'mp-saved': (s) =>
    mpScene(s, () => {
      mpAdd(s, mpGet(s, 'frontend-design')!);
      setModal(s, 'mpSaved', { key: 'frontend-design' });
    }),
  'mp-already-saved': (s) =>
    mpScene(s, () => {
      mpAdd(s, mpGet(s, 'frontend-design')!);
      mpOpenState(s, 'frontend-design');
    }),
  'mp-updates': (s) => mpScene(s, () => setModal(s, 'mpUpdates')),
  'mp-update': (s) => mpScene(s, () => setModal(s, 'mpUpdate', { key: 'review' })),
  'mp-update-conflict': (s) =>
    mpScene(s, () => {
      const local = mpLocal(s, mpGet(s, 'review')!);
      if (local) local.md += '\nLocal edits';
      setModal(s, 'mpUpdate', { key: 'review' });
    }),
  'mp-updated': (s) =>
    mpScene(s, () => {
      const p = mpGet(s, 'review')!;
      const local = mpLocal(s, p);
      if (local?.source) local.source.rev = p.rev;
      setModal(s, 'mpSaved', { key: 'review', updated: true });
    }),
  'mp-duplicate': (s) =>
    mpScene(s, () => {
      s.items.push({
        id: s.nextId++,
        n: 'Frontend Design',
        d: 'Local',
        g: 'Chưa phân nhóm',
        md: 'local',
        a: [],
        status: 'ok',
      });
      setModal(s, 'mpDuplicate', { key: 'frontend-design' });
    }),
  'mp-trash': (s) =>
    mpScene(s, () => {
      const p = mpGet(s, 'frontend-design')!;
      mpAdd(s, p);
      const v = mpLocal(s, p)!;
      s.items = s.items.filter((x) => x.id !== v.id);
      s.trash.push(v);
      setModal(s, 'mpTrash', { key: 'frontend-design' });
    }),
  'mp-cached': (s) =>
    mpScene(s, () => {
      s.mp.connection = 'offline';
    }),
  'mp-network-error': (s) =>
    mpScene(s, () => {
      s.mp.connection = 'error';
      setModal(s, 'mpNetwork', { reason: 'error' });
    }),
  'mp-rate-limit': (s) =>
    mpScene(s, () => {
      s.mp.connection = 'rate';
      setModal(s, 'mpNetwork', { reason: 'rate' });
    }),
  'mp-failed': (s) =>
    mpScene(s, () => setModal(s, 'mpFailure', { key: 'frontend-design' })),
  'mp-blocked': (s) =>
    mpScene(s, () => {
      mpGet(s, 'art')!.risk = 'blocked';
      setModal(s, 'mpBlocked', { key: 'art' });
    }),
  'mp-library-source': (s) => {
    const p = mpGet(s, 'frontend-design')!;
    mpAdd(s, p);
    navTo(s, 'library');
    openDetailState(s, mpLocal(s, p)!.id);
  },
  'mp-collapsed': (s) =>
    mpScene(s, () => {
      s.collapsed = true;
    }),

  // === CLOUD SYNC (43) ===
  'sync-signed-out': (s) => navTo(s, 'settings'),
  'sync-login': (s) => setModal(s, 'cloudConnect'),
  'sync-authorize': (s) => setModal(s, 'cloudConnect'),
  'sync-auth-error': (s) => setModal(s, 'cloudAuthError'),
  'sync-first-new': (s) => {
    navTo(s, 'settings');
    cloudConnectState(s, false);
  },
  'sync-first-existing': (s) => {
    navTo(s, 'settings');
    cloudConnectState(s, true);
  },
  'sync-first-result': (s) =>
    cloudScene(s, () => setModal(s, 'cloudFirstResult', { existing: true })),
  'sync-settings': (s) => cloudScene(s),
  'sync-account': (s) =>
    cloudScene(s, () => {
      navTo(s, 'library');
      setModal(s, 'cloudAccount');
    }),
  'sync-library': (s) => cloudScene(s, () => navTo(s, 'library')),
  'sync-devices': (s) => cloudScene(s, () => setModal(s, 'cloudDevices')),
  'sync-rename-device': (s) =>
    cloudScene(s, () => setModal(s, 'cloudRename', { name: s.cloud.device })),
  'sync-remove-device': (s) =>
    cloudScene(s, () => setModal(s, 'cloudRemove', { id: 'mac', name: 'MacBook Pro' })),
  'sync-restore-select': (s) => cloudScene(s, () => cloudRestoreState(s, 'mac')),
  'sync-restore-agents': (s) =>
    cloudScene(s, () => {
      cloudRestoreState(s, 'mac');
      s.draft.stage = 'agents';
    }),
  'sync-restore-review': (s) =>
    cloudScene(s, () => {
      cloudRestoreState(s, 'mac');
      s.draft.stage = 'review';
    }),
  'sync-restore-project': (s) =>
    cloudScene(s, () => {
      cloudRestoreState(s, 'mac');
      s.draft.stage = 'review';
      s.draft.projects.website = '~/Projects/new-project';
    }),
  'sync-restore-result': (s) =>
    cloudScene(s, () =>
      setModal(s, 'cloudRestoreResult', {
        ok: 4,
        skipped: 2,
        rows: [
          { name: 'Prompt Engineer', agent: 'Codex', reason: 'Đã cài mẫu' },
          { name: 'Image Prompt', agent: 'Gemini CLI', reason: 'Agent chưa nhận diện' },
        ],
      }),
    ),
  'sync-progress': (s) =>
    cloudScene(s, () =>
      setModal(s, 'progress', {
        title: 'Đang đồng bộ',
        msg: 'Đang kiểm tra gói Skill mẫu.',
        percent: 60,
      }),
    ),
  'sync-restore-progress': (s) =>
    cloudScene(s, () =>
      setModal(s, 'progress', {
        title: 'Đang cài đặt lại',
        msg: 'Đang kiểm tra Agent và sao chép gói mẫu.',
        percent: 70,
      }),
    ),
  'sync-success': (s) =>
    cloudScene(s, () => {
      navTo(s, 'library');
      s.toast = 'Đã đồng bộ thư viện và hồ sơ mẫu.';
    }),
  'sync-conflict': (s) =>
    cloudScene(s, () => {
      cloudConflictFixture(s);
      const row = cloudPlan(s).conflicts[0];
      setModal(s, 'cloudConflict', row ? cloudConflictDraft(row, false) : { choice: 'keep' });
    }),
  'sync-conflict-compare': (s) =>
    cloudScene(s, () => {
      cloudConflictFixture(s);
      const row = cloudPlan(s).conflicts[0];
      setModal(s, 'cloudConflict', row ? cloudConflictDraft(row, true) : { choice: 'keep', compare: true });
    }),
  'sync-restore-multi-project': (s) =>
    cloudScene(s, () => {
      cloudMultiProject(s);
      cloudRestoreState(s, 'mac');
      s.draft.stage = 'agents';
    }),
  'sync-restore-multi-review': (s) =>
    cloudScene(s, () => {
      cloudMultiProject(s);
      cloudRestoreState(s, 'mac');
      s.draft.stage = 'review';
      s.draft.projects = {
        website: '~/Projects/website',
        desktop: '~/Projects/desktop',
      };
    }),
  'sync-restore-mapping-error': (s) =>
    cloudScene(s, () => {
      cloudMultiProject(s);
      cloudRestoreState(s, 'mac');
      s.draft.stage = 'agents';
      s.draft.projects = {
        website: '~/Projects/website',
        desktop: '~/Projects/website',
      };
      s.draft.err = cloudProjectErrors(s, s.draft).join('\n');
    }),
  'sync-pending': (s) =>
    cloudScene(s, () => {
      navTo(s, 'library');
      s.items[0].d += ' (đã sửa)';
    }),
  'sync-data': (s) => cloudScene(s, () => setModal(s, 'cloudData')),
  'sync-pause': (s) => cloudScene(s, () => setModal(s, 'cloudPause')),
  'sync-resume': (s) =>
    cloudScene(s, () => {
      s.cloud.paused = true;
      setModal(s, 'cloudResume');
    }),
  'sync-paused': (s) =>
    cloudScene(s, () => {
      s.cloud.paused = true;
    }),
  'sync-signout': (s) => cloudScene(s, () => setModal(s, 'cloudSignout')),
  'sync-delete': (s) =>
    cloudScene(s, () => setModal(s, 'cloudDelete', { confirmed: false })),
  'sync-reauth': (s) => cloudScene(s, () => setModal(s, 'cloudReauth')),
  'sync-offline': (s) =>
    cloudScene(s, () => {
      s.cloud.net = 'offline';
      setModal(s, 'cloudIssue', { reason: 'offline' });
    }),
  'sync-quota': (s) =>
    cloudScene(s, () => {
      s.cloud.net = 'quota';
      setModal(s, 'cloudIssue', { reason: 'quota' });
    }),
  'sync-expired': (s) =>
    cloudScene(s, () => {
      s.cloud.net = 'expired';
      setModal(s, 'cloudIssue', { reason: 'expired' });
    }),
  'sync-error': (s) =>
    cloudScene(s, () => {
      s.cloud.net = 'error';
      setModal(s, 'cloudIssue', { reason: 'error' });
    }),
  'sync-rate': (s) =>
    cloudScene(s, () => {
      s.cloud.net = 'rate';
      setModal(s, 'cloudIssue', { reason: 'rate' });
    }),
  'sync-conflict-backups': (s) =>
    cloudScene(s, () => {
      cloudConflictFixture(s);
      const row = cloudPlan(s).conflicts[0];
      s.cloud.decisions.push({ signature: row.signature!, choice: 'local' });
      cloudCommit(s, cloudPlan(s));
      setModal(s, 'cloudBackups');
    }),
  'sync-conflict-delete': (s) =>
    cloudScene(s, () => {
      const v = s.items.find((x) => x.n === 'Prompt Engineer')!;
      v.md += '\nBản chỉnh sửa trên máy';
      s.cloud.remote!.items = s.cloud.remote!.items.filter(
        (x) => x.cloudKey !== v.cloudKey,
      );
      const row = cloudPlan(s).conflicts[0];
      s.cloud.conflict = true;
      setModal(s, 'cloudConflict', cloudConflictDraft(row, true));
    }),
  'sync-conflict-multiple': (s) =>
    cloudScene(s, () => {
      cloudConflictFixture(s);
      const v = s.items.find((x) => x.n === 'Content Creator')!;
      const r = s.cloud.remote!.items.find((x) => x.cloudKey === v.cloudKey)!;
      v.d += ' (máy này)';
      r.d += ' (máy khác)';
      setModal(s, 'cloudConflict', cloudConflictDraft(cloudPlan(s).conflicts[0], true));
    }),
  'sync-restore-destination-conflict': (s) =>
    cloudScene(s, () => {
      cloudRestoreState(s, 'mac');
      const p = cloudDevices(s).find((x) => x.id === 'mac')!;
      const a = s.items.find((x) => x.cloudKey === 'remote:1')!;
      const b = s.items.find((x) => x.cloudKey === 'remote:2')!;
      b.md = b.md.replace(/^name:.*$/m, 'name: ' + scanSlug(a));
      p.records = [
        { key: a.cloudKey!, name: a.n, agent: 'Claude Code', scope: 'Global' },
        { key: b.cloudKey!, name: b.n, agent: 'Claude Code', scope: 'Global' },
      ];
      s.draft.keys = p.records.map((x) => x.key);
      s.draft.stage = 'review';
    }),

  // === SCAN DISCOVERY (30) ===
  'scan-first-launch': (s) => {
    scanLoad(s);
    scanOpenState(s);
  },
  'scan-scope': (s) => {
    navTo(s, 'agents');
    setModal(s, 'scanScope', {
      agents: s.agents.filter((a) => a.found).map((a) => a.n),
      projects: true,
    });
  },
  'scan-discovery-progress': (s) => {
    navTo(s, 'agents');
    setModal(s, 'progress', {
      title: 'Đang quét Skill',
      msg: 'Đang đọc SKILL.md và đối chiếu vị trí mẫu.',
      percent: 65,
    });
  },
  'scan-results': (s) => scanScene(s, () => scanOpenState(s)),
  'scan-search': (s) =>
    scanScene(s, () => {
      scanOpenState(s);
      s.draft.q = 'research';
    }),
  'scan-filter-conflict': (s) =>
    scanScene(s, () => {
      scanOpenState(s);
      s.draft.filter = 'Khác nội dung';
    }),
  'scan-empty': (s) => scanScene(s, () => scanOpenState(s), 'empty'),
  'scan-permission': (s) =>
    scanScene(
      s,
      () => {
        scanOpenState(s);
        setModal(s, 'scanErrors', { back: clone(s.draft) });
      },
      'permission',
    ),
  'scan-partial': (s) => scanScene(s, () => scanOpenState(s), 'permission'),
  'scan-detail': (s) => scanScene(s, () => setModal(s, 'scanDetail', { key: 'notes' })),
  'scan-readonly': (s) =>
    scanScene(s, () => setModal(s, 'scanDetail', { key: 'plugin' })),
  'scan-system': (s) => scanScene(s, () => setModal(s, 'scanDetail', { key: 'system' })),
  'scan-symlink': (s) => scanScene(s, () => setModal(s, 'scanDetail', { key: 'link' })),
  'scan-invalid': (s) => scanScene(s, () => setModal(s, 'scanDetail', { key: 'bad' })),
  'scan-sensitive': (s) =>
    scanScene(s, () => setModal(s, 'scanDetail', { key: 'secret' })),
  'scan-compare': (s) => scanScene(s, () => setModal(s, 'scanCompare', { key: 'code' })),
  'scan-imported': (s) =>
    scanScene(s, () => {
      scanImport(s, s.scan.observed.find((o) => o.key === 'notes')!);
      navTo(s, 'library');
      s.toast = 'Đã thêm 1 Skill mẫu; giữ nguyên bản cài.';
    }),
  'scan-agent': (s) =>
    scanScene(s, () => {
      scanImport(s, s.scan.observed.find((o) => o.key === 'notes')!);
      s.agent = 'Codex';
    }),
  'scan-roots': (s) => scanScene(s, () => setModal(s, 'scanRoots')),
  'scan-add-root': (s) =>
    scanScene(s, () =>
      setModal(s, 'scanAddRoot', { path: '', agent: 'Codex', scope: 'Project' }),
    ),
  'scan-root-error': (s) =>
    scanScene(s, () =>
      setModal(s, 'scanAddRoot', {
        path: 'relative/path',
        agent: 'Codex',
        scope: 'Project',
        err: 'Đường dẫn không hợp lệ hoặc đã tồn tại.',
      }),
    ),
  'scan-remove-root': (s) =>
    scanScene(s, () => setModal(s, 'scanRemoveRoot', { id: 'project-demo' })),
  'scan-external-changes': (s) =>
    scanScene(s, () => {
      const o = s.scan.observed.find((x) => x.key === 'prompt')!;
      o.md += '\nThay đổi bên ngoài';
      scanReconcile(s);
      s.scan.changes = [
        { name: o.n, path: o.locations[0].path, reason: 'Đã chỉnh sửa' },
      ];
      setModal(s, 'scanChanges');
    }),
  'scan-external-missing': (s) =>
    scanScene(s, () => {
      const o = s.scan.observed.find((x) => x.key === 'prompt')!;
      o.locations[0].state = 'missing';
      scanReconcile(s);
      s.scan.changes = [
        { name: o.n, path: o.locations[0].path, reason: 'Không còn thấy' },
      ];
      setModal(s, 'scanChanges');
    }),
  'scan-external-unknown': (s) =>
    scanScene(s, () => {
      s.scan.observed[0].locations[0].state = 'unknown';
      scanOpenState(s);
    }),
  'scan-install-review': (s) =>
    scanScene(s, () => {
      navTo(s, 'library');
      installState(s, [3, 7]);
      Object.assign(s.draft, {
        targets: ['Claude Code', 'Codex', 'OpenCode'],
        stage: 'review',
      });
    }),
  'scan-install-shared': (s) =>
    scanScene(s, () => {
      scanImport(s, s.scan.observed.find((o) => o.key === 'notes')!);
      setModal(s, 'scanShared', { path: '~/.agents/skills/research-notes' });
    }),
  'scan-marketplace-existing': (s) =>
    scanScene(s, () => {
      navTo(s, 'marketplace');
      mpOpenState(s, 'frontend-design');
      setModal(s, 'scanMP', { key: 'frontend-design' });
    }),
  'scan-cloud-review': (s) =>
    cloudScene(s, () => {
      scanLoad(s);
      cloudRestoreState(s, 'mac');
      s.draft.stage = 'review';
      s.draft.projects.website = '~/Projects/demo';
    }),
  'scan-settings': (s) => {
    navTo(s, 'settings');
    scanLoad(s);
  },
};

export const SCENARIO_NAMES = Object.keys(SCENARIOS);

export function buildScenarioState(name: string): AppState {
  const s = createInitialAppState();
  SCENARIOS[name]?.(s);
  if (name === 'filter') Object.assign(s.draft, { filter: s.filter, sort: s.sort });
  return s;
}
