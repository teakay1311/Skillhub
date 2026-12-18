import type {AgentConfig,AppState} from '../types/models';

export function canScanAgent(s:AppState,a:AgentConfig):boolean {
  return s.productionMode ? Boolean(a.skillsReadable||a.found||s.scan.roots.some(r=>r.agent===a.n)) : a.found;
}
export function canInstallAgent(s:AppState,a:AgentConfig):boolean {
  return s.productionMode ? (a.installReady??a.found) : a.found;
}
