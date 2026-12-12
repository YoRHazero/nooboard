import { createFileRoute, useNavigate } from '@tanstack/react-router';
import { HistoryPage } from '../../pages/HistoryPage';
export const Route = createFileRoute('/history')({ component: History });

function History() {
  const navigate = useNavigate();
  return <HistoryPage onCopied={() => void navigate({ to: '/' })} />;
}
