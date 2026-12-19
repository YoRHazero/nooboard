import type { SiteImport } from '../../shared/contracts.generated';
import { useI18n } from '../../shared/i18n/react';
import { Button } from '../../shared/ui/controls';
import { byteLabel } from '../../shared/ui/text';
import { useSiteMutation } from './queries/useSiteMutation';

export function ImportProgress({
  operation,
  name,
  closing,
}: {
  operation: SiteImport;
  name?: string;
  closing: boolean;
}) {
  const { t } = useI18n();
  const { send, pending } = useSiteMutation();
  const total = Number(operation.total);
  const copied = Number(operation.copied);
  const phase = t(`sites:phase${operation.phase}`);
  return (
    <div className="site-progress">
      <strong>{name ?? t('sites:newImport')}</strong>
      <span role="status">
        {phase} {total > 0 && ` · ${byteLabel(copied)} / ${byteLabel(total)}`}
      </span>
      <progress aria-label={phase} value={total ? copied : undefined} max={total || 1} />
      <Button
        disabled={closing || pending || operation.phase === 'Finalizing'}
        onClick={() => send({ type: 'cancel', data: { operation: operation.id } })}
      >
        {t('common:cancel')}
      </Button>
    </div>
  );
}
