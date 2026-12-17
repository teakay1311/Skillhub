import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { cloudPath, mpRepoUrl, validateMD } from '../src/services/validation';
import { createCloudFixture, createInitialAppState } from '../src/data/fixtures';
import {
  cloudCommit,
  cloudMerge,
  cloudPlan,
  cloudProjectErrors,
  cloudSave,
} from '../src/services/mock/cloudService';
import {
  SCAN_CONFLICT,
  SCAN_READY,
  SCAN_SHARED,
  canSafelyReplaceInstall,
  scanImport,
  scanLoad,
  scanPlan,
} from '../src/services/mock/scanService';
import { mpGet, mpStatus } from '../src/services/mock/marketplaceService';
import { buildScenarioState, SCENARIO_NAMES } from '../src/scenarios/scenarios';
import { resolveModalGroup } from '../src/components/modals/ModalHost';

describe('Validation helpers', () => {
  it('validates SKILL.md YAML frontmatter strictly', () => {
    expect(
      validateMD('---\nname: prompt-engineer\ndescription: Valid skill\n---\n# Body'),
    ).toBe('');
    expect(validateMD('# No frontmatter')).toContain('Thiếu YAML frontmatter');
    expect(validateMD('---\nname: Bad Name\ndescription: Valid\n---\n')).toContain(
      'name phải dài 1–64',
    );
    expect(validateMD('---\nname: ok-skill\ndescription: true\n---\n')).toContain(
      'description cần là chuỗi',
    );
  });

  it('validates GitHub HTTPS URLs cleanly', () => {
    expect(mpRepoUrl('https://github.com/anthropics/skills')).toEqual({
      repo: 'anthropics/skills',
      parts: [],
    });
    expect(
      mpRepoUrl('https://github.com/anthropics/skills/tree/main/skills/pdf'),
    ).toEqual({
      repo: 'anthropics/skills',
      parts: ['tree', 'main', 'skills', 'pdf'],
    });
    expect(mpRepoUrl('https://example.com/a/b')).toBeNull();
    expect(mpRepoUrl('http://github.com/a/b')).toBeNull();
  });

  it('validates and normalizes cloud/project paths', () => {
    expect(cloudPath('~/Projects//demo/')).toBe('~/Projects/demo');
    expect(cloudPath('/Users/kien/Projects/demo')).toBe('/Users/kien/Projects/demo');
    expect(cloudPath('relative/path')).toBeNull();
    expect(cloudPath('~/Projects/../secret')).toBeNull();
  });
});

describe('Cloud Sync 3-way merge & project mapping', () => {
  it('detects conflicts when both local and remote edit same skill and creates backup on commit', () => {
    const s = createInitialAppState();
    s.cloud.connected = true;
    s.cloud.remote = createCloudFixture(s);
    cloudMerge(s);
    cloudSave(s);

    const remoteItem = s.cloud.remote!.items.find((x) => x.n === 'Prompt Engineer')!;
    const localItem = s.items.find((x) => x.cloudKey === remoteItem.cloudKey)!;
    remoteItem.md += '\nRemote edit';
    localItem.md += '\nLocal edit';

    const plan = cloudPlan(s);
    expect(plan.conflicts.length).toBe(1);

    s.cloud.decisions.push({ signature: plan.conflicts[0].signature!, choice: 'keep' });
    const resolvedPlan = cloudPlan(s);
    expect(resolvedPlan.conflicts.length).toBe(0);

    const countBefore = s.items.length;
    cloudCommit(s, resolvedPlan);
    expect(s.items.length).toBe(countBefore + 1);
    expect(s.cloud.conflictBackups.length).toBe(1);
  });

  it('flags duplicate project mapping paths', () => {
    const s = createInitialAppState();
    s.cloud.connected = true;
    s.cloud.remote = createCloudFixture(s);
    cloudMerge(s);
    cloudSave(s);
    const mac = s.cloud.remote!.devices.find((d) => d.id === 'mac')!;
    const proj = mac.records.find((r) => r.scope === 'Project')!;
    mac.records.push({ ...proj, project: 'Desktop App', projectId: 'desktop' });

    const errs = cloudProjectErrors(s, {
      device: 'mac',
      keys: mac.records.map((r) => r.key),
      agents: ['Codex'],
      projects: { website: '~/Projects/same', desktop: '~/Projects/same' },
    });
    expect(errs.length).toBe(1);
    expect(errs[0]).toContain('Hai dự án đang dùng chung đường dẫn');
  });
});

