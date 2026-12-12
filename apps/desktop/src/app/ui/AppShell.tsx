import { useWorkspaceMotion } from '../../features/settings';
import { contentPending } from '../../shared/types';
import { useConnection } from '../../shared/store';
import { useFeedback } from '../../shared/store/index';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useActionFeedback } from '../../shared/action-feedback';
import { useReconnectMutation } from '../../shared/queries/useReconnectMutation';
import { useUpdateSyncSettingsMutation } from '../../features/settings/queries/useUpdateSyncSettingsMutation';
import { useAcknowledgeNavigationMutation } from '../../shared/queries/useAcknowledgeNavigationMutation';
import { AuthenticationPrompt, TerminalNotices } from '../../features/terminal/index';
import { Outlet, useNavigate, useRouterState } from '@tanstack/react-router';
import { useI18n } from '../../shared/i18n/react';
import { useEffect, useState, useRef, type ReactNode } from 'react';
import { ChoiceRail } from '../../shared/ui/ChoiceRail';
import { useSurfaceLighting } from '../../shared/ui/useSurfaceLighting';
import { MotionConfig } from 'motion/react';
import {
  Clipboard,
  TerminalSquare,
  History,
  Monitor,
  Pause,
  Play,
  Settings2,
  ArrowLeftRight,
} from 'lucide-react';
import { Brand } from '../../shared/ui/Brand';
import { AddressBook, Companion, HomeOverview, createSupport } from '../../features/home';
import { IconButton } from '../../shared/ui/controls';
import { appVersion } from '../version';
import { UpdateNotice } from '../../features/update';

import { UnpairedPrompt } from '../../features/devices/index';
import { PairingPrompt } from '../../features/devices/index';

const paths = {
  home: '/',
  history: '/history',
  transfers: '/transfers',
  devices: '/devices',
  settings: '/settings',
  terminal: '/terminal',
} as const;
type Page = keyof typeof paths;

