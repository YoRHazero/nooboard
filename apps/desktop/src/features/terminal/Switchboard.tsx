import { useState, useLayoutEffect, useRef, type CSSProperties } from 'react';
import { ArrowUpRight, Cable, Command, Plus, TerminalSquare, X } from 'lucide-react';
import { useI18n } from '../../shared/i18n/react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useActionFeedback } from '../../shared/action-feedback';
import { IconButton } from '../../shared/ui/controls';
import { useTerminalStore } from './store';
import { terminalKey } from './identity';
import { useStartLocalMutation } from './queries/useStartLocalMutation';
import { connections, runSignal, runName } from './switchboard-state';
import { StopRun } from './StopRun';

function useFailure() {
  const notice = useTerminalStore((s) => s.notice);
  return notice &&
    notice !== 'lagged' &&
    notice.kind !== 'file' &&
    (notice.result === 'failed' || notice.error)
    ? notice
    : null;
}

export function StationSignal() {
  const { t } = useI18n();
  const failed = useFailure();
  const signal = useSnapshot(({ terminal }) => {
    if (!terminal.runs.length) return null;
    if (
      terminal.runs.some((run) => run.error || run.autoInputError) ||
      terminal.dependencies.some((d) => d.gate === 'failed')
    )
      return 'attention';
    if (
      terminal.runs.some((run) => run.phase !== 'running') ||
      terminal.dependencies.some((d) => d.gate !== 'released')
    )
      return 'waiting';
    return 'running';
  });
  const state = failed ? 'attention' : signal;
  return state ? (
    <span
      className="station-signal"
      data-phase={state}
      title={t(`terminal:${state}`)}
      aria-hidden="true"
    />
  ) : null;
}

const icons = { terminal: TerminalSquare, ssh: TerminalSquare, tunnel: Cable, command: Command };

