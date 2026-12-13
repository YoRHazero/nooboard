import { useId, type RefObject } from 'react';
import type { Peer } from '../../shared/types';
import { useI18n } from '../../shared/i18n/react';
import { shortNoobId } from '../devices/index';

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
  peers,
  selected,
  available,
  choosing,
  picker,
  onToggle,
  onDevices,
}: {
  peers: readonly Peer[];
  selected: readonly Peer[];
  available: number;
  choosing: boolean;
  picker: RefObject<HTMLButtonElement | null>;
  onToggle(): void;
  onDevices?: () => void;
}) {
  const { t } = useI18n();
  const description = useId();
  const count = selected.length;
  const [first, second] = selected;
  const pair = !peers.length && !!onDevices && !choosing;
  function address() {
    if (!count) return t(peers.length ? 'common:noSelection' : 'common:unpaired');
    if (count > 2) return t('common:deviceCount', { count });
    if (count === 1) return first.deviceName;
    // Reserve space for both names even when the first one is very long.
    if (first.deviceName === second.deviceName)
      return (
        <>
          <bdi title={first.deviceName}>{first.deviceName}</bdi>
          <span>× {count}</span>
        </>
      );
    return (
      <>
        <bdi title={first.deviceName}>{first.deviceName}</bdi>
        <span>{t('home:addressSeparator')}</span>
        <bdi title={second.deviceName}>{second.deviceName}</bdi>
      </>
    );
  }
  const unavailable = count - available;
  const duplicate =
    count === 1 &&
    peers.some((p) => p.noobId !== first.noobId && p.deviceName === first.deviceName);
  return (
    <div className="recipient-line">
      <div id={description} className="recipient-copy" aria-live="polite" aria-atomic="true">
        <div className="recipient-name">
          {count > 0 && <span>{t('home:addressTo')}</span>}
          <strong title={count === 1 ? first.deviceName : undefined}>{address()}</strong>
        </div>
        {count > 0 && (
          <div className="recipient-status" data-limited={!!unavailable}>
            {duplicate && <code>{shortNoobId(first.noobId, peers)}</code>}
            {count === 1 ? (
              <span>{available ? t('common:canReceive') : t('common:unavailable')}</span>
            ) : (
              <>
                <span>{t('home:readyCount', { count: available })}</span>
                {!!unavailable && <span>{t('home:unavailableCount', { count: unavailable })}</span>}
              </>
            )}
          </div>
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
        disabled={!peers.length && !choosing && !onDevices}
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
