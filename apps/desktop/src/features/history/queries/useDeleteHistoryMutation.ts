import { useMutation, useQueryClient } from '@tanstack/react-query';
import { resetHistoryAfterRemoval } from './keys';
import { backendRequest } from '../../../shared/backend';
export async function deleteHistory(args: [id: string]) {
  await backendRequest({ type: 'deleteHistory', data: { id: args[0] } }, 'done');
}
export function useDeleteHistoryMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationKey: ['history', 'deleteHistory'],
    mutationFn: deleteHistory,
    onSuccess: () => resetHistoryAfterRemoval(queryClient),
  });
}
