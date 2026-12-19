import { useMutation } from '@tanstack/react-query';
import { toast } from 'sonner';
import { useActionFeedback } from '../../../shared/action-feedback';
import { backendRequest, getBackend } from '../../../shared/backend';
import type { SiteAction, SiteResult } from '../../../shared/contracts.generated';
import { t } from '../../../shared/i18n';
import { toProblem } from '../../../shared/i18n/errors';

async function request(action: SiteAction): Promise<SiteResult> {
  try {
    return (await backendRequest({ type: 'sites', data: action }, 'sites')).data;
  } catch (error) {
    if (toProblem(error).code !== 'siteCancelled') throw error;
    toast.info(t('sites:cancelled'));
    return { type: 'dismissed' };
  }
}

// Release an unused native selection even if its dialog has already unmounted.
export function discardSelection(token: string) {
  void request({ type: 'discard', data: { token } }).catch(() => {});
}

export function useSiteMutation() {
  const mutation = useMutation({ mutationKey: ['sites'], mutationFn: request });
  const { execute, pending, error } = useActionFeedback([mutation]);
  async function send(action: SiteAction, success?: string) {
    const result = await execute(() => mutation.mutateAsync(action));
    if (!result || result.type === 'dismissed') return;
    if (result.type === 'changed' && result.data.issue) {
      toast.warning(t(`sites:issue${result.data.issue}`), { description: success });
    } else if (getBackend().mode === 'preview' && action.type === 'open') {
      toast.info(t('sites:previewOpen'));
    } else if (getBackend().mode === 'preview' && action.type === 'export') {
      toast.info(t('sites:previewExport'));
    } else if (success) toast.success(success);
    return result;
  }
  return { send, pending, error };
}
