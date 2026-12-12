import { createFileRoute, useNavigate } from '@tanstack/react-router';
import { useWorkspaceMotion } from '../../features/settings';
import { HomePage } from '../../pages/HomePage';
export const Route = createFileRoute('/')({ component: Home });
function Home() {
  const { motionPreview } = Route.useRouteContext();
  const navigate = useNavigate();
  const viewTransition = useWorkspaceMotion();
  return (
    <HomePage
      motionPreview={motionPreview}
      onDevices={() => void navigate({ viewTransition, to: '/devices' })}
      onSettings={() => void navigate({ viewTransition, to: '/settings' })}
      onTransfers={(focus) =>
        void navigate({ viewTransition, to: '/transfers', search: { focus } })
      }
    />
  );
}
