import { useMutation, useQueryClient } from '@tanstack/react-query';
import { resetHistoryAfterRemoval } from './keys';
import { backendRequest } from '../../../shared/backend';
export async function clearHistory(_args: []) {
  await backendRequest({ type: 'clearHistory' }, 'done');
}
export function useClearHistoryMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationKey: ['history', 'clearHistory'],
    mutationFn: clearHistory,
    onSuccess: () => resetHistoryAfterRemoval(queryClient),
  });
}
