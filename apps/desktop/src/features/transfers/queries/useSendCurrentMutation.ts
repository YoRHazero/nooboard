import { useMutation } from '@tanstack/react-query';
import { backendRequest } from '../../../shared/backend';
export async function sendCurrent(targets: readonly string[]) {
  return (await backendRequest({ type: 'sendCurrent', data: { targets: [...targets] } }, 'sent'))
    .data;
}
export function useSendCurrentMutation() {
  return useMutation({ mutationKey: ['transfers', 'sendCurrent'], mutationFn: sendCurrent });
}
