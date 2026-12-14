import { useMutation } from '@tanstack/react-query';
import { backendRequest } from '../../../shared/backend';
export async function selectFiles(dropped: boolean) {
  return (await backendRequest({ type: 'selectFiles', data: { dropped } }, 'selection')).data;
}
export function useSelectFilesMutation() {
  return useMutation({ mutationKey: ['transfers', 'selectFiles'], mutationFn: selectFiles });
}
