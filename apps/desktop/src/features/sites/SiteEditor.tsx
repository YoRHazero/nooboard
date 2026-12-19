import { useEffect, useRef, useState, type FormEvent } from 'react';
import { FolderOpen } from 'lucide-react';
import type { HostedSite, SiteSource } from '../../shared/contracts.generated';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useI18n } from '../../shared/i18n/react';
import { errorText } from '../../shared/i18n/errors';
import { Dialog } from '../../shared/ui/Dialog';
import { Button, Toggle } from '../../shared/ui/controls';
import { byteLabel } from '../../shared/ui/text';
import { discardSelection, useSiteMutation } from './queries/useSiteMutation';

type Props = { onClose(): void } & (
  | { mode: 'create'; site?: never; onDeploy(): void }
  | { mode: 'edit' | 'redeploy'; site: HostedSite }
);

export function SiteEditor(props: Props) {
  const { mode, site, onClose } = props;
  const { t } = useI18n();
  const { send, pending, error } = useSiteMutation();
  const [source, setSource] = useState<SiteSource>();
  const [name, setName] = useState(site?.name ?? '');
  const [description, setDescription] = useState(site?.description ?? '');
  const [port, setPort] = useState(site?.port?.toString() ?? '');
  const [spa, setSpa] = useState(site?.spa ?? false);
  const [autoStart, setAutoStart] = useState(site?.autoStart ?? false);
  const [startNow, setStartNow] = useState(true);
  const locked = !!site?.run;
  const invalidPort = !!port && (!/^\d+$/.test(port) || Number(port) < 1 || Number(port) > 65535);
  const reserved = useSnapshot((s) =>
    s.sites.sites.some((other) => other.id !== site?.id && other.port === Number(port)),
  );
  const invalid =
    pending ||
    (mode !== 'edit' && !source) ||
    (mode !== 'redeploy' && (!name.trim() || invalidPort || reserved));
  const selection = useRef<{ token?: string; active: boolean }>({ active: true });
  useEffect(() => {
    const current = selection.current;
    current.active = true;
    return () => {
      current.active = false;
      if (current.token) discardSelection(current.token);
    };
  }, []);

  async function choose() {
    const result = await send({ type: 'pick' });
    if (result?.type !== 'selected') return;
    const next = result.data;
    if (!selection.current.active) return discardSelection(next.token);
    selection.current.token = next.token;
    setSource(next);
    if (!name || name === (source?.title || source?.folder)) setName(next.title || next.folder);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (invalid) return;
    const settings = {
      name: name.trim(),
      description: description.trim(),
      port: port ? Number(port) : null,
      spa,
      autoStart,
    };
    if (mode === 'edit') {
      if (
        await send(
          { type: 'update', data: { site: site.id, settings } },
          t('sites:saved', { name: settings.name }),
        )
      )
        onClose();
      return;
    }
    if (!source) return;
    // The token now belongs to the request. Deployment progress outlives this dialog.
    selection.current.token = undefined;
    const { token } = source;
    if (mode === 'create') {
      void send(
        { type: 'create', data: { settings, token, startNow } },
        t('sites:deployed', { name: settings.name }),
      );
      props.onDeploy();
    } else {
      void send(
        { type: 'redeploy', data: { site: site.id, token } },
        t('sites:deployed', { name: site.name }),
      );
    }
    onClose();
  }

  return (
    <Dialog
      className="site-dialog"
      title={mode === 'create' ? t('sites:add') : t(`sites:${mode}`)}
      onClose={onClose}
    >
      <form onSubmit={submit}>
        {mode !== 'edit' && (
          <>
            <p className="dialog-copy">
              {mode === 'redeploy'
                ? t('sites:replaceHint', { name: site.name })
                : t('sites:sourceHint')}
            </p>
            <button
              type="button"
              data-autofocus
              className="site-source"
              onClick={choose}
              disabled={pending}
            >
              <FolderOpen size={19} />
              {source ? (
                <>
                  <span>
                    <strong>{source.folder}</strong>
                    <small>
                      {t('sites:sourceSize', {
                        count: Number(source.files),
                        size: byteLabel(Number(source.bytes)),
                      })}
                    </small>
                  </span>
                  {pending ? t('common:wait') : t('sites:change')}
                </>
              ) : pending ? (
                t('common:wait')
              ) : (
                t('sites:choose')
              )}
            </button>
            {!!source?.missing.length && (
              <details className="site-issue">
                <summary>{t('sites:missing')}</summary>
                {source.missing.map((path, index) => (
                  <p key={index}>{path}</p>
                ))}
              </details>
            )}
          </>
        )}
        {mode !== 'redeploy' && (
          <>
            <div className="site-fields">
              <label className="form-field">
                {t('sites:name')}
                <input
                  data-autofocus={mode === 'edit' || undefined}
                  required
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
              <label className="form-field">
                {t('sites:port')}
                <input
                  inputMode="numeric"
                  value={port}
                  placeholder={t('common:automatic')}
                  disabled={locked}
                  aria-invalid={invalidPort || reserved}
                  onChange={(e) => setPort(e.target.value)}
                />
              </label>
            </div>
            <p className={invalidPort || reserved ? 'form-error' : 'field-note'}>
              {reserved
                ? t('errors:portInUse')
                : invalidPort
                  ? t('sites:portInvalid')
                  : locked
                    ? t('sites:locked')
                    : t('sites:portHint')}
            </p>
            <label className="form-field">
              {t('sites:description')}
              <input value={description} onChange={(e) => setDescription(e.target.value)} />
            </label>
            <div className="site-option">
              <div>
                {t('sites:spa')}
                <p>{t('sites:spaHint')}</p>
              </div>
              <Toggle disabled={locked} label={t('sites:spa')} checked={spa} onChange={setSpa} />
            </div>
            <div className="site-option">
              {t('sites:auto')}
              <Toggle label={t('sites:auto')} checked={autoStart} onChange={setAutoStart} />
            </div>
            {mode === 'create' && (
              <div className="site-option">
                {t('sites:startNow')}
                <Toggle label={t('sites:startNow')} checked={startNow} onChange={setStartNow} />
              </div>
            )}
          </>
        )}
        {error && (
          <p className="form-error" role="alert">
            {errorText(error)}
          </p>
        )}
        <div className="dialog-actions">
          <Button onClick={onClose}>{t('common:cancel')}</Button>
          <Button variant="primary" type="submit" disabled={invalid}>
            {mode === 'edit'
              ? t('common:save')
              : mode === 'create'
                ? t('sites:deploy')
                : t('sites:redeploy')}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
