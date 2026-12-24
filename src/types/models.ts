export type PageId = 'library' | 'marketplace' | 'agents' | 'settings';
export type SkillStatus = 'ok' | 'update' | 'conflict';
export type InstallScope = 'Global' | 'Project';
export type ObservationState = 'present' | 'missing' | 'unknown' | 'untracked';
export type LocationType = 'personal' | 'plugin' | 'system' | 'symlink';
export type ScanStateCode =
  | 'new'
  | 'matched'
  | 'conflict'
  | 'readonly'
  | 'invalid'
  | 'sensitive'
  | 'missing'
  | 'unknown';

export type LibraryFilter = 'all' | 'installed' | 'none' | 'issues';
export type LibrarySort = 'name' | 'desc';

export type MarketplaceSection = 'info' | 'content' | 'files';
export type MarketplaceConnection = 'ready' | 'offline' | 'error' | 'rate';
export type MarketplaceRisk = 'none' | 'review' | 'blocked';

export type CloudNetState = 'ready' | 'offline' | 'quota' | 'expired' | 'error' | 'rate';

export interface SkillSource {
  commitSha?:string;
  repo: string;
  path: string;
  rev: string;
  baseMD: string;
  locallyModified?: boolean;
  key: string;
}

export interface SkillItem {
  id: number;
  n: string;
  d: string;
  g: string;
  a: string[];
  status: SkillStatus;
  md: string;
  cloudKey?: string;
  source?: SkillSource;
  files?: string[];
  previousMD?: string;
  fixtureResources?: unknown;
  revision?: number;
  uuid?: string;
  slug?: string;
  packageHash?: string;
  groupUuid?: string;
  safetyStatus?: string;
}

export interface InstallRecord {
  id: number;
  agent: string;
  scope: InstallScope;
  project: string;
  status: SkillStatus;
  name: string;
  desc: string;
  observed?: boolean;
  physical?: string;
  observedKey?: string;
  observationState?: ObservationState;
  physicalKey?: string;
  ownership?: 'managed' | 'adopted' | 'unmanaged' | 'protected';
  integrity?: 'same' | 'old' | 'modified' | 'unknown';
  availability?: 'available' | 'disabled' | 'shadowed' | 'unknown';
  ownerSkillUuid?: string | null;
  agentUuid?: string;
}

export interface AgentConfig {
  cliProbeState?:'detected'|'not_found'|'unverified';
  appDetected?:boolean;cliDetected?:boolean;skillsReadable?:boolean;installReady?:boolean;evidence?:string[];
  n: string;
  path: string;
  found: boolean;
  uuid?: string;
  adapterKey?: string;
  isCustom?: boolean;
  version?: string | null;
  supportsProject?: boolean;
}

export interface MarketplaceRepo {
  needsLiveIndex?:boolean;
  repo: string;
  enabled: boolean;
  state: string;
  count: number;
  repoId?: string;
  dataOrigin?: string | null;
  snapshotBuiltAt?: string | null;
  lastCheckedAt?: string | null;
  nextRefreshAt?: string | null;
  lastErrorCode?: string | null;
}

export interface MarketplaceSkill {
  contentLoaded?: boolean;
  packageHash?: string | null;
  key: string;
  n: string;
  d: string;
  repo: string;
  g: string;
  path: string;
  date: string;
  license: string;
  req: string;
  rev: string;
  md: string;
  files: string[];
  risk: MarketplaceRisk;
  entryId?: string;
  commitSha?: string;
  backendStatus?: string;
  connectionState?: string;
  lastIcloudUpload?: string | null;
  statusNote?: string | null;
  localSkillUuid?: string | null;
}

export interface MarketplaceState {
  detailLoad?: { owner: string; token: number } & (
    { status: 'loading' } | { status: 'error'; message: string }
  );
  networkError?: { code: string; message: string; retryAt?: number };
  discoveryActive?:boolean; discovery?:MarketplaceSkill[]; discoveryQuery?:string;
  discoverySessionId?:string; discoveryPage?:number; discoveryPaused?:boolean; discoveryHasNext?:boolean; discoveryMessage?:string;

  localMatches?: string[];
  localQuery?: string;
  searching?: boolean;
  q: string;
  category: string;
  status: string;
  sort: string;
  selected: string | null;
  section: MarketplaceSection;
  file: string;
  repos: MarketplaceRepo[];
  catalog: MarketplaceSkill[];
  connection: MarketplaceConnection;
  refreshing?: boolean;
  refreshed: boolean;
  limit: number;
}

