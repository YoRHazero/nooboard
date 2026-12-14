import { useMutation } from '@tanstack/react-query';
import { backendRequest } from '../../../shared/backend';
export async function sendFiles({ token, targets }: { token: string; targets: readonly string[] }) {
  await backendRequest({ type: 'sendFiles', data: { token, targets: [...targets] } }, 'done');
}
export function useSendFilesMutation() {
  return useMutation({ mutationKey: ['transfers', 'sendFiles'], mutationFn: sendFiles });
}
