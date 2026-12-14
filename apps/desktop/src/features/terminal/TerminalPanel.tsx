import { useLayoutEffect, useRef } from 'react';
import { useTerminalStore } from './store/index';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useActionFeedback } from '../../shared/action-feedback';
import { useContinueMutation } from './queries/useContinueMutation';
import { useLifetimeMutation } from './queries/useLifetimeMutation';
import { useStartLocalMutation } from './queries/useStartLocalMutation';
import { Select, SelectItem } from '../../shared/ui/Select';
import { ArrowLeft, Cable, FolderOpen, Minus, Plus } from 'lucide-react';
import type { TerminalRunView } from '../../shared/types';
import { terminalKey } from './identity';
import { useI18n } from '../../shared/i18n/react';
import { Button, IconButton } from '../../shared/ui/controls';
import { TerminalView } from './TerminalView';
import { runName } from './switchboard-state';
import { StopRun } from './StopRun';
import './terminal.css';

export function TerminalPanel() {
  const startLocalMutation = useStartLocalMutation();
  const lifetimeMutation = useLifetimeMutation();
  const continueMutation = useContinueMutation();

  const workspace = useSnapshot((s) => s.terminal);
  const state = useTerminalStore((state) => state);
  const { t } = useI18n();
  const { execute } = useActionFeedback([startLocalMutation, lifetimeMutation, continueMutation]);
  const toggleFiles = useTerminalStore((state) => state.toggleFiles);
  const releaseReasons: Record<string, string> = {
    SuccessfulExit: t('terminal:successfulExit'),
    ReadyMarker: t('terminal:readyMarker'),
    ManualContinue: t('terminal:manualContinue'),
  };
  const collapsed = new Set(state.collapsed);
  const panels = workspace.runs.filter((r) => !collapsed.has(terminalKey(r.target)));

  const run: TerminalRunView | undefined = state.draining
    ? { target: state.draining, phase: 'stopping', name: '', readyMarkerReceived: false }
    : panels.find((r) => state.selected && terminalKey(r.target) === terminalKey(state.selected));
  const activeTab = useRef<HTMLDivElement>(null);
  const activeKey = run && terminalKey(run.target);
  useLayoutEffect(() => {
    const tab = activeTab.current;
    if (!tab?.parentElement) return;
    const reveal = () => tab.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    reveal();
    const size = new ResizeObserver(reveal);
    size.observe(tab.parentElement);
    return () => size.disconnect();
  }, [activeKey]);
  const local = () => execute(() => startLocalMutation.mutateAsync([t('terminal:localShell')]));
  return (
    <section className="terminal-stage" aria-label={t('terminal:active')}>
      <div className="workbench-head">
        <button
          className="station-back"
          type="button"
          onClick={state.showBoard}
          title={t('terminal:boardHint')}
        >
          <ArrowLeft size={16} />
          {t('terminal:switchboard')}
        </button>
        <div className="terminal-tabs" role="tablist" aria-label={t('terminal:active')}>
          {panels.map((item) => (
            <div
              className={`terminal-tab ${activeKey === terminalKey(item.target) ? 'is-selected' : ''}`}
              key={terminalKey(item.target)}
              ref={activeKey === terminalKey(item.target) ? activeTab : undefined}
            >
              <button
                role="tab"
                aria-selected={activeKey === terminalKey(item.target)}
                onClick={() => {
                  state.clearConfigSelection();
                  state.select(item.target);
                }}
              >
                <span className={`terminal-status terminal-status--${item.phase}`} />
                {runName(item, workspace.runs)}
              </button>
              <IconButton
                label={t('terminal:collapsePanel')}
                onClick={() => state.collapse(item.target, workspace)}
              >
                <Minus size={14} />
              </IconButton>
            </div>
          ))}
        </div>
        <IconButton label={t('terminal:newLocal')} disabled={workspace.closing} onClick={local}>
          <Plus size={16} />
        </IconButton>
      </div>
      {!run && (
        <div className="terminal-run-toolbar">
          <span className="small muted">{t('terminal:noSelection')}</span>
          <IconButton label={t('terminal:files')} disabled>
            <FolderOpen size={16} />
          </IconButton>
        </div>
      )}
      {run ? (
        <>
          <div className="terminal-run-toolbar">
            <span className="small muted">
              {t(`terminal:${run.phase}`)}
              {run.address ? ` · ${run.address}` : ''}
            </span>
            <div>
              {run.target.kind === 'command' && (
                <>
                  <Select
                    aria-label={t('terminal:lifetime')}
                    value={run.lifetime ?? 'independent'}
                    disabled={run.phase === 'stopping'}
                    onValueChange={(e) =>
                      execute(() =>
                        lifetimeMutation.mutateAsync({
                          id: run.target.id,
                          policy: e as 'independent' | 'dependent',
                        }),
                      )
                    }
                  >
                    <SelectItem value="independent">{t('terminal:independent')}</SelectItem>
                    <SelectItem value="dependent">{t('terminal:dependent')}</SelectItem>
                  </Select>
                </>
              )}
              {!state.draining && <StopRun key={activeKey} run={run} />}
              {run.target.kind === 'terminal' && run.sshTarget && (
                <IconButton
                  label={t('terminal:files')}
                  aria-pressed={state.filesOpen}
                  onClick={toggleFiles}
                >
                  <FolderOpen size={16} />
                </IconButton>
              )}
            </div>
          </div>
          <div className="work-dependencies">
            {workspace.dependencies
              .filter((dep) => terminalKey(dep.owner) === activeKey)
              .map((dep) => {
                const command =
                  dep.runId &&
                  workspace.runs.find(
                    ({ target }) => target.kind === 'command' && target.id === dep.runId,
                  );
                return (
                  <div className="terminal-dependency" key={dep.id}>
                    <span>
                      {workspace.configs.find((c) => c.id === dep.commandId)?.data.name} ·{' '}
                      {t(`terminal:${dep.gate}`)}
                      {dep.reason && ` · ${releaseReasons[dep.reason] ?? dep.reason}`}
                    </span>
                    <div>
                      {command && (
                        <Button variant="quiet" onClick={() => state.select(command.target)}>
                          {t('terminal:viewOutput')}
                        </Button>
                      )}
                      {dep.gate !== 'released' && dep.gate !== 'failed' && (
                        <Button
                          disabled={!command}
                          onClick={() =>
                            execute(() => continueMutation.mutateAsync({ id: dep.id }))
                          }
                        >
                          {t('terminal:continue')}
                        </Button>
                      )}
                    </div>
                  </div>
                );
              })}
          </div>
          {run.target.kind === 'tunnel' ? (
            <div className="terminal-tunnel">
              <Cable size={32} />
              <h2>{run.name}</h2>
              <code>
                {run.forward?.listenHost}:{run.forward?.listenPort}
                {run.forward?.destinationHost
                  ? ` → ${run.forward.destinationHost}:${run.forward.destinationPort}`
                  : ' · SOCKS'}
              </code>
              <p>{t('terminal:tunnelHint')}</p>
            </div>
          ) : (
            <TerminalView key={terminalKey(run.target)} target={run.target} />
          )}
        </>
      ) : (
        <div className="terminal-empty" role="status">
          {t('terminal:connecting')}
        </div>
      )}
    </section>
  );
}
