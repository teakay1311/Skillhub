import { it, expect, vi } from 'vitest';
import { createInitialAppState } from '../src/data/fixtures';
import { refreshMarketplaceCatalog } from '../src/services/tauri/catalogService';
import { tauriBackend } from '../src/services/tauri/tauriBackend';

it('must reconcile the native reconnect state after the refresh command loses its lease on 401', async () => {
  const state=createInitialAppState();
  state.productionMode=true;
  state.backendMeta={workspaceUuid:'review-qa'} as NonNullable<typeof state.backendMeta>;
  state.githubConnection={configured:true,state:'connected',generation:1,subject:42,login:'review-fake-user'};
  state.mp.repos=[{repo:'review/catalog',repoId:'review-source',enabled:true,state:'ready',count:1}];
  const ref={current:state};
  vi.spyOn(tauriBackend,'marketplaceRefreshIndex').mockRejectedValue({code:'CANCELLED',message:'cancelled'});
  const readback=vi.fn(async()=>{ref.current.githubConnection={configured:true,state:'reconnect',generation:2};});
  await refreshMarketplaceCatalog(ref,readback,vi.fn(),vi.fn(),true);
  console.log('REVIEW_FRONTEND_INVALIDATION:',JSON.stringify({visibleState:ref.current.githubConnection?.state,visibleGeneration:ref.current.githubConnection?.generation,readbackCalls:readback.mock.calls.length}));
  expect(ref.current.githubConnection?.state).toBe('reconnect');
});