export function AppShell({
  footer,
  motionPreview,
}: {
  footer?: ReactNode;
  motionPreview?: boolean;
}) {
  const acknowledgeNavigationMutation = useAcknowledgeNavigationMutation();
  const updateSyncSettingsMutation = useUpdateSyncSettingsMutation();
  const reconnectMutation = useReconnectMutation();

  const { t } = useI18n();
  const pages = {
    home: { title: t('home:clipboard'), icon: Clipboard },
    history: { title: t('common:history'), icon: History },
    transfers: { title: t('common:transfers'), icon: ArrowLeftRight },
    terminal: { title: t('terminal:title'), icon: TerminalSquare },
    devices: { title: t('common:devices'), icon: Monitor },
    settings: { title: t('common:settings'), icon: Settings2 },
  };
  const localName = useSnapshot((s) => s.localDevice.deviceName);
  const online = useSnapshot((s) => s.peers.filter((peer) => peer.online).length);
  const pending = useSnapshot(
    (s) =>
      s.contentTransfers.filter((task) => contentPending(task.stage)).length +
      s.activities.filter((a) => a.kind === 'sent' && !a.contentTask && a.state === 'pending')
        .length,
  );
  const viewTransition = useWorkspaceMotion();
  useSurfaceLighting(viewTransition);
  const [support] = useState(createSupport);
  const [addressOpen, setAddressOpen] = useState(false);
  useEffect(() => support.motion(viewTransition), [support, viewTransition]);
  const routeNavigate = useNavigate();
  // Start the flight when the destination is mounted, even on the first lazy load.
  const pathname = useRouterState({
    select: (state) => state.matches.at(-1)?.pathname ?? state.location.pathname,
  });
  const page = (Object.keys(paths) as Page[]).find((key) => paths[key] === pathname) ?? 'home';
  const main = useRef<HTMLElement>(null);
  const settings = useSnapshot((s) => s.settings);
  const host = useSnapshot((s) => s.host);
  const connectionError = useConnection().error;
  const lastNavigation = useRef<number | null>(null);
  const { execute } = useActionFeedback([
    acknowledgeNavigationMutation,
    updateSyncSettingsMutation,
    reconnectMutation,
  ]);
  const { clearError } = useFeedback();
  useEffect(() => {
    const navigation = host.navigation;
    if (!navigation || lastNavigation.current === navigation.id) return;
    lastNavigation.current = navigation.id;
    void routeNavigate({ to: paths[navigation.page] });
    main.current?.scrollTo({ top: 0 });
    clearError();
    void execute(() => acknowledgeNavigationMutation.mutateAsync([navigation.id]));
  }, [host.navigation, clearError, execute, routeNavigate]);
  useEffect(() => {
    document.title = `nooboard · ${pages[page].title}`;
  }, [page, t]);
  useEffect(() => {
    main.current?.scrollTo({ top: 0 });
    clearError();
  }, [pathname, clearError]);
  const clipboard = page === 'home' || page === 'history';
  const navigate = (next: Page) => {
    // Keep the live WebGL canvas visible during the in-place history transition.
    const withinClipboard = clipboard && (next === 'home' || next === 'history');
    void routeNavigate({ to: paths[next], viewTransition: !withinClipboard && viewTransition });
    main.current?.scrollTo({ top: 0 });
    clearError();
  };
  useEffect(() => {
    if (!clipboard || connectionError) return;
    const shortcut = (event: KeyboardEvent) => {
      if (
        event.defaultPrevented ||
        event.isComposing ||
        document.querySelector('[role="dialog"],[role="menu"],[role="listbox"]')
      )
        return;
      if (
        (event.metaKey || event.ctrlKey) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === 'f'
      ) {
        event.preventDefault();
        if (page === 'history')
          main.current?.querySelector<HTMLInputElement>('.search-field input')?.select();
        else void routeNavigate({ to: paths.history });
      }
      if (event.key === 'Escape' && page === 'history' && !event.repeat) {
        event.preventDefault();
        void routeNavigate({ to: paths.home });
      }
    };
    window.addEventListener('keydown', shortcut);
    return () => window.removeEventListener('keydown', shortcut);
  }, [clipboard, connectionError, page, routeNavigate]);
  const active = clipboard ? 'home' : page;
  return (
    <MotionConfig reducedMotion={viewTransition ? 'never' : 'always'}>
      <div
        className="app-shell"
        data-space={motionPreview ? 'preview' : active}
        data-paused={settings.paused}
      >
        <header className="topbar">
          <div className="identity">
            <button
              className="brand"
              onClick={() => navigate('home')}
              aria-label={t('common:homeLink')}
            >
              <Brand />
              <span>nooboard</span>
            </button>
            <UpdateNotice />
          </div>
          <nav aria-label={t('common:navigation')}>
            <ChoiceRail className="workspace-choices">
              {(['home', 'transfers', 'terminal'] as const).map((key) => {
                const Icon = pages[key].icon;
                return (
                  <button
                    key={key}
                    data-workspace={key}
                    className="nav-item"
                    aria-current={key === active ? 'page' : undefined}
                    onClick={() => navigate(key)}
                  >
                    <Icon size={16} />
                    <span>{pages[key].title}</span>
                    {key === 'transfers' && pending > 0 && (
                      <span
                        className="in-flight"
                        aria-label={t('common:trayStatus', {
                          connected: online,
                          transfers: pending,
                        })}
                      >
                        {pending}
                      </span>
                    )}
                  </button>
                );
              })}
            </ChoiceRail>
          </nav>
          <div className="utilities">
            <button
              className="peers-key"
              aria-current={page === 'devices' ? 'page' : undefined}
              title={pages.devices.title}
              aria-label={pages.devices.title}
              onClick={() => navigate('devices')}
            >
              <Monitor size={17} />
              <span>{pages.devices.title}</span>
              <i className={online && !settings.paused ? 'connected' : ''} />
              {online}
            </button>
            <IconButton
              disabled={!!connectionError}
              label={settings.paused ? t('common:resume') : t('common:pause')}
              className={settings.paused ? 'resume-button' : ''}
              onClick={() =>
                execute(() =>
                  updateSyncSettingsMutation.mutateAsync([{ paused: !settings.paused }]),
                )
              }
            >
              {settings.paused ? <Play size={16} /> : <Pause size={16} />}
            </IconButton>
            <IconButton
              label={pages.settings.title}
              aria-current={page === 'settings' ? 'page' : undefined}
              onClick={() => navigate('settings')}
            >
              <Settings2 size={18} />
            </IconButton>
          </div>
        </header>
        <main
          className={`app-main ${clipboard ? 'app-main--clipboard' : ''} app-main--${page}`}
          ref={main}
        >
          <div className="main-inner" inert={!!connectionError} data-choosing={addressOpen}>
            {page !== 'terminal' && (
              <header className="page-header">
                <div className="page-title">
                  <h1 title={clipboard ? localName : undefined}>
                    {clipboard ? localName || pages.home.title : pages[page].title}
                  </h1>
                  {clipboard && !motionPreview && (
                    <HomeOverview onDevices={() => navigate('devices')} />
                  )}
                </div>
                {clipboard && !motionPreview && (
                  <ChoiceRail className="page-tabs" label={pages.home.title}>
                    <button
                      className="clipboard-key"
                      aria-pressed={page === 'home'}
                      onClick={() => navigate('home')}
                    >
                      <Clipboard size={15} />
                      {t('home:currentClipboard')}
                    </button>
                    <button
                      className="history-key"
                      aria-pressed={page === 'history'}
                      onClick={() => navigate('history')}
                    >
                      <History size={15} />
                      {pages.history.title}
                    </button>
                  </ChoiceRail>
                )}
                {clipboard && !motionPreview && (
                  <Companion
                    support={support}
                    inspecting={page === 'history' || addressOpen}
                    onSettings={() => navigate('settings')}
                  />
                )}
                {page === 'settings' && (
                  <span className="small muted">nooboard · {host.version ?? appVersion}</span>
                )}
              </header>
            )}
            <div className="page-content">
              <AddressBook.Provider value={{ inspect: setAddressOpen, support }}>
                <Outlet />
              </AddressBook.Provider>
            </div>
          </div>
        </main>
        <PairingPrompt />
        <UnpairedPrompt />
        <AuthenticationPrompt />
        <TerminalNotices />
        {footer}
      </div>
    </MotionConfig>
  );
}
