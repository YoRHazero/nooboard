import { useMutation } from '@tanstack/react-query';
import { backendRequest } from '../../../shared/backend';
export async function selectFiles(targets: readonly string[]) {
  await backendRequest({ type: 'selectFiles', data: { targets: [...targets] } }, 'done');
}
export function useSelectFilesMutation() {
  return useMutation({ mutationKey: ['transfers', 'selectFiles'], mutationFn: selectFiles });
}
