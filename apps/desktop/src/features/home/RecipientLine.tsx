import { useId, type RefObject } from 'react';
import { useI18n } from '../../shared/i18n/react';

// The perforated edge and the inked landscape belong to the stamp alone.
// Leave the address readable even when the action is unavailable.
function GroveStamp() {
  return (
    <svg className="grove-stamp" viewBox="0 0 108 54" aria-hidden="true">
      <rect width="108" height="54" fill="var(--stamp-stock)" />
      <rect
        width="108"
        height="54"
        fill="none"
        stroke="var(--paper)"
        strokeWidth="3.6"
        strokeLinecap="round"
        strokeDasharray="0.02 5.98"
      />
      <rect
        x="4.5"
        y="4.5"
        width="99"
        height="45"
        fill="none"
        stroke="currentColor"
        strokeOpacity=".56"
      />
      <circle cx="31" cy="19" r="8" fill="#f5cb74" />
      <path d="M5 33 Q13 25 22 31 T43 30 V49 H5Z" fill="#98bfa3" />
      <path d="M5 41 Q14 42 26 36 T43 36 V49 H5Z" fill="#5d997d" />
      <path d="M5 37 Q15 34 26 42 T43 44 V49 H5Z" fill="#2b685a" />
      <g stroke="#205747" strokeWidth="1.45" strokeLinecap="round" fill="none">
        <path d="M6 11 Q18 26 16 44 M15 31 L24 26" />
        <path d="M32 20 q2 -1 4 1 q1 -2 3 -2" strokeWidth="1.15" />
      </g>
      <path
        fill="#226451"
        d="M12 21 Q7 14 15 9 Q18 15 12 21 M15 28 Q8 29 6 22 Q13 21 15 28 M20 28 Q22 20 28 21 Q28 27 20 28 M16 36 Q19 30 26 34 Q22 39 16 36"
      />
      <path d="M43 5V49" stroke="currentColor" strokeOpacity=".46" />
    </svg>
  );
}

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