export interface CloudAccount {
  name: string;
  folderPath: string;
}

export interface CloudDeviceRecord {
  key: string;
  name: string;
  agent: string;
  scope: InstallScope;
  project?: string;
  projectId?: string;
  adapterKey?: string;
  customAgentUuid?: string | null;
}

export interface CloudDevice {
  id: string;
  name: string;
  records: CloudDeviceRecord[];
}

export interface CloudRemoteSnapshot {
  items: SkillItem[];
  groups: string[];
  repos: MarketplaceRepo[];
  lang?: string;
  devices: CloudDevice[];
}

export interface CloudMetaSnapshot {
  groups: string[];
  repos: MarketplaceRepo[];
  lang: string;
}

export interface CloudProjectMapEntry {
  id: string;
  path: string;
  name: string;
}

export interface CloudConflictBackup {
  key: string;
  availableOffline?: boolean;
  local: SkillItem | null;
  remote: SkillItem | null;
  choice: 'keep' | 'local' | 'remote';
}

export interface CloudConflictDecision {
  signature: string;
  choice: 'keep' | 'local' | 'remote';
}

export interface CloudState {
  backendStatus?: string;
  connectionState?: string;
  lastIcloudUpload?: string | null;
  connected: boolean;
  known: boolean;
  account: CloudAccount;
  baseline: string;
  baseItems: SkillItem[];
  baseMeta: CloudMetaSnapshot | null;
  auto: boolean;
  net: CloudNetState;
  last: string;
  remote: CloudRemoteSnapshot | null;
  device: string;
  paused: boolean;
  conflict: boolean;
  projectMap: CloudProjectMapEntry[];
  conflictBackups: CloudConflictBackup[];
  decisions: CloudConflictDecision[];
  storeUuid?: string | null;
  deviceUuid?: string;
  datasetEpoch?: number;
  needsFirstSetup?: boolean;
  workspaceSwitchedStore?: boolean;
  remoteSkillCount?: number;
  conflictBackupCount?: number;
}

export interface ObservedLocation {
  physicalKey?:string;
  sourcePaths?: string[];
  path: string;
  agents: string[];
  scope: InstallScope;
  project: string;
  type: LocationType;
  state: 'present' | 'missing' | 'unknown';
  tracked?: boolean;
}

export interface ObservedSkill {
  contentLoaded?: boolean;
  contentReadable?: boolean;
  contentBlockReason?: string | null;
  packageHash?: string | null;
  matchedSkillUuid?: string | null;
  key: string;
  n: string;
  d: string;
  md: string;
  files: string[];
  locations: ObservedLocation[];
  source?: SkillSource;
  invalid?: boolean;
  sensitive?: boolean;
  fixtureResources?: unknown;
  backendStateCode?: ScanStateCode;
  hasProtected?: boolean;
  hasWritable?: boolean;
}

export interface ScanRoot {
  id: string;
  path: string;
  agent: string;
  scope: InstallScope;
}

export interface ScanError {
  path: string;
  reason: string;
}

export interface ScanChange {
  name: string;
  path: string;
  reason: string;
}

export interface ScanInstallBackup {
  path: string;
  records: InstallRecord[];
  observed: ObservedSkill | null;
}

export interface ScanState {
  observed: ObservedSkill[];
  fixture?: ObservedSkill[];
  latestPaths?: string[];
  scope?: { agents: string[]; projects: boolean };
  last: string;
  q: string;
  filter: string;
  roots: ScanRoot[];
  watch: boolean;
  first: boolean;
  changes: ScanChange[];
  errors: ScanError[];
  mode: string;
  installBackups?: ScanInstallBackup[];
}

export interface EditorState {
  sessionId?: string;
  savePending?: boolean;
  saveUnknown?: boolean;
  baseHash?: string;
  skillUuid?: string;
  id: number;
  mode: 'view' | 'edit';
  text: string;
}

export interface LogEntry {
  title: string;
  msg: string;
}

export interface SessionBackup {
  items: SkillItem[];
  trash: SkillItem[];
  groups: string[];
  agents: AgentConfig[];
  inst: InstallRecord[];
  nextId: number;
  mpRepos: MarketplaceRepo[];
}

