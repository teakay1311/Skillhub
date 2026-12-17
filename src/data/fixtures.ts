import type {
  AgentConfig,
  AppState,
  CloudRemoteSnapshot,
  CloudState,
  MarketplaceSkill,
  MarketplaceState,
  ObservedLocation,
  ObservedSkill,
  ScanState,
  SkillItem,
} from '../types/models';
import { clone } from '../services/validation';

const RAW_INITIAL: Array<[string, string, string, string[]]> = [
  [
    'Content Creator',
    'Phân tích nội dung và lên ý tưởng.',
    'Nội dung',
    ['Claude Code', 'Codex', 'OpenCode'],
  ],
  ['Script Writer', 'Viết kịch bản video chuyên nghiệp.', 'Nội dung', ['Claude Code']],
  [
    'Prompt Engineer',
    'Xây dựng và tối ưu prompt AI.',
    'Prompt AI',
    ['Claude Code', 'Codex'],
  ],
  ['Image Prompt', 'Xây dựng prompt tạo hình ảnh.', 'Prompt AI', []],
  ['UI Designer', 'Thiết kế giao diện và design system.', 'Thiết kế', ['Codex']],
  ['Thumbnail Designer', 'Thiết kế concept thumbnail.', 'Thiết kế', []],
  ['Code Reviewer', 'Kiểm tra chất lượng và lỗi mã nguồn.', 'Coding', []],
  [
    'Research Assistant',
    'Nghiên cứu và tổng hợp thông tin.',
    'Chưa phân nhóm',
    [],
  ],
];

export const INITIAL_SKILLS: SkillItem[] = RAW_INITIAL.map((a, i) => ({
  id: i + 1,
  n: a[0],
  d: a[1],
  g: a[2],
  a: a[3],
  status: i === 2 ? 'update' : i === 4 ? 'conflict' : 'ok',
  md:
    '---\nname: ' +
    a[0].toLowerCase().replaceAll(' ', '-') +
    '\ndescription: ' +
    a[1] +
    '\n---\n\n# ' +
    a[0] +
    '\n\n## Hướng dẫn\n- Phân tích yêu cầu.\n- Thực hiện theo ngữ cảnh.\n- Kiểm tra kết quả.',
}));

export const DEFAULT_AGENTS: AgentConfig[] = [
  { n: 'Claude Code', path: '~/.claude/skills/', found: true },
  { n: 'Codex', path: '~/.agents/skills/', found: true },
  { n: 'OpenCode', path: '~/.config/opencode/skills/', found: true },
  { n: 'Gemini CLI', path: '~/.gemini/skills/', found: false },
];

export const DEFAULT_GROUPS = [
  'Nội dung',
  'Prompt AI',
  'Thiết kế',
  'Coding',
  'Chưa phân nhóm',
];

export const MP_REPOS = [
  'anthropics/skills',
  'openai/plugins',
  'vercel-labs/agent-skills',
  'github/awesome-copilot',
];

export const MP_CATEGORIES = [
  'Tất cả',
  'Coding',
  'Nội dung',
  'Prompt AI',
  'Thiết kế',
  'Nghiên cứu',
  'Văn phòng',
  'Khác',
];

const RAW_MP_SEED: Array<
  [string, string, string, string, string, string, string, string, string]
> = [
  [
    'frontend-design',
    'Frontend Design',
    'Thiết kế giao diện web rõ ràng, có tính thẩm mỹ.',
    'anthropics/skills',
    'Thiết kế',
    'skills/frontend-design',
    '2026-12-10',
    'MIT',
    '',
  ],
  [
    'web-design',
    'Web Design Guidelines',
    'Rà soát trải nghiệm người dùng và chất lượng giao diện.',
    'vercel-labs/agent-skills',
    'Thiết kế',
    'skills/web-design-guidelines',
    '2026-12-09',
    'MIT',
    '',
  ],
  [
    'pdf',
    'PDF',
    'Đọc, phân tích và xử lý tài liệu PDF.',
    'anthropics/skills',
    'Văn phòng',
    'skills/pdf',
    '2026-12-08',
    'Chưa đối chiếu',
    'Python và thư viện PDF',
  ],
  [
    'react',
    'React Best Practices',
    'Tối ưu cấu trúc và hiệu năng ứng dụng React.',
    'vercel-labs/agent-skills',
    'Coding',
    'skills/react-best-practices',
    '2026-12-07',
    'MIT',
    '',
  ],
  [
    'review',
    'Code Reviewer',
    'Kiểm tra mã nguồn, phát hiện lỗi và rủi ro.',
    'github/awesome-copilot',
    'Coding',
    'skills/code-reviewer',
    '2026-12-12',
    'MIT',
    '',
  ],
  [
    'prompt',
    'Prompt Toolkit',
    'Xây dựng và tối ưu prompt theo mục tiêu.',
    'openai/plugins',
    'Prompt AI',
    'skills/prompt-toolkit',
    '2026-12-06',
    'Chưa đối chiếu',
    '',
  ],
  [
    'writing',
    'Writing Assistant',
    'Viết và biên tập nội dung theo yêu cầu.',
    'openai/plugins',
    'Nội dung',
    'skills/writing-assistant',
    '2026-12-05',
    'MIT',
    '',
  ],
  [
    'research',
    'Research Notes',
    'Tổng hợp tài liệu và quản lý ghi chú nghiên cứu.',
    'github/awesome-copilot',
    'Nghiên cứu',
    'skills/research-notes',
    '2026-12-04',
    'MIT',
    'Có thể cần công cụ web',
  ],
  [
    'art',
    'Algorithmic Art',
    'Tạo hình ảnh bằng quy trình sáng tạo thuật toán.',
    'anthropics/skills',
    'Thiết kế',
    'skills/algorithmic-art',
    '2026-12-03',
    'Chưa đối chiếu',
    'Có script đi kèm',
  ],
  [
    'docs',
    'Document Workflow',
    'Chuẩn hóa quy trình xử lý tài liệu.',
    'github/awesome-copilot',
    'Văn phòng',
    'skills/document-workflow',
    '2026-12-02',
    'MIT',
    '',
  ],
];

