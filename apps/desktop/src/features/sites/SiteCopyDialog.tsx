import { useState, type FormEvent } from 'react';
import type { HostedSite } from '../../shared/contracts.generated';
import { useI18n } from '../../shared/i18n/react';
import { errorText } from '../../shared/i18n/errors';
import { Dialog } from '../../shared/ui/Dialog';
import { Button } from '../../shared/ui/controls';
import { useSiteMutation } from './queries/useSiteMutation';

export function SiteCopyDialog({
  site,
  mode,
  onClose,
}: {
  site: HostedSite;
  mode: 'delete' | 'export';
  onClose(): void;
}) {
  const { t } = useI18n();
  const { send, pending, error } = useSiteMutation();
  const [folder, setFolder] = useState(site.name.replace(/[\\/:]/g, '-'));
  const deleting = mode === 'delete';
  const invalid =
    !deleting && (!folder.trim() || ['.', '..'].includes(folder.trim()) || /[\\/:]/.test(folder));
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (invalid || pending) return;
    const result = await send(
      deleting
        ? { type: 'delete', data: { site: site.id } }
        : { type: 'export', data: { site: site.id, folder: folder.trim() } },
      t(deleting ? 'sites:deleted' : 'sites:exported', { name: site.name }),
    );
    if (result) onClose();
  }
  return (
    <Dialog className="site-dialog" title={t(`sites:${mode}`)} onClose={onClose}>
      <form onSubmit={submit}>
        <p className="dialog-copy">
          {deleting ? t('sites:deleteHint', { name: site.name }) : t('sites:exportHint')}
        </p>
        {!deleting && (
          <label className="form-field">
            {t('sites:folder')}
            <input
              data-autofocus
              required
              value={folder}
              onChange={(e) => setFolder(e.target.value)}
            />
          </label>
        )}
        {(invalid || error) && (
          <p className="form-error">
            {invalid ? t('errors:siteFolder') : error && errorText(error)}
          </p>
        )}
        <div className="dialog-actions">
          <Button data-autofocus={deleting || undefined} onClick={onClose}>
            {t('common:cancel')}
          </Button>
          <Button
            type="submit"
            variant={deleting ? 'danger' : 'primary'}
            disabled={pending || invalid}
          >
            {pending ? t('common:wait') : deleting ? t('sites:delete') : t('sites:chooseParent')}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
