import type {AgentConfig,AppState,InstallScope,CloudDeviceRecord} from '../types/models';

export function canScanAgent(s:AppState,a:AgentConfig):boolean {
  return s.productionMode ? Boolean(a.skillsReadable||a.found||s.scan.roots.some(r=>r.agent===a.n)) : a.found;
}
export function canInstallAgent(s:AppState,a:AgentConfig,scope:InstallScope='Global'):boolean {
  return s.productionMode ? (scope==='Project' ? Boolean(a.supportsProject) : (a.installReady??a.found)) : a.found;
}

// Project eligibility permits preview; the backend still checks the exact destination.
export function canRestoreAgent(s:AppState,a:AgentConfig,records:ReadonlyArray<Pick<CloudDeviceRecord,'scope'>>):boolean {
  return records.some(r=>canInstallAgent(s,a,r.scope));
}
