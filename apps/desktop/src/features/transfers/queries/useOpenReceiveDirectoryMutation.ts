import { useMutation } from '@tanstack/react-query';
import { backendRequest } from '../../../shared/backend';
export function useOpenReceiveDirectoryMutation() {
  return useMutation({
    mutationKey: ['transfers', 'openReceiveDirectory'],
    mutationFn: () => backendRequest({ type: 'openReceiveDirectory' }, 'done'),
  });
}
