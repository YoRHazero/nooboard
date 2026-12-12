import { useActionFeedback } from '../../shared/action-feedback';
import { useReplaceHostMutation } from './queries/useReplaceHostMutation';
import { useEffect, useState } from 'react';
import type { TerminalHostKey } from '../../shared/types';
import { useI18n } from '../../shared/i18n/react';
import { Dialog } from '../../shared/ui/Dialog';
import { Button } from '../../shared/ui/controls';
async function fingerprint(value: TerminalHostKey) {
  const bytes = await crypto.subtle.digest('SHA-256', new Uint8Array(value.bytes));
  return 'SHA256:' + btoa(String.fromCharCode(...new Uint8Array(bytes))).replace(/=+$/, '');
}
export function HostKeyChange({
  changeId,
  target,
  address,
  previous,
  received,
  onClose,
}: {
  changeId: string;
  target: string;
  address: string;
  previous: TerminalHostKey;
  received: TerminalHostKey;
  onClose: () => void;
}) {
  const replaceHostMutation = useReplaceHostMutation();
  const { t } = useI18n();
  const { execute, pending } = useActionFeedback([replaceHostMutation]);
  const [keys, setKeys] = useState<[string, string] | null>(null);
  useEffect(() => {
    let active = true;
    void execute(async () => {
      const fingerprints = await Promise.all([fingerprint(previous), fingerprint(received)]);
      if (active) setKeys(fingerprints);
    });
    return () => {
      active = false;
    };
  }, [previous, received, execute]);
  return (
    <Dialog title={t('terminal:hostChanged')} onClose={onClose}>
      <div className="terminal-form">
        <strong>{target}</strong>
        <p className="mono terminal-break">{address}</p>
        <p>{t('terminal:replaceHint')}</p>
        <h3>{t('terminal:previousKey')}</h3>
        <p className="mono terminal-break">
          {previous.algorithm}
          <br />
          {keys?.[0]}
        </p>
        <h3>{t('terminal:receivedKey')}</h3>
        <p className="mono terminal-break">
          {received.algorithm}
          <br />
          {keys?.[1]}
        </p>
        <div className="dialog-actions">
          <Button onClick={onClose}>{t('common:cancel')}</Button>
          <Button
            variant="danger"
            disabled={!keys || pending}
            onClick={() =>
              execute(async () => {
                await replaceHostMutation.mutateAsync({ id: changeId });
                onClose();
              })
            }
          >
            {t('terminal:replaceKey')}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