describe('Scan preflight & Marketplace status', () => {
  it('classifies destination conflicts when two different skills share the same slug', () => {
    const s = buildScenarioState('install-destination-conflict');
    const rows = scanPlan(s, s.draft.ids, s.draft.targets, s.draft.scope, '');
    expect(rows.every((r) => r.reason.startsWith(SCAN_CONFLICT))).toBe(true);
  });

  it('detects marketplace update and external local matches', () => {
    const s = createInitialAppState();
    expect(mpStatus(s, mpGet(s, 'review')!)).toBe('Có cập nhật');
    scanLoad(s);
    expect(mpStatus(s, mpGet(s, 'frontend-design')!)).toBe('Có trên máy');
    expect(
      scanPlan(s, [4], ['Claude Code'], 'Global', '')[0].reason,
    ).toBe(SCAN_READY);
    expect(SCAN_SHARED).toBe('Dùng chung vị trí');
  });
});

describe('175 Scenarios 1-to-1 parity with svg/*.svg', () => {
  it('matches every single SVG file in svg/ with zero missing and zero extra', () => {
    const svgDir = path.resolve(process.cwd(), 'svg');
    const svgNames = fs
      .readdirSync(svgDir)
      .filter((f) => f.endsWith('.svg'))
      .map((f) => f.slice(0, -4))
      .sort();

    const sortedScenarios = [...SCENARIO_NAMES].sort();
    expect(sortedScenarios.length).toBe(175);
    expect(sortedScenarios).toEqual(svgNames);
  });

  it('builds all 175 scenario states without throwing', () => {
    for (const name of SCENARIO_NAMES) {
      const state = buildScenarioState(name);
      expect(state).toBeDefined();
      expect(['library', 'marketplace', 'agents', 'settings']).toContain(state.page);
    }
  });
});

describe('Regression guards (replace safety, conflict init, ModalHost routing)', () => {
  it('blocks safe replace when observed Project location is no longer tracked', () => {
    const s = createInitialAppState();
    scanLoad(s);
    const notes = s.scan.observed.find((o) => o.key === 'notes')!;
    scanImport(s, notes);
    const skill = s.items.find((x) => x.n === 'Research Notes')!;
    const projLoc = notes.locations.find((l) => l.scope === 'Project')!;
    const rec = s.inst.find((r) => r.id === skill.id && r.scope === 'Project')!;
    rec.status = 'conflict';
    const path = projLoc.path;

    expect(canSafelyReplaceInstall(s, skill, [rec], { o: notes, l: projLoc }, path)).toBe(true);

    s.scan.roots = [];
    expect(canSafelyReplaceInstall(s, skill, [rec], { o: notes, l: projLoc }, path)).toBe(false);
  });

  it('eagerly populates key and signature in sync-conflict scenarios without render mutation', () => {
    for (const sc of ['sync-conflict', 'sync-conflict-compare']) {
      const s = buildScenarioState(sc);
      expect(s.modal).toBe('cloudConflict');
      expect(typeof s.draft.key).toBe('string');
      expect(s.draft.key.length).toBeGreaterThan(0);
      expect(typeof s.draft.signature).toBe('string');
    }
  });

  it('routes every modal type to exactly one ModalHost group', () => {
    expect(resolveModalGroup('filter')).toBe('core');
    expect(resolveModalGroup('scan')).toBe('core');
    expect(resolveModalGroup('scanResults')).toBe('scan');
    expect(resolveModalGroup('mpRepos')).toBe('mp');
    expect(resolveModalGroup('cloudConflict')).toBe('cloud');
  });
});
