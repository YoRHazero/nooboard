import { useId, type RefObject } from 'react';
import { useI18n } from '../../shared/i18n/react';

import { GroveStamp } from '../../shared/ui/GroveStamp';

export function RecipientLine({
  hasPeers,
  count,
  choosing,
  picker,
  onToggle,
  onDevices,
}: {
  hasPeers: boolean;
  count: number;
  choosing: boolean;
  picker: RefObject<HTMLButtonElement | null>;
  onToggle(): void;
  onDevices?: () => void;
}) {
  const { t } = useI18n();
  const description = useId();
  const pair = !hasPeers && !!onDevices && !choosing;
  return (
    <div className="recipient-line">
      <div id={description} className="recipient-copy" aria-live="polite" aria-atomic="true">
        {count > 0 ? (
          <>
            {t('home:addressTo')} <strong>{t('common:deviceCount', { count })}</strong>
          </>
        ) : (
          t(hasPeers ? 'common:noSelection' : 'common:unpaired')
        )}
      </div>
      <button
        type="button"
        ref={picker}
        className="clipboard-targets"
        aria-label={
          pair
            ? t('home:pairStamp') + ' · ' + t('devices:add')
            : choosing
              ? t('common:done')
              : t('home:stampLabel')
        }
        aria-describedby={description}
        aria-expanded={pair ? undefined : choosing}
        disabled={!hasPeers && !choosing && !onDevices}
        onClick={pair ? onDevices : onToggle}
      >
        <span className="stamp-face">
          <GroveStamp />
          <span>
            {pair ? t('home:pairStamp') : choosing ? t('common:done') : t('home:chooseStamp')}
          </span>
        </span>
      </button>
    </div>
  );
}
