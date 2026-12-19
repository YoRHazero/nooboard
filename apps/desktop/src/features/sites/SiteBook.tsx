import { useState } from 'react';
import {
  ArrowUpRight,
  Copy,
  Ellipsis,
  FolderOutput,
  Pencil,
  Play,
  RefreshCw,
  Square,
  Trash2,
} from 'lucide-react';
import { toast } from 'sonner';
import type { HostedSite, SiteIssueKind } from '../../shared/contracts.generated';
import { useI18n } from '../../shared/i18n/react';
import { Button, IconButton } from '../../shared/ui/controls';
import { Menu } from '../../shared/ui/Menu';
import { Cover } from './Cover';
import { SiteEditor } from './SiteEditor';
import { SiteCopyDialog } from './SiteCopyDialog';
import { useSiteMutation } from './queries/useSiteMutation';

type DialogKind = 'edit' | 'redeploy' | 'export' | 'delete';

export function SiteBook({
  site,
  issues,
  ready,
  closing,
  importing,
}: {
  site: HostedSite;
  issues: SiteIssueKind[];
  ready: boolean;
  closing: boolean;
  importing: boolean;
}) {
  const { t, i18n } = useI18n();
  const [dialog, setDialog] = useState<DialogKind>();
  const { send, pending } = useSiteMutation();
  const { id, name, run } = site;
  const busy = !ready || pending || importing || !!run?.stopping;
  const invalid = issues.includes('InvalidDeployment');
  const switching = issues.includes('ActivationPending');
  const openDisabled = run ? !!run.stopping || closing || pending : busy || invalid;
  const open = () => send({ type: 'open', data: { site: id } });
  const close = () => setDialog(undefined);
  const date = new Date(Number(site.deployedAt)).toLocaleDateString(i18n.language);
  const deployed = t('sites:deployedAt', { date });
  async function copy(address: string) {
    try {
      await navigator.clipboard.writeText(address);
      toast.success(t('common:copied'));
    } catch {
      toast.error(t('errors:clipboard'));
    }
  }

  return (
    <li className="site-book">
      <button
        className="site-cover-link"
        aria-label={t('sites:openName', { name })}
        onClick={open}
        disabled={openDisabled}
      >
        <Cover id={id} />
      </button>
      <div className="site-details">
        <h3 title={name}>{name}</h3>
        <p title={deployed}>{site.description || deployed}</p>
        {run && !run.stopping ? (
          <button
            className="site-address"
            title={t('sites:copy', { address: run.address })}
            aria-label={t('sites:copy', { address: run.address })}
            onClick={() => copy(run.address)}
          >
            <i />
            <span className="sr-only">{t('sites:running')}</span>
            {new URL(run.address).host}
            <Copy size={12} />
          </button>
        ) : (
          <span className="site-inactive">
            <i />
            {run?.stopping ? t('sites:stopping') : t('sites:stopped')}
            {site.port && ` · ${site.port}`}
          </span>
        )}
        {issues.map((kind) => (
          <div className="site-issue" key={kind}>
            {t(`sites:issue${kind}`)}
          </div>
        ))}
        <div className="site-actions">
          <Button onClick={open} disabled={openDisabled}>
            {t('sites:open')}
            <ArrowUpRight size={14} />
          </Button>
          {run ? (
            <IconButton
              label={t('sites:stop')}
              disabled={closing || run.stopping || pending}
              onClick={() => send({ type: 'stop', data: { run: run.id } })}
            >
              <Square size={14} />
            </IconButton>
          ) : (
            <IconButton
              label={t('sites:start')}
              disabled={busy || invalid}
              onClick={() => send({ type: 'start', data: { site: id } })}
            >
              <Play size={15} />
            </IconButton>
          )}
          <Menu
            trigger={
              <IconButton label={t('sites:more', { name })} disabled={busy}>
                <Ellipsis size={18} />
              </IconButton>
            }
            actions={[
              {
                label: t('sites:edit'),
                icon: <Pencil size={15} />,
                onSelect: () => setDialog('edit'),
              },
              {
                label: t('sites:redeploy'),
                disabled: switching,
                icon: <RefreshCw size={15} />,
                onSelect: () => setDialog('redeploy'),
              },
              {
                label: t('sites:export'),
                icon: <FolderOutput size={15} />,
                disabled: invalid || switching,
                onSelect: () => setDialog('export'),
              },
              {
                label: t('sites:delete'),
                icon: <Trash2 size={15} />,
                danger: true,
                onSelect: () => setDialog('delete'),
              },
            ]}
          />
        </div>
      </div>
      {ready &&
        dialog &&
        (dialog === 'edit' || dialog === 'redeploy' ? (
          <SiteEditor mode={dialog} site={site} onClose={close} />
        ) : (
          <SiteCopyDialog mode={dialog} site={site} onClose={close} />
        ))}
    </li>
  );
}
