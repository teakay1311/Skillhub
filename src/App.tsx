import {qaPaint} from './services/qaPerformance';
import {QaPerformance} from './components/common/QaPerformance';
import React, { useCallback,useLayoutEffect } from 'react';
import { AppProvider, useApp, type AppActions } from './state/AppContext';
import { HeaderBar } from './components/layout/HeaderBar';
import { Sidebar } from './components/layout/Sidebar';
import { LibraryPage } from './components/pages/LibraryPage';
import { SkillEditorView } from './components/pages/SkillEditorView';
import { MarketplacePage } from './components/pages/MarketplacePage';
import { AgentsPage } from './components/pages/AgentsPage';
import { SettingsPage } from './components/pages/SettingsPage';
import { ModalHost } from './components/modals/ModalHost';
import { Toast } from './components/common/Toast';
import { buildScenarioState, SCENARIO_NAMES, SCENARIOS } from './scenarios/scenarios';
import { clone } from './services/validation';
import type { AppState } from './types/models';

declare global {
  interface Window {
    scenarios?: string[];
    setScenario?: (name: string) => void;
    getState?: () => AppState;
    testMutate?: (fn: (s: AppState) => void) => void;
  }
}

const WorkspaceShell: React.FC = () => {
  const { state: s, update } = useApp();
  useLayoutEffect(()=>qaPaint(),[s.page,s.q,s.mp.q,s.backendMeta?.workspaceUuid]);
  const hasDetail =
    s.page === 'marketplace'
      ? Boolean(s.mp.selected)
      : Boolean(s.detail && !s.editor);

  return (
    <>
      <QaPerformance/>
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
      <Toast
        message={s.toast}
        onClose={() =>
          update((st) => {
            st.toast = '';
          })
        }
      />
    </>
  );
};

export const App: React.FC = () => {
  const handleBoot = useCallback((actions: AppActions) => {
    if (import.meta.env.PROD || '__TAURI_INTERNALS__' in window) return;
    window.scenarios = SCENARIO_NAMES;
    window.setScenario = (name: string) => {
      actions.replaceState(buildScenarioState(name), true, true);
    };
    window.getState = () => clone(actions.getRawState());
    window.testMutate = (fn: (s: AppState) => void) => {
      actions.update(fn);
    };

    const requestedScreen = new URLSearchParams(window.location.search).get('screen');
    if (requestedScreen && Object.hasOwn(SCENARIOS, requestedScreen)) {
      actions.replaceState(buildScenarioState(requestedScreen), true);
    } else {
      actions.scanStart();
    }
  }, []);

  return (
    <AppProvider onBoot={handleBoot}>
      <WorkspaceShell />
    </AppProvider>
  );
};

export default App;