export const MP_SEED: MarketplaceSkill[] = RAW_MP_SEED.map(
  ([key, n, d, repo, g, path, date, license, req]) => ({
    key,
    n,
    d,
    repo,
    g,
    path,
    date,
    license,
    req,
    rev: key === 'review' ? 'Bản mẫu 2' : 'Bản mẫu 1',
    md: `---\nname: ${key}\ndescription: ${d}\n---\n\n# ${n}\n\n## Quy trình mẫu\n- Xác định yêu cầu của người dùng.\n- Thực hiện công việc theo ngữ cảnh.\n- Kiểm tra kết quả trước khi trả lời.\n\nĐây là nội dung giả lập, không phải SKILL.md tải từ GitHub.`,
    files: [
      'SKILL.md',
      'references/guide.md',
      ...(req.includes('script') ? ['scripts/example.py'] : []),
    ],
    risk: key === 'art' ? 'review' : 'none',
  }),
);

export function createInitialMarketplaceState(): MarketplaceState {
  return {
    q: '',
    category: 'Tất cả',
    status: 'Tất cả',
    sort: 'Mặc định',
    selected: null,
    section: 'info',
    file: '',
    repos: MP_REPOS.map((repo) => ({
      repo,
      enabled: true,
      state: 'Sẵn sàng',
      count: MP_SEED.filter((x) => x.repo === repo).length,
    })),
    catalog: clone(MP_SEED),
    connection: 'ready',
    refreshed: false,
    limit: 20,
  };
}

export function createInitialCloudState(): CloudState {
  return {
    connected: false,
    known: false,
    account: { name: 'Kiên (mẫu)', folderPath: 'iCloud Drive/Skillhub-mau' },
    baseline: '',
    baseItems: [],
    baseMeta: null,
    auto: true,
    net: 'ready',
    last: '',
    remote: null,
    device: 'Máy tính này',
    paused: false,
    conflict: false,
    projectMap: [],
    conflictBackups: [],
    decisions: [],
  };
}

export function createCloudFixture(state: AppState): CloudRemoteSnapshot {
  return {
    items: clone(INITIAL_SKILLS.slice(0, 5)).map((v) => ({
      ...v,
      cloudKey: 'remote:' + v.id,
      a: [],
      status: 'ok',
    })),
    groups: clone(state.groups),
    repos: clone(state.mp.repos),
    devices: [
      {
        id: 'mac',
        name: 'MacBook Pro',
        records: [
          { key: 'remote:1', name: 'Content Creator', agent: 'Claude Code', scope: 'Global' },
          { key: 'remote:1', name: 'Content Creator', agent: 'Codex', scope: 'Global' },
          { key: 'remote:2', name: 'Script Writer', agent: 'Claude Code', scope: 'Global' },
          { key: 'remote:3', name: 'Prompt Engineer', agent: 'Codex', scope: 'Global' },
          { key: 'remote:4', name: 'Image Prompt', agent: 'Gemini CLI', scope: 'Global' },
          {
            key: 'remote:5',
            name: 'UI Designer',
            agent: 'Codex',
            scope: 'Project',
            project: 'Website quản lý',
            projectId: 'website',
          },
        ],
      },
      {
        id: 'mini',
        name: 'Mac mini',
        records: [
          { key: 'remote:3', name: 'Prompt Engineer', agent: 'Codex', scope: 'Global' },
        ],
      },
    ],
  };
}

export function createInitialScanState(): ScanState {
  return {
    observed: [],
    last: '',
    q: '',
    filter: 'Tất cả',
    roots: [
      {
        id: 'project-demo',
        path: '~/Projects/demo',
        agent: 'Codex',
        scope: 'Project',
      },
    ],
    watch: true,
    first: true,
    changes: [],
    errors: [],
    mode: 'normal',
  };
}

