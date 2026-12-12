import { HistoryPanel } from '../features/history';

export function HistoryPage({ onCopied }: { onCopied(): void }) {
  return <HistoryPanel onCopied={onCopied} />;
}
