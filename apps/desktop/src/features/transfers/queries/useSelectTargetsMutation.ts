import { useMutation, useMutationState } from '@tanstack/react-query';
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
// Keep rapid checkbox edits in order, including across a route change.
// Pending values are for display only. Send always uses confirmed targets.
export function useSelectTargetsMutation(session: string) {
  return useMutation({
    mutationKey: ['transfers', 'selectTargets', session],
    scope: { id: 'recipients:' + session },
    mutationFn: (args: [string[]]) => {
      if (getBackendSnapshot().session !== session) throw fail('stopped');
      return selectTargets(args);
    },
  });
}

export function usePendingTargets(session: string) {
  return useMutationState({
    filters: { mutationKey: ['transfers', 'selectTargets', session], status: 'pending' },
    select: (mutation) => (mutation.state.variables as [string[]])[0],
  }).at(-1);
}
