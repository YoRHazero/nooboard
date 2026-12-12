import { useWorkspaceMotion } from '../workspaceMotion';
import { createFileRoute, useNavigate } from '@tanstack/react-router';
import { HistoryPage } from '../../pages/HistoryPage';
export const Route = createFileRoute('/history')({ component: History });

function History() {
  const navigate = useNavigate();
  const viewTransition = useWorkspaceMotion();
  return <HistoryPage onCopied={() => void navigate({ to: '/', viewTransition })} />;
}
