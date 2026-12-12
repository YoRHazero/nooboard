import { useSyncExternalStore } from 'react';
import { usePreferenceStore } from './store';

const media = () => window.matchMedia('(prefers-reduced-motion: reduce)');
const systemReduced = () => media().matches;
function subscribe(listener: () => void) {
  const preference = media();
  preference.addEventListener('change', listener);
  return () => preference.removeEventListener('change', listener);
}

export function useWorkspaceMotion() {
  const reduce = useSyncExternalStore(subscribe, systemReduced);
  const reduced = usePreferenceStore((s) => s.appearance.reducedMotion);
  return !reduced && !reduce;
}
