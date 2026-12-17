import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import * as CoreModals from '../src/components/modals/CoreModals';
import * as MarketplaceModals from '../src/components/modals/MarketplaceModals';
import * as CloudModals from '../src/components/modals/CloudModals';
import * as ScanModals from '../src/components/modals/ScanModals';
import { AppProvider } from '../src/state/AppContext';
import { HeaderBar } from '../src/components/layout/HeaderBar';
import { Sidebar } from '../src/components/layout/Sidebar';
import { LibraryPage } from '../src/components/pages/LibraryPage';
import { SkillEditorView } from '../src/components/pages/SkillEditorView';
import { MarketplacePage } from '../src/components/pages/MarketplacePage';
import { AgentsPage } from '../src/components/pages/AgentsPage';
import { SettingsPage } from '../src/components/pages/SettingsPage';
import { ModalHost } from '../src/components/modals/ModalHost';
import { Toast } from '../src/components/common/Toast';
import { buildScenarioState, SCENARIO_NAMES } from '../src/scenarios/scenarios';
import { useApp } from '../src/state/AppContext';

// Helper to render any scenario synchronously via React SSR
function renderScenarioHTML(scenarioName: string): {
  html: string;
  hasModal: boolean;
  hasToast: boolean;
  modalType: string | null;
} {
  const initialState = buildScenarioState(scenarioName);

  const Shell: React.FC = () => {
    const { state: s, replaceState } = useApp();
    // Hydrate scenario state synchronously for static render check
    if (s !== initialState) {
      Object.assign(s, initialState);
    }
    const hasDetail =
      s.page === 'marketplace'
        ? Boolean(s.mp.selected)
        : Boolean(s.detail && !s.editor);

    return (
      <>
        <HeaderBar />
        <div className="workspace" inert={Boolean(s.modal)}>
          <Sidebar />
          <main className={`main ${hasDetail ? 'hasdetail' : ''}`.trim()}>
            {s.page === 'library' ? (
              s.editor ? (
                <SkillEditorView />
              ) : (
                <LibraryPage />
              )
            ) : s.page === 'agents' ? (
              <AgentsPage />
            ) : s.page === 'marketplace' ? (
              <MarketplacePage />
            ) : (
              <SettingsPage />
            )}
          </main>
        </div>
        <ModalHost />
        <Toast message={s.toast} onClose={() => replaceState(s)} />
      </>
    );
  };

  const html = renderToStaticMarkup(
    <AppProvider>
      <Shell />
    </AppProvider>,
  );

  return {
    html,
    hasModal: Boolean(initialState.modal),
    hasToast: Boolean(initialState.toast),
    modalType: initialState.modal,
  };
}

function stripText(html: string): string {
  return html
    .replace(/<[^>]+>/g, ' ')
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&#x27;/g, "'")
    .replace(/\s+/g, ' ')
    .trim();
}

// Run original Skill_Manager_Interactive.svg in a lightweight VM to extract exact reference HTML for all 175 scenarios
function extractOriginalScenarioSnapshots(): Record<
  string,
  { dialogTitle: string | null; hasDialog: boolean; isWide: boolean; hasToast: boolean; text: string }
> {
  const src = fs.readFileSync(
    path.resolve(process.cwd(), 'Skill_Manager_Interactive.svg'),
    'utf8',
  );
  const js = src.split('<![CDATA[')[1].split(']]>')[0];
  let lastHtml = '';
  const rootEl = {
    set innerHTML(v: string) {
      lastHtml = v;
    },
    get innerHTML() {
      return lastHtml;
    },
    addEventListener: () => {},
    querySelectorAll: () => [],
    querySelector: () => null,
  };
  const ctx: Record<string, unknown> = {
    document: {
      getElementById: () => rootEl,
      addEventListener: () => {},
      activeElement: null,
    },
    window: {},
    location: { search: '' },
    URLSearchParams,
    URL,
    TextEncoder,
    crypto: globalThis.crypto,
    setTimeout: () => 0,
    queueMicrotask: () => {},
    matchMedia: () => ({ matches: false }),
  };
  ctx.window = ctx;
  const safeJs = js.replace(/const requestedScreen=[\s\S]*$/, '');
  vm.runInNewContext(safeJs, ctx);

  const setScenario = ctx.setScenario as (name: string) => void;
  const out: Record<
    string,
    { dialogTitle: string | null; hasDialog: boolean; isWide: boolean; hasToast: boolean; text: string }
  > = {};

  for (const name of SCENARIO_NAMES) {
    setScenario(name);
    const titleMatch = lastHtml.match(/<h2 id="dialog-title">([\s\S]*?)<\/h2>/);
    const hasDialog = lastHtml.includes('role="dialog"');
    const isWide = lastHtml.includes('class="dialog wide"');
    const hasToast = lastHtml.includes('class="toast"');
    out[name] = {
      dialogTitle: titleMatch ? titleMatch[1] : null,
      hasDialog,
      isWide,
      hasToast,
      text: stripText(lastHtml),
    };
  }
  return out;
}