export type ModalType =
  // 27 Core modals
  | 'filter'
  | 'group'
  | 'groupDelete'
  | 'metadata'
  | 'skillMenu'
  | 'bulk'
  | 'move'
  | 'import'
  | 'export'
  | 'install'
  | 'conflict'
  | 'uninstall'
  | 'delete'
  | 'agentEdit'
  | 'scan'
  | 'storage'
  | 'language'
  | 'backup'
  | 'restore'
  | 'trash'
  | 'purge'
  | 'logs'
  | 'files'
  | 'discard'
  | 'error'
  | 'progress'
  | 'result'
  // 17 Marketplace modals
  | 'mpFilter'
  | 'mpMenu'
  | 'mpRepos'
  | 'mpAddRepo'
  | 'mpUrl'
  | 'mpUrlPreview'
  | 'mpRemove'
  | 'mpReview'
  | 'mpSource'
  | 'mpBlocked'
  | 'mpNetwork'
  | 'mpUpdates'
  | 'mpUpdate'
  | 'mpDuplicate'
  | 'mpTrash'
  | 'mpSaved'
  | 'mpFailure'
  // 21 Cloud Sync modals
  | 'cloudConnect'
  | 'cloudAuthError'
  | 'cloudFirst'
  | 'cloudFirstResult'
  | 'cloudAccount'
  | 'cloudDevices'
  | 'cloudRename'
  | 'cloudRemove'
  | 'cloudRestore'
  | 'cloudRestoreResult'
  | 'cloudSuccess'
  | 'cloudIssue'
  | 'cloudReauth'
  | 'cloudConflict'
  | 'cloudData'
  | 'cloudBackups'
  | 'cloudPause'
  | 'cloudResume'
  | 'cloudSignout'
  | 'cloudDelete'
  // 11 Scan Discovery modals
  | 'scanScope'
  | 'scanResults'
  | 'scanSource'
  | 'scanDetail'
  | 'scanCompare'
  | 'scanRoots'
  | 'scanAddRoot'
  | 'scanRemoveRoot'
  | 'scanErrors'
  | 'scanChanges'
  | 'scanMP'
  | 'scanShared';

export const WIDE_MODALS: ReadonlySet<ModalType> = new Set<ModalType>([
  'install',
  'import',
  'trash',
  'conflict',
  'logs',
  'restore',
  'uninstall',
  'cloudRestore',
  'cloudDevices',
  'cloudRestoreResult',
  'cloudConflict',
  'scanResults',
  'scanCompare',
  'scanDetail',
  'scanRoots',
  'scanScope',
]);

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type ModalDraft = Record<string, any>;

export interface BackendRuntimeMeta {
  workspaceUuid: string;
  groupUuidByName: Record<string, string>;
  groupsByUuid: Record<string, { name: string; revision: number }>;
  skillUuidById: Record<number, string>;
  idBySkillUuid: Record<string, number>;
  agentUuidByName: Record<string, string>;
  lastScanRunUuid?: string;
  capabilities: Record<string, boolean>;
  pendingDraft?: {
    skillUuid: string;
    baseHash: string;
    baseRevision: number;
    draftText: string;
    dirty: boolean;
    updatedAt: string;
  } | null;
}

export interface AppState {
  githubConnection?: import('../services/tauri/tauriBackend').GitHubConnectionStatus;
  mp: MarketplaceState;
  cloud: CloudState;
  scan: ScanState;
  page: PageId;
  group: string;
  groups: string[];
  items: SkillItem[];
  agents: AgentConfig[];
  q: string;
  filter: LibraryFilter;
  sort: LibrarySort;
  selected: number[];
  detail: number | null;
  collapsed: boolean;
  expanded: boolean;
  modal: ModalType | null;
  toast: string;
  trash: SkillItem[];
  agent: string | null;
  editor: EditorState | null;
  editorDiscard?: {
    workspace?: string;
    root: string;
    id: number;
    skillUuid?: string;
    phase: 'pending' | 'unknown';
  };
  lang: string;
  library: string;
  draft: ModalDraft;
  logs: LogEntry[];
  nextId: number;
  inst: InstallRecord[];
  backup: SessionBackup | null;
  productionMode?: boolean;
  backendMeta?: BackendRuntimeMeta;
}

export interface PlanRow {
  id: number | undefined;
  v: SkillItem | undefined;
  agent: string;
  scope: InstallScope;
  project: string;
  path: string;
  reason: string;
  key?: string;
  name?: string;
  projectName?: string;
}
