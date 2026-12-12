import { useMutation } from '@tanstack/react-query';
import {
  backendRequest,
  getBackendSnapshot,
  subscribeBackendSnapshot,
} from '../../../shared/backend';
import { fail } from '../../../shared/i18n/errors';

export async function selectTargets([targets]: [targets: string[]]) {
  const { session } = getBackendSnapshot();
  const { data } = await backendRequest({ type: 'selectTargets', data: { targets } }, 'saved');
  // Save replies and snapshots arrive on independent IPC channels.
  await new Promise<void>((resolve, reject) => {
    const finish = (error?: Error) => {
      clearTimeout(timeout);
      unsubscribe();
      if (error) reject(error);
      else resolve();
    };
    const check = () => {
      const snapshot = getBackendSnapshot();
      if (snapshot.session !== session) return finish(fail('stopped'));
      if (BigInt(snapshot.configuration.savedRevision) < BigInt(data.revision)) return;
      const current = snapshot.manualTargets;
      if (current.length !== targets.length || current.some((id, i) => id !== targets[i]))
        return finish(fail('targetsChanged'));
      finish();
    };
    const timeout = setTimeout(() => finish(fail('backendNotConnected')), 5000);
    const unsubscribe = subscribeBackendSnapshot(check);
    check();
  });
}
export function useSelectTargetsMutation() {
  return useMutation({ mutationKey: ['transfers', 'selectTargets'], mutationFn: selectTargets });
}
