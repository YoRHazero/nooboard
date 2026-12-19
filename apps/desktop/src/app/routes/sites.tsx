import { createFileRoute } from '@tanstack/react-router';
import { SitesPage } from '../../pages/SitesPage';
export const Route = createFileRoute('/sites')({ component: SitesPage });
