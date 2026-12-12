import { useReducedMotion } from 'motion/react';
import { usePreferenceStore } from '../features/settings/store';

export function useWorkspaceMotion() {
  const systemReduced = useReducedMotion();
  const reduced = usePreferenceStore((s) => s.appearance.reducedMotion);
  return !reduced && !systemReduced;
}