export function Switchboard() {
  const { t } = useI18n();
  const workspace = useSnapshot((s) => s.terminal);
  const { runs, configs, dependencies } = workspace;
  const select = useTerminalStore((s) => s.select);
  const clearConfig = useTerminalStore((s) => s.clearConfigSelection);
  const clearNotice = useTerminalStore((s) => s.clearNotice);
  const selectedConfig = useTerminalStore((s) => s.selectedConfig);
  const collapsed = useTerminalStore((s) => s.collapsed);
  const failed = useFailure();
  const startLocal = useStartLocalMutation();
  const { execute } = useActionFeedback([startLocal]);
  const local = () => void execute(() => startLocal.mutateAsync([t('terminal:localShell')]));
  const working = useTerminalStore((s) => s.workbench);
  const selected = useTerminalStore((s) => s.selected);
  const selectedRow = useRef<HTMLButtonElement>(null);
  const wasWorking = useRef(working);
  useLayoutEffect(() => {
    if (!working && wasWorking.current) {
      selectedRow.current?.focus({ preventScroll: true });
      selectedRow.current?.scrollIntoView({ block: 'nearest' });
    }
    wasWorking.current = working;
  }, [working]);
  const [hovered, hover] = useState<string>();
  const [focused, focus] = useState<string>();
  const attention = hovered ?? focused;
  const at = runs.findIndex((run) => terminalKey(run.target) === attention);
  const links = connections(workspace).filter(({ source, owner }) => source === at || owner === at);
  const related = new Set(links.flatMap(({ source, owner }) => [source, owner]));
  const busy = workspace.closing || startLocal.isPending;
  const empty = runs.length === 0;
  return (
    <section className="switchboard" aria-labelledby="station-title">
      <header className="station-head">
        <div className="station-title">
          <h1 id="station-title">{t('terminal:switchboard')}</h1>
          <div className="station-summary" role="status">
            <i data-on={!empty} />
            {empty ? t('terminal:standby') : t('terminal:liveLines', { count: runs.length })}
          </div>
        </div>
        {empty ? (
          <span className="station-grille" aria-hidden="true" />
        ) : (
          <button type="button" disabled={busy} className="station-local" onClick={local}>
            <Plus size={16} />
            {t('terminal:localShell')}
          </button>
        )}
      </header>
      {failed && (
        <div className="station-failure">
          <span>
            {t('terminal:instanceEnded', { name: failed.name })}
            {failed.error && ' · ' + failed.error}
          </span>
          <IconButton label={t('common:close')} onClick={clearNotice}>
            <X size={14} />
          </IconButton>
        </div>
      )}
      {empty ? (
        <div className="station-idle">
          <img src="/mascot/telegraph.webp" alt="" draggable={false} />
          <h2>{t('terminal:stationIdle')}</h2>
          <p>{t('terminal:stationHelp')}</p>
          <button type="button" disabled={busy} className="station-local" onClick={local}>
            <TerminalSquare size={18} />
            {t('terminal:newLocal')}
          </button>
        </div>
      ) : (
        <div className="station-lines">
          <ul className="station-rack">
            {runs.map((run, i) => {
              const key = terminalKey(run.target);
              const name = runName(run, runs);
              const Icon = icons[run.target.kind];
              const phase = runSignal(run, dependencies);
              const host =
                configs.find((c) => c.id === run.sshTarget)?.data.name ?? t('terminal:local');
              const forward = run.forward;
              const detail = forward
                ? forward.listenHost +
                  ':' +
                  forward.listenPort +
                  (forward.destinationHost
                    ? ' → ' + forward.destinationHost + ':' + forward.destinationPort
                    : ' · SOCKS')
                : run.address || host;
              const names = links
                .filter((link) => link.source === i || link.owner === i)
                .map((link) => runs[link.source === i ? link.owner : link.source].name);
              return (
                <li
                  key={key}
                  className="station-run"
                  data-phase={phase}
                  data-linked={related.has(i)}
                  data-selected={!!selectedConfig && run.configId === selectedConfig}
                  onMouseEnter={() => hover(key)}
                  onMouseLeave={() => hover(undefined)}
                  onFocus={() => focus(key)}
                  onBlur={() => focus(undefined)}
                >
                  <button
                    type="button"
                    className="run-nameplate"
                    ref={selected && terminalKey(selected) === key ? selectedRow : undefined}
                    onClick={() => {
                      clearConfig();
                      select(run.target);
                    }}
                    title={t('terminal:openRun', { name })}
                  >
                    <span className="line-jack" aria-hidden="true" />
                    <span className="line-caption">
                      <strong>{name}</strong>
                      <span className="line-detail" title={detail}>
                        <Icon size={13} />
                        <span>
                          {t(`terminal:${run.target.kind}`)} · {detail}
                        </span>
                      </span>
                    </span>
                    <span className="line-state">
                      <i />
                      {t(`terminal:${phase}`)}
                      {collapsed.includes(key) && <small>{t('terminal:minimized')}</small>}
                    </span>
                    <ArrowUpRight className="line-open" size={16} />
                  </button>
                  <StopRun run={run} />
                  {names.length > 0 && (
                    <span className="sr-only">
                      {t('terminal:linked', { names: names.join(', ') })}
                    </span>
                  )}
                </li>
              );
            })}
            {links.map(({ source, owner }) => (
              <li
                key={source + '-' + owner}
                aria-hidden="true"
                className="patch-lead"
                style={
                  {
                    '--start': Math.min(source, owner),
                    '--span': Math.abs(owner - source),
                  } as CSSProperties
                }
              >
                <svg viewBox="0 0 32 100" preserveAspectRatio="none">
                  <path
                    d="M32 0 C-6 0 -6 100 32 100"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="3"
                    vectorEffect="non-scaling-stroke"
                  />
                </svg>
              </li>
            ))}
          </ul>
        </div>
      )}
      <footer className="station-foot" aria-hidden="true">
        <i />
        <span />
        <i />
      </footer>
    </section>
  );
}
