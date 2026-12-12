import type { QueryClient } from '@tanstack/react-query';

export const historyKeys = {
  all: ['history'] as const,
  list: (session: string, contains: string, source: string) =>
    ['history', session, contains, source] as const,
};

/** Purge all filters on destructive changes, including queries awaiting a late IPC reply. */
export function resetHistoryAfterRemoval(client: QueryClient) {
  client.removeQueries({ queryKey: historyKeys.all, type: 'inactive' });
  return client.resetQueries({ queryKey: historyKeys.all });
}
