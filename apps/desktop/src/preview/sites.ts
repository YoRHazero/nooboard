import type {
  HostedSite,
  SiteAction,
  SiteImport,
  SiteResult,
  SitesView,
} from '../shared/contracts.generated';
import { fail } from '../shared/i18n/errors';

// A scripted picker and in-memory deployments. No native paths, sockets or external tabs.
export class PreviewSites {
  private next = 10;
  private token?: string;
  private jobs = new Map<string, () => void>();

  constructor(
    private read: () => SitesView,
    private publish: () => void,
  ) {}

  reset() {
    this.token = undefined;
    for (const cancel of this.jobs.values()) cancel();
    this.jobs.clear();
  }

  private site(id: string) {
    const site = this.read().sites.find((s) => s.id === id);
    if (!site) throw fail('siteMissing');
    return site;
  }

  private start(site: HostedSite) {
    if (site.run) return;
    let port = site.port ?? 5211;
    while (this.read().sites.some((s) => s.id !== site.id && s.port === port)) port++;
    site.port = port;
    site.run = { id: 'run-' + this.next++, address: `http://127.0.0.1:${port}/`, stopping: false };
  }

  private async deploy(
    action: Extract<SiteAction, { type: 'create' | 'redeploy' }>,
  ): Promise<SiteResult> {
    const view = this.read();
    if (action.data.token !== this.token) throw fail('siteSelection');
    this.token = undefined;
    const site: HostedSite =
      action.type === 'create'
        ? { ...action.data.settings, id: 'book-' + this.next++, deployedAt: '0' }
        : this.site(action.data.site);
    if (view.operations.some((op) => op.site === site.id)) throw fail('siteBusy');
    const op: SiteImport = {
      id: 'op-' + this.next++,
      site: site.id,
      phase: 'Copying',
      copied: '0',
      total: '15728640',
    };
    view.operations.push(op);
    await new Promise<void>((resolve, reject) => {
      const finish = () => {
        clearInterval(timer);
        this.jobs.delete(op.id);
        view.operations = view.operations.filter((job) => job.id !== op.id);
      };
      const timer = setInterval(() => {
        op.copied = String(Number(op.copied) + 3145728);
        if (op.copied === op.total) {
          finish();
          resolve();
        } else this.publish();
      }, 300);
      this.jobs.set(op.id, () => {
        finish();
        reject(fail('siteCancelled'));
      });
      this.publish();
    });
    if (view !== this.read()) throw fail('siteCancelled');
    if (action.type === 'create') {
      if (site.port && view.sites.some((s) => s.port === site.port)) {
        this.publish();
        throw fail('portInUse');
      }
      view.sites.push(site);
      if (action.data.startNow) this.start(site);
    }
    site.deployedAt = String(Date.now());
    this.publish();
    return { type: 'changed', data: { site: site.id } };
  }

  async request(action: SiteAction): Promise<SiteResult> {
    const view = this.read();
    let changed: string | undefined;
    switch (action.type) {
      case 'pick':
        this.token = 'selection-' + this.next++;
        return {
          type: 'selected',
          data: {
            token: this.token,
            title: 'Statistical Learning',
            folder: 'dist',
            bytes: '15728640',
            files: '108',
            missing: [],
          },
        };
      case 'discard':
        if (action.data.token === this.token) this.token = undefined;
        return { type: 'done' };
      case 'create':
      case 'redeploy':
        return this.deploy(action);
      case 'cancel':
        this.jobs.get(action.data.operation)?.();
        break;
      case 'start':
      case 'open':
        this.start(this.site(action.data.site));
        break;
      case 'stop': {
        const site = view.sites.find((s) => s.run?.id === action.data.run);
        if (!site) throw fail('siteMissing');
        site.run = null;
        break;
      }
      case 'update': {
        const site = this.site(action.data.site);
        const settings = action.data.settings;
        if (site.run && (site.port !== settings.port || site.spa !== settings.spa))
          throw fail('siteBusy');
        if (settings.port && view.sites.some((s) => s.id !== site.id && s.port === settings.port))
          throw fail('portInUse');
        Object.assign(site, settings);
        changed = site.id;
        break;
      }
      case 'delete':
        changed = this.site(action.data.site).id;
        view.sites = view.sites.filter((s) => s.id !== changed);
        break;
      case 'retry':
        view.issues = [];
        view.availability = 'Ready';
        break;
      case 'export':
        this.site(action.data.site);
        return { type: 'done' };
    }
    this.publish();
    return changed ? { type: 'changed', data: { site: changed } } : { type: 'done' };
  }
}
