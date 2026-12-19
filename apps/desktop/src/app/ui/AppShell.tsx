import { useWorkspaceMotion } from '../../features/settings';
import { pendingTransferCount } from '../../features/transfers';
import { useConnection } from '../../shared/store';
import { useFeedback } from '../../shared/store/index';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useActionFeedback } from '../../shared/action-feedback';
import { useReconnectMutation } from '../../shared/queries/useReconnectMutation';
import { useAcknowledgeNavigationMutation } from '../../shared/queries/useAcknowledgeNavigationMutation';
import {
  AuthenticationPrompt,
  TerminalNotices,
  StationSignal,
  Lookout,
  useWorkbenchVisible,
} from '../../features/terminal/index';
import { Outlet, useNavigate, useRouterState } from '@tanstack/react-router';
import { useI18n } from '../../shared/i18n/react';
import { useEffect, useLayoutEffect, useState, useRef, type ReactNode } from 'react';
import { ChoiceRail } from '../../shared/ui/ChoiceRail';
import { MotionConfig } from 'motion/react';
import {
  Clipboard,
  TerminalSquare,
  BookOpen,
  History,
  Monitor,
  Settings2,
  ArrowLeftRight,
} from 'lucide-react';
import { Brand } from '../../shared/ui/Brand';
import {
  AddressBook,
  Companion,
  Grove,
  Stationery,
  HomeOverview,
  createSupport,
} from '../../features/home';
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
  sites: '/sites',
} as const;
type Page = keyof typeof paths;
const isClipboard = (page: Page) => page === 'home' || page === 'history';

const isRoom = (page: Page) => page === 'transfers' || page === 'sites';
const hasLiveScene = (page: Page) => isClipboard(page) || isRoom(page) || page === 'terminal';

export function AppShell({
  footer,
  motionPreview,
}: {
  footer?: ReactNode;
  motionPreview?: boolean;
}) {
  const acknowledgeNavigationMutation = useAcknowledgeNavigationMutation();
  const reconnectMutation = useReconnectMutation();

  const { t } = useI18n();
  const pages = {
    home: { title: t('home:clipboard'), icon: Clipboard },
    history: { title: t('common:history'), icon: History },
    transfers: { title: t('common:transfers'), icon: ArrowLeftRight },
    terminal: { title: t('terminal:title'), icon: TerminalSquare },
    sites: { title: t('sites:title'), icon: BookOpen },
    devices: { title: t('common:devices'), icon: Monitor },
    settings: { title: t('common:settings'), icon: Settings2 },
  };
  const localName = useSnapshot((s) => s.localDevice.deviceName);
  const online = useSnapshot((s) => s.peers.filter((peer) => peer.online).length);
  const pending = useSnapshot(pendingTransferCount);
  const viewTransition = useWorkspaceMotion();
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
  const { execute } = useActionFeedback([acknowledgeNavigationMutation, reconnectMutation]);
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
  const clipboard = isClipboard(page);
  const room = isRoom(page);
  const terminal = page === 'terminal';
  const workbench = useWorkbenchVisible();
  const station = terminal && !workbench;
  const liveScene = hasLiveScene(page);
  useLayoutEffect(() => {
    // A quick reversal can leave the outgoing snapshot over the live navigation.
    if (liveScene) document.activeViewTransition?.skipTransition();
  }, [liveScene]);
  const navigate = (next: Page) => {
    // The live control and scene move together. A WebKit snapshot can freeze
    // the selected segment until its slide has already finished.
    void routeNavigate({
      to: paths[next],
      viewTransition: viewTransition && !hasLiveScene(next),
    });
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
  const inspectingMotion = motionPreview && page === 'home';
  const grove = clipboard && !inspectingMotion;
  const showBird = (clipboard || room || station) && !inspectingMotion;
  // Load only on the first visit. The WebGL context then lives with the shell.
  const [visitedGrove, setVisitedGrove] = useState(showBird);
  useEffect(() => {
    if (showBird) setVisitedGrove(true);
  }, [showBird]);
  return (
    <MotionConfig reducedMotion={viewTransition ? 'never' : 'always'}>
      <div
        className="app-shell"
        data-space={inspectingMotion ? 'preview' : active}
        data-room={room || undefined}
        data-paused={settings.paused}
        data-working={terminal && workbench}
      >
        {grove && <Grove support={support} />}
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
            <ChoiceRail className="workspace-choices" glass>
              {(['home', 'transfers', 'terminal', 'sites'] as const).map((key) => {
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
                    {key === 'terminal' && <StationSignal />}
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
              type="button"
              className="peers-key"
              aria-current={page === 'devices' ? 'page' : undefined}
              title={pages.devices.title}
              aria-label={pages.devices.title}
              onClick={() => navigate('devices')}
            >
              <Monitor size={17} />
              <span>{pages.devices.title}</span>
            </button>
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
            <header className="page-header" aria-hidden={terminal || undefined}>
              <div className={room || terminal ? 'sr-only' : 'page-title'}>
                <h1 title={clipboard ? localName : undefined}>
                  {clipboard ? localName || pages.home.title : pages[page].title}
                </h1>
                {grove && <HomeOverview onDevices={() => navigate('devices')} />}
              </div>
              {grove && (
                <ChoiceRail className="page-tabs" label={pages.home.title}>
                  <button
                    className="clipboard-key"
                    aria-pressed={page === 'home'}
                    onClick={() => navigate('home')}
                  >
                    {t('home:currentClipboard')}
                  </button>
                  <button
                    className="history-key"
                    aria-pressed={page === 'history'}
                    onClick={() => navigate('history')}
                  >
                    {pages.history.title}
                  </button>
                </ChoiceRail>
              )}
              {room && (
                <div className="room-window" aria-hidden="true">
                  <div className="window-view">
                    <i />
                    <div />
                  </div>
                  <div className="window-frame" />
                </div>
              )}
              {terminal && <Lookout />}
              {(showBird || visitedGrove) && (
                <Companion
                  active={showBird}
                  support={support}
                  surface={
                    terminal
                      ? 'wire'
                      : room
                        ? 'sill'
                        : addressOpen
                          ? 'picker'
                          : page === 'history'
                            ? 'book'
                            : 'tree'
                  }
                  onSettings={() => navigate('settings')}
                />
              )}
              {page === 'settings' && (
                <span className="small muted">nooboard · {host.version ?? appVersion}</span>
              )}
            </header>
            <div className="page-content" ref={grove ? support.bindSheet : undefined}>
              {grove && <Stationery support={support} />}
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
