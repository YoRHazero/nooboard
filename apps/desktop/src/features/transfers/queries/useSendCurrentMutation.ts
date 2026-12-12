import { useMutation } from '@tanstack/react-query';
import { backendRequest } from '../../../shared/backend';
import type { Request } from '../../../shared/contracts.generated';
export async function sendCurrent(data: Extract<Request, { type: 'sendCurrent' }>['data']) {
  return (await backendRequest({ type: 'sendCurrent', data }, 'sent')).data;
}
export function useSendCurrentMutation() {
  return useMutation({ mutationKey: ['transfers', 'sendCurrent'], mutationFn: sendCurrent });
}
