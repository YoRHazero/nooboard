import type { SiteIssueKind } from '../../shared/contracts.generated';
import { useState } from 'react';
import { Plus, Search, CircleAlert } from 'lucide-react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useI18n } from '../../shared/i18n/react';
import { Button } from '../../shared/ui/controls';
import { useSiteMutation } from './queries/useSiteMutation';
import { SiteBook } from './SiteBook';
import { SiteEditor } from './SiteEditor';
import { Cover } from './Cover';
import { ImportProgress } from './ImportProgress';
import './sites.css';
import './library.css';

export function SiteLibrary() {
  const { t } = useI18n();
  const { availability, sites, issues, operations, closing } = useSnapshot((s) => s.sites);
  const [search, setSearch] = useState('');
  const [adding, setAdding] = useState(false);
  const { send, pending } = useSiteMutation();
  const ready = availability === 'Ready' && !closing;
  const query = search.trim().toLowerCase();
  const matches = sites.filter((site) =>
    [site.name, site.description, site.port?.toString(), site.run?.address].some((value) =>
      value?.toLowerCase().includes(query),
    ),
  );
  const running = sites.filter((site) => site.run && !site.run.stopping).length;
  const notices = new Set<SiteIssueKind>();
  const siteIssues = new Map<string, SiteIssueKind[]>();
  const known = new Set(sites.map((site) => site.id));
  for (const { site, kind } of issues) {
    if (!site || !known.has(site)) notices.add(kind);
    else {
      const list = siteIssues.get(site) ?? [];
      if (!list.includes(kind)) list.push(kind);
      siteIssues.set(site, list);
    }
  }
  const retry =
    !closing &&
    availability !== 'Disabled' &&
    (!ready || issues.some(({ kind }) => kind === 'CleanupFailed' || kind === 'ActivationPending'));
  return (
    <>
      <button type="button" className="site-add" disabled={!ready} onClick={() => setAdding(true)}>
        <Plus size={18} />
        {t('sites:add')}
      </button>
      <section className="site-library">
        <div className="site-toolbar">
          <div>
            <h2>{t('sites:library')}</h2>
            {sites.length > 0 && <p>{t('sites:summary', { total: sites.length, running })}</p>}
          </div>
          {sites.length > 0 && (
            <label className="site-search">
              <Search size={15} />
              <input
                type="search"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder={t('sites:search')}
                aria-label={t('sites:search')}
              />
            </label>
          )}
        </div>
        <div className="site-updates">
          {(!ready || notices.size > 0 || retry) && (
            <div className="site-notice" role="status">
              <CircleAlert size={16} />
              <div>
                {closing
                  ? t('sites:closing')
                  : availability !== 'Ready' &&
                    !notices.size &&
                    t(`sites:unavailable${availability}`)}
                {[...notices].map((kind) => (
                  <p key={kind}>{t(`sites:issue${kind}`)}</p>
                ))}
                {ready &&
                  !notices.size &&
                  t(
                    issues.some((i) => i.kind === 'ActivationPending')
                      ? 'sites:issueActivationPending'
                      : 'sites:issueCleanupFailed',
                  )}
              </div>
              {retry && (
                <Button disabled={pending} onClick={() => send({ type: 'retry' })}>
                  {t('common:retry')}
                </Button>
              )}
            </div>
          )}
          {operations.map((operation) => (
            <ImportProgress
              key={operation.id}
              operation={operation}
              name={sites.find((s) => s.id === operation.site)?.name}
              closing={closing}
            />
          ))}
        </div>
        <div className="site-scroll">
          {matches.length > 0 ? (
            <ul className="site-shelves">
              {matches.map((site) => (
                <SiteBook
                  key={site.id}
                  site={site}
                  ready={ready}
                  closing={closing}
                  importing={operations.some((op) => op.site === site.id)}
                  issues={siteIssues.get(site.id) ?? []}
                />
              ))}
            </ul>
          ) : sites.length ? (
            <div className="empty-state">
              <Search size={25} />
              <h3>{t('sites:noMatch')}</h3>
              <Button onClick={() => setSearch('')}>{t('sites:clear')}</Button>
            </div>
          ) : (
            ready &&
            !operations.length && (
              <div className="site-welcome empty-state">
                <div className="site-stack">
                  <Cover id="1" />
                  <Cover id="2" />
                  <Cover id="0" />
                </div>
                <h3>{t('sites:empty')}</h3>
                <p>{t('sites:emptyHint')}</p>
              </div>
            )
          )}
        </div>
      </section>
      {adding && ready && (
        <SiteEditor mode="create" onClose={() => setAdding(false)} onDeploy={() => setSearch('')} />
      )}
    </>
  );
}