describe('175-Scenario React UI vs Skill_Manager_Interactive.svg Parity', () => {
  const reference = extractOriginalScenarioSnapshots();

  it('preserves unaffected prototype scenarios and checks folder-sync scenarios separately', () => {
    const mismatches: string[] = [];

    for (const name of SCENARIO_NAMES) {
      // The approved folder-sync screens supersede the Google prototype.
      // Their explicit requirements are asserted below; unrelated screens retain exact parity.
      const state=buildScenarioState(name);
      if (name.startsWith('sync-') || state.page==='settings' || state.modal?.startsWith('cloud')) continue;
      const ref = reference[name];
      const rendered = renderScenarioHTML(name);

      const reactHasDialog = rendered.html.includes('role="dialog"');
      const reactIsWide = rendered.html.includes('class="dialog wide"');
      const reactHasToast = rendered.html.includes('class="toast"');
      const titleMatch = rendered.html.match(/<h2 id="dialog-title">([\s\S]*?)<\/h2>/);
      const reactTitle = titleMatch ? titleMatch[1] : null;
      const reactText = stripText(rendered.html);

      if (reactHasDialog !== ref.hasDialog) {
        mismatches.push(`${name}: hasDialog react=${reactHasDialog} vs ref=${ref.hasDialog}`);
      }
      if (reactTitle !== ref.dialogTitle) {
        mismatches.push(`${name}: dialogTitle react="${reactTitle}" vs ref="${ref.dialogTitle}"`);
      }
      if (reactIsWide !== ref.isWide) {
        mismatches.push(`${name}: isWide react=${reactIsWide} vs ref=${ref.isWide}`);
      }
      if (reactHasToast !== ref.hasToast) {
        mismatches.push(`${name}: hasToast react=${reactHasToast} vs ref=${ref.hasToast}`);
      }
      // BUG-59 corrects the Global-only description in the existing custom form.
      const oldText=ref.text.replaceAll('Đăng nhập', 'Kết nối');
      const expectedText = name === 'agent-custom'
        ? oldText.replace('Đường dẫn Project được chọn khi cài đặt.', 'Agent tùy chỉnh chỉ sử dụng thư mục Global.')
        : oldText;
      if (reactText !== expectedText) {
        mismatches.push(
          `${name}: text diff\n  REACT: ${reactText.slice(0, 300)}\n  REF  : ${ref.text.slice(0, 300)}`,
        );
      }
    }

    expect(mismatches).toEqual([]);
  });

  it('renders every updated folder-sync screen without Google login or OAuth', () => {
    for(const name of SCENARIO_NAMES.filter(n=>n.startsWith('sync-'))) {
      const rendered=renderScenarioHTML(name);
      expect(rendered.html, name).not.toMatch(/Google|appDataFolder|OAuth|accounts\.google/);
      expect(rendered.html.includes('role="dialog"'),name).toBe(Boolean(buildScenarioState(name).modal));
    }
    const connection=renderScenarioHTML('sync-authorize').html;
    expect(connection).toContain('Tạo kho đồng bộ mới');
    expect(connection).toContain('Kết nối kho hiện có');
  });

  it('renders empty output from ModalHost and invokes 0 modal hooks when no modal is open', () => {
    const coreSpy = vi.spyOn(CoreModals, 'useCoreModalContent');
    const mpSpy = vi.spyOn(MarketplaceModals, 'useMarketplaceModalContent');
    const cloudSpy = vi.spyOn(CloudModals, 'useCloudModalContent');
    const scanSpy = vi.spyOn(ScanModals, 'useScanModalContent');
    try {
      const html = renderToStaticMarkup(
        <AppProvider>
          <ModalHost />
        </AppProvider>,
      );
      expect(html).toBe('');
      expect(coreSpy).toHaveBeenCalledTimes(0);
      expect(mpSpy).toHaveBeenCalledTimes(0);
      expect(cloudSpy).toHaveBeenCalledTimes(0);
      expect(scanSpy).toHaveBeenCalledTimes(0);
    } finally {
      coreSpy.mockRestore();
      mpSpy.mockRestore();
      cloudSpy.mockRestore();
      scanSpy.mockRestore();
    }
  });
});
