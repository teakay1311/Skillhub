/**
 * Stage 1 -> Stage 2 backend adapter contracts.
 * Currently backed by deterministic in-memory fixtures (matching Skill_Manager_Interactive.svg).
 * In Stage 2, replace implementations with Tauri `invoke(...)` commands without touching UI components.
 */
import type {
  AppState,
  InstallScope,
  MarketplaceSkill,
  ObservedSkill,
  PlanRow,
} from '../types/models';

export interface ISkillSyncBackend {
  mode: 'mock' | 'tauri';
  planInstall(
    state: AppState,
    ids: number[],
    targets: string[],
    scope: InstallScope,
    project: string,
  ): PlanRow[];
  scanInstalledSkills(
    state: AppState,
    mode?: string,
    agents?: string[],
    projects?: boolean,
  ): void;
  importObservedSkill(state: AppState, observed: ObservedSkill, force?: boolean): boolean;
  getMarketplaceStatus(state: AppState, skill: MarketplaceSkill): string;
}
