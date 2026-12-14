import { useState } from 'react';
import { Square } from 'lucide-react';
import { useActionFeedback } from '../../shared/action-feedback';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useI18n } from '../../shared/i18n/react';
import type { TerminalRunView } from '../../shared/types';
import { Dialog } from '../../shared/ui/Dialog';
import { IconButton, Button } from '../../shared/ui/controls';
import { useStopMutation } from './queries/useStopMutation';
import { stopImpact, runName } from './switchboard-state';

export function StopRun({ run }: { run: TerminalRunView }) {
  const { t } = useI18n();
  const workspace = useSnapshot((s) => s.terminal);
  const [confirm, setConfirm] = useState(false);
  const stop = useStopMutation();
  const { execute } = useActionFeedback([stop]);
  const name = t('terminal:stopNamed', { name: runName(run, workspace.runs) });
  const disabled = run.phase === 'stopping' || stop.isPending || workspace.closing;
  const submit = () =>
    void execute(async () => {
      await stop.mutateAsync({ target: run.target });
      setConfirm(false);
    });
  const affected = confirm ? stopImpact(run, workspace) : [];
  return (
    <>
      <IconButton
        className="station-stop"
        label={name}
        disabled={disabled}
        onClick={() =>
          stopImpact(run, workspace).length || run.target.kind === 'terminal'
            ? setConfirm(true)
            : submit()
        }
      >
        <Square size={13} strokeWidth={2.1} />
      </IconButton>
      {confirm && (
        <Dialog key={run.target.id} title={name} onClose={() => setConfirm(false)}>
          {affected.length ? (
            <>
              <p className="dialog-copy">{t('terminal:stopImpact')}</p>
              <ul className="stop-impact">
                {affected.map((label, i) => (
                  <li key={i}>{label}</li>
                ))}
              </ul>
            </>
          ) : (
            <p className="dialog-copy">{t('terminal:closeSession')}</p>
          )}
          <div className="dialog-actions">
            <Button onClick={() => setConfirm(false)}>{t('common:cancel')}</Button>
            <Button variant="danger" disabled={disabled} onClick={submit}>
              {t('terminal:stop')}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}
