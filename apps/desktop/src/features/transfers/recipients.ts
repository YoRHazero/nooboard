import type { Peer } from '../../shared/types';
import { canSend } from '../devices/index';

export type RecipientView = 'all' | 'available' | 'selected';

const normalize = (text: string) => text.normalize('NFKC').toLowerCase();

// Filtering changes the visible list only. Keep counts global so the user
// can still see how many devices outside the search will receive a send.
export function recipients(
  peers: readonly Peer[],
  ids: readonly string[],
  view: RecipientView,
  query: string,
) {
  const chosen = new Set(ids);
  const terms = normalize(query).trim().split(/\s+/).filter(Boolean);
  const counts = { all: peers.length, selected: 0, available: 0 };
  const rows = peers.filter((peer) => {
    const available = canSend(peer);
    const selected = chosen.has(peer.noobId);
    if (selected) counts.selected++;
    if (available) counts.available++;
    if ((view === 'available' && !available) || (view === 'selected' && !selected)) return false;
    if (!terms.length) return true;
    const name = normalize(peer.deviceName);
    const id = normalize(peer.noobId);
    return terms.every((term) => name.includes(term) || id.includes(term));
  });
  return { rows, counts, chosen };
}