export function createScanSeed(catalog: MarketplaceSkill[] = MP_SEED): ObservedSkill[] {
  const prompt = INITIAL_SKILLS[2];
  const code = INITIAL_SKILLS[6];
  const front = catalog.find((x) => x.key === 'frontend-design') || MP_SEED[0];

  const make = (
    key: string,
    n: string,
    d: string,
    md: string,
    locations: ObservedLocation[],
    extra: Partial<ObservedSkill> = {},
  ): ObservedSkill => ({
    key,
    n,
    d,
    md,
    files: ['SKILL.md'],
    locations,
    ...extra,
  });

  const loc = (
    path: string,
    agents: string[],
    scope: 'Global' | 'Project' = 'Global',
    project = '',
    type: ObservedLocation['type'] = 'personal',
  ): ObservedLocation => ({
    path,
    agents,
    scope,
    project,
    type,
    state: 'present',
  });

  return [
    make('prompt', prompt.n, prompt.d, prompt.md, [
      loc('~/.agents/skills/prompt-engineer', ['Codex', 'OpenCode']),
    ]),
    make(
      'front',
      front.n,
      front.d,
      front.md,
      [loc('~/.claude/skills/frontend-design', ['Claude Code'])],
      {
        files: clone(front.files),
        source: {
          repo: front.repo,
          path: front.path,
          rev: front.rev,
          baseMD: front.md,
          key: front.key,
        },
      },
    ),
    make(
      'notes',
      'Research Notes',
      'Tổng hợp tài liệu và ghi chú.',
      '---\nname: research-notes\ndescription: Tổng hợp tài liệu và ghi chú.\n---\n# Research Notes\nĐọc tài liệu và tóm tắt.',
      [
        loc('~/.agents/skills/research-notes', ['Codex', 'OpenCode']),
        loc(
          '~/Projects/demo/.agents/skills/research-notes',
          ['Codex'],
          'Project',
          '~/Projects/demo',
        ),
      ],
    ),
    make(
      'code',
      code.n,
      code.d,
      code.md + '\n\n# Quy tắc riêng trên máy',
      [loc('~/.agents/skills/code-reviewer', ['Codex', 'OpenCode'])],
    ),
    make(
      'plugin',
      'Skill Creator',
      'Skill được cung cấp bởi plugin.',
      '---\nname: skill-creator\ndescription: Skill được cung cấp bởi plugin.\n---\n# Skill Creator',
      [loc('~/.claude/plugins/cache/skill-creator', ['Claude Code'], 'Global', '', 'plugin')],
    ),
    make(
      'system',
      'System Tools',
      'Skill do hệ thống quản lý.',
      '---\nname: system-tools\ndescription: Skill do hệ thống quản lý.\n---\n# System Tools',
      [loc('/opt/agent/skills/system-tools', ['Codex'], 'Global', '', 'system')],
    ),
    make(
      'link',
      'Linked Skill',
      'Skill được liên kết từ thư mục khác.',
      '---\nname: linked-skill\ndescription: Skill được liên kết từ thư mục khác.\n---\n# Linked Skill',
      [loc('~/.claude/skills/linked-skill', ['Claude Code'], 'Global', '', 'symlink')],
    ),
    make(
      'bad',
      'Broken Skill',
      'Thiếu metadata hợp lệ.',
      '# Broken Skill',
      [loc('~/.claude/skills/broken-skill', ['Claude Code'])],
      { invalid: true },
    ),
    make(
      'secret',
      'Private Workflow',
      'Có tệp cần xem xét trước khi sao chép.',
      '---\nname: private-workflow\ndescription: Có tệp cần xem xét trước khi sao chép.\n---\n# Private Workflow',
      [loc('~/.claude/skills/private-workflow', ['Claude Code'])],
      { sensitive: true },
    ),
  ];
}

export function createInitialAppState(): AppState {
  const items = clone(INITIAL_SKILLS);
  const reviewSkill = items.find((x) => x.id === 7);
  const mpReview = MP_SEED.find((x) => x.key === 'review');
  if (reviewSkill && mpReview) {
    reviewSkill.source = {
      repo: mpReview.repo,
      path: mpReview.path,
      rev: 'Bản mẫu 1',
      baseMD: reviewSkill.md,
      key: mpReview.key,
    };
  }

  return {
    mp: createInitialMarketplaceState(),
    cloud: createInitialCloudState(),
    scan: createInitialScanState(),
    page: 'library',
    group: 'Tất cả',
    groups: clone(DEFAULT_GROUPS),
    items,
    agents: clone(DEFAULT_AGENTS),
    q: '',
    filter: 'all',
    sort: 'name',
    selected: [],
    detail: null,
    collapsed: false,
    expanded: false,
    modal: null,
    toast: '',
    trash: [],
    agent: null,
    editor: null,
    lang: 'Tiếng Việt',
    library: '~/Library/Application Support/Skill Manager/library',
    draft: {},
    logs: [],
    nextId: 9,
    inst: INITIAL_SKILLS.flatMap((v) =>
      v.a.map((a) => ({
        id: v.id,
        agent: a,
        scope: 'Global' as const,
        project: '',
        status: v.status,
        name: v.n,
        desc: v.d,
      })),
    ),
    backup: null,
  };
}
