import { PreviewSites } from './sites';
import { PreviewTerminal } from './terminal';
import type { BackendTransport, FileDrop, Session } from '../shared/backend-contract';
import type {
  Frame,
  Reply,
  Request,
  PeerConnectionState,
  SelectionItem,
} from '../shared/contracts.generated';
import { fail } from '../shared/i18n/errors';
import {
  examples,
  exampleReceived,
  exampleFileNames,
  examplePeer,
  nearbySample,
  snapshotFixture,
  hostFixture,
  historyFixture,
} from './scenarios/fixtures';
/** Scripted UI fixtures. Core owns transfer policy, retry, pairing security and retention. */
export class PreviewBackend implements BackendTransport {
  readonly mode = 'preview';
  private snapshot = snapshotFixture();
  private host = hostFixture();
  private history = historyFixture();
  private listeners = new Set<(frame: Frame) => void>();
  private timers = new Set<ReturnType<typeof setTimeout>>();
  private disposed = false;
  private sequence = 1;
  private parcel?: { token: string; items: SelectionItem[] };
  private dropped: SelectionItem[] = [];
  private initializedPreferences = false;
  constructor(private updatePreview: string | null = null) {
    if (updatePreview === 'ready' || updatePreview === 'failed') {
      const [major, minor, patch] = this.host.version.split('.');
      this.host.update = {
        version: `${major}.${minor}.${Number.parseInt(patch, 10) + 1}`,
        installing: false,
      };
    }
  }
  private sites = new PreviewSites(
    () => this.snapshot.sites,
    () => this.publish(),
  );
  readonly terminal = new PreviewTerminal(
    (workspace) => {
      this.snapshot.terminal = workspace;
      this.publish();
    },
    (frame) => {
      this.listeners.forEach((receive) => receive(frame));
    },
  );
  async onFileDrop(listener: (event: FileDrop) => void) {
    // Preview only needs names to lay out the tray. Never read the files.
    const drag = (event: DragEvent) => {
      if (!event.dataTransfer?.types.includes('Files')) return;
      event.preventDefault();
      const type = event.type === 'drop' ? 'drop' : 'over';
      if (type === 'drop') {
        const items = Array.from(event.dataTransfer.items).filter((item) => item.kind === 'file');
        this.dropped = Array.from(event.dataTransfer.files, (file, i) =>
          items[i]?.webkitGetAsEntry?.()?.isDirectory
            ? { kind: 'ZipFolder', name: file.name + '.zip' }
            : { kind: 'File', name: file.name },
        );
      }
      listener({
        type,
        x: event.clientX,
        y: event.clientY,
        paths: this.dropped.map((item) => item.name),
      });
    };
    const leave = (event: DragEvent) => {
      if (!event.relatedTarget) listener({ type: 'leave', x: 0, y: 0, paths: [] });
    };
    window.addEventListener('dragover', drag);
    window.addEventListener('drop', drag);
    window.addEventListener('dragleave', leave);
    return () => {
      window.removeEventListener('dragover', drag);
      window.removeEventListener('drop', drag);
      window.removeEventListener('dragleave', leave);
      this.dropped = [];
    };
  }
  async locale() {
    return typeof navigator === 'undefined' ? 'en' : navigator.language;
  }
  async setup() {
    return () => {};
  }
  async connect(receive: (frame: Frame) => void, signal: AbortSignal): Promise<Session> {
    this.ensureOpen();
    if (!signal.aborted) this.listeners.add(receive);
    const close = async () => {
      this.listeners.delete(receive);
      signal.removeEventListener('abort', close);
    };
    signal.addEventListener('abort', close, { once: true });
    return {
      initial: structuredClone({
        snapshot: this.snapshot,
        host: this.host,
        diagnostic: false,
      }),
      close,
    };
  }
  private ensureOpen() {
    if (this.disposed) throw fail('stopped');
  }
  private publish() {
    for (const peer of this.snapshot.peers) {
      peer.connectionAddress = peer.online
        ? (peer.connectionAddress ?? peer.settings.address ?? '192.168.1.64:24816')
        : null;
      peer.connectionState = peer.online
        ? this.snapshot.settings.paused || peer.paused
          ? 'paused'
          : 'connected'
        : this.snapshot.onboarding.nearby.some((device) => device.noobId === peer.noobId)
          ? peer.unpairedNotice
            ? 'unpaired'
            : 'unconnected'
          : 'offline';
    }
    this.snapshot.revision = String(BigInt(this.snapshot.revision) + 1n);
    for (const receive of this.listeners)
      receive({ type: 'snapshot', data: structuredClone(this.snapshot) });
  }
  private later(action: () => void) {
    const timer = setTimeout(() => {
      this.timers.delete(timer);
      if (!this.disposed) {
        action();
        this.publish();
      }
    }, 900);
    this.timers.add(timer);
  }
  private record(kind: 'Copied' | 'Received' | 'Sent', summary: string, source?: string) {
    const activity = {
      sequence: String(++this.sequence),
      kind,
      summary,
      source,
      deviceName: source ? examplePeer.deviceName : undefined,
      at: Date.now(),
    };
    this.snapshot.activities.unshift(activity);
    return activity;
  }
  async request(request: Request): Promise<Reply> {
    this.ensureOpen();
    switch (request.type) {
      case 'installUpdate':
        if (!this.host.update) throw fail('updateUnavailable');
        this.host.update.installing = true;
        this.publishHost();
        await new Promise((resolve) => setTimeout(resolve, 900));
        if (this.updatePreview === 'failed') {
          this.host.update.installing = false;
          this.publishHost();
          throw fail('updateInstall');
        }
        this.host.version = this.host.update.version;
        this.host.update = null;
        this.publishHost();
        return { type: 'done' };
      case 'sites':
        return { type: 'sites', data: await this.sites.request(request.data) };
      case 'terminal':
        return this.terminal.request(request.data.action);
      case 'hostPreferences':
        if (!this.initializedPreferences && request.data.legacyLanguage)
          this.host.language = request.data.legacyLanguage;
        this.initializedPreferences = true;
        this.host = {
          ...this.host,
          ...Object.fromEntries(Object.entries(request.data.patch).filter(([, v]) => v != null)),
          revision: this.host.revision + 1,
        };
        return { type: 'host', data: structuredClone(this.host) };
      case 'acknowledgeNavigation':
        this.host.navigation = null;
        break;
      case 'queryHistory': {
        const q = request.data.query;
        const rows = this.history.filter(
          (row) =>
            row.text.includes(q.contains) &&
            (q.source === 'all' || (q.source === 'local') === (row.source === 'local')),
        );
        return {
          type: 'history',
          data: {
            items: structuredClone(rows.slice(q.offset, q.offset + 32)),
            hasMore: q.offset + 32 < rows.length,
          },
        };
      }
      case 'copyHistory': {
        const row = this.history.find((row) => row.id === request.data.id);
        if (!row) throw fail('historyMissing');
        this.snapshot.current = {
          ...this.snapshot.current,
          kind: 'Text',
          text: row.text,
          files: [],
          source: row.source === 'local' ? null : row.source,
          revision: String(++this.sequence),
          copiedAt: Date.now(),
        };
        break;
      }
      case 'deleteHistory':
        this.history = this.history.filter((row) => row.id !== request.data.id);
        this.changedHistory();
        break;
      case 'clearHistory':
        this.history = [];
        this.changedHistory();
        break;
      case 'updateSyncSettings':
      case 'updateLocalDevice': {
        const patch = Object.fromEntries(
          Object.entries(request.data.patch).filter(([, v]) => v != null),
        );
        if (request.type === 'updateSyncSettings') Object.assign(this.snapshot.settings, patch);
        else {
          if (patch.deviceName != null)
            this.snapshot.localDevice.deviceName = String(patch.deviceName);
          if (patch.pairingPort != null)
            this.snapshot.localDevice.configuredPairingPort = Number(patch.pairingPort);
        }
        const revision = String(BigInt(this.snapshot.configuration.savedRevision) + 1n);
        this.snapshot.configuration = {
          savedRevision: revision,
          effectiveRevision: revision,
          restartRequired:
            this.snapshot.localDevice.configuredPairingPort !==
            this.snapshot.localDevice.pairingPort,
        };
        this.publish();
        return { type: 'saved', data: { revision } };
      }
      case 'selectTargets': {
        this.snapshot.manualTargets = [...request.data.targets];
        const revision = String(BigInt(this.snapshot.configuration.savedRevision) + 1n);
        this.snapshot.configuration = {
          ...this.snapshot.configuration,
          savedRevision: revision,
          effectiveRevision: revision,
        };
        this.publish();
        return { type: 'saved', data: { revision } };
      }
      case 'configurePeer': {
        const peer = this.snapshot.peers.find((p) => p.noobId === request.data.noobId);
        if (!peer) throw fail('offline');
        const patch = request.data.patch;
        if (patch.autoSend != null) peer.settings.autoSend = patch.autoSend;
        if (patch.address)
          peer.settings.address = patch.address.type === 'clear' ? null : patch.address.data;
        break;
      }
      case 'unpair':
        this.snapshot.peers = this.snapshot.peers.filter((p) => p.noobId !== request.data.noobId);
        this.snapshot.manualTargets = this.snapshot.manualTargets.filter(
          (id) => id !== request.data.noobId,
        );
        break;
      case 'sendCurrent': {
        if (
          request.data.session !== this.snapshot.session ||
          request.data.revision !== this.snapshot.current.revision
        )
          throw fail('clipboardChanged');
        const id = { session: this.snapshot.session, sequence: String(++this.sequence) };
        if (this.snapshot.settings.paused) throw fail('paused');
        if (!request.data.targets.length) throw fail('noTargets');
        this.snapshot.transfers.unshift({
          id,
          bytes: 64,
          automatic: false,
          targets: request.data.targets.map((noobId) => ({
            noobId,
            deviceName: this.snapshot.peers.find((p) => p.noobId === noobId)?.deviceName ?? noobId,
            state: 'Sending',
          })),
        });
        this.snapshot.activities.unshift({
          sequence: String(++this.sequence),
          kind: 'Sent',
          summary: this.snapshot.current.text ?? exampleFileNames.join(', '),
          at: Date.now(),
          messageId: id,
        });
        this.later(() => {
          const transfer = this.snapshot.transfers.find((t) => t.id.sequence === id.sequence);
          transfer?.targets.forEach((target) => {
            const peer = this.snapshot.peers.find((p) => p.noobId === target.noobId);
            target.state = !peer?.online ? 'Offline' : peer.accepting ? 'Applied' : 'Rejected';
          });
        });
        this.publish();
        return { type: 'sent', data: id };
      }
      case 'selectFiles': {
        const items: SelectionItem[] = request.data.dropped
          ? this.dropped
          : exampleFileNames.map((name) => ({ name, kind: 'File' }));
        this.dropped = [];
        if (!items.length || items.length > 256) throw fail('invalidSelection');
        this.parcel = { token: String(++this.sequence), items };
        return { type: 'selection', data: this.parcel };
      }
      case 'discardFiles':
        if (request.data.token === this.parcel?.token) this.parcel = undefined;
        return { type: 'done' };
      case 'openReceiveDirectory':
        return { type: 'done' };
      case 'sendFiles': {
        if (request.data.token !== this.parcel?.token) throw fail('invalidSelection');
        const { items } = this.parcel;
        const names = items.map((item) => item.name);
        const packing = items.some((item) => item.kind === 'ZipFolder');
        this.parcel = undefined;
        const id = { session: this.snapshot.session, sequence: String(++this.sequence) };
        const at = Date.now();
        for (const peer of this.snapshot.peers.filter((p) =>
          request.data.targets.includes(p.noobId),
        )) {
          const key = `package-${id.sequence}-${peer.noobId}`;
          this.snapshot.contentTransfers.unshift({
            id,
            key,
            at,
            kind: 'Files',
            names,
            peer: peer.noobId,
            deviceName: peer.deviceName,
            incoming: false,
            stage: packing ? 'Preparing' : 'Sending',
            packing: packing ? { files: 0, bytes: 0 } : undefined,
            completedBytes: packing ? 0 : 512,
            totalBytes: packing ? 0 : 2048,
            savedPaths: [],
          });
          const find = () => this.snapshot.contentTransfers.find((t) => t.key === key);
          const finish = () => {
            const job = find();
            if (!job || job.stage !== 'Sending') return;
            job.stage = peer.online && peer.accepting ? 'Completed' : 'Failed';
            if (job.stage === 'Completed') job.completedBytes = job.totalBytes;
            else job.error = peer.online ? 'Denied' : 'Offline';
          };
          if (!packing) this.later(finish);
          else
            this.later(() => {
              const job = find();
              if (job?.stage !== 'Preparing') return;
              job.packing = { files: 8, bytes: 16384 };
              this.later(() => {
                if (job.stage !== 'Preparing') return;
                delete job.packing;
                job.stage = 'Sending';
                job.completedBytes = 512;
                job.totalBytes = 2048;
                this.later(finish);
              });
            });
        }
        break;
      }
      case 'selectReceiveDirectory':
        this.snapshot.settings.receiveDirectory = '/Downloads/Nooboard';
        break;
      case 'cancelTransfer': {
        const task = this.snapshot.contentTransfers.find((t) => t.key === request.data.key);
        if (task) {
          task.stage = 'Cancelled';
          delete task.packing;
        }
        break;
      }
      case 'copyReceived':
        break;
      case 'discover':
        this.snapshot.onboarding.nearby = [
          {
            key: 'nearby-example',
            noobId: nearbySample.noobId,
            deviceName: nearbySample.deviceName,
            syncPort: 24816,
            addresses: ['192.168.1.64:24817'],
          },
        ];
        break;
      case 'beginPairing': {
        const target =
          this.snapshot.peers.find((p) => p.noobId === request.data.expected) ?? nearbySample;
        this.snapshot.onboarding.session = {
          id: 'pairing-example',
          stage: 'EnteringCode',
          incoming: false,
          noobId: target.noobId,
          deviceName: target.deviceName,
          attemptsLeft: 3,
          expiresAt: Date.now() + 120_000,
        };
        break;
      }
      case 'acceptPairing':
        if (this.snapshot.onboarding.session)
          Object.assign(this.snapshot.onboarding.session, {
            stage: 'ShowingCode',
            code: '12345678',
            expiresAt: Date.now() + 120_000,
          });
        break;
      case 'pairingCode': {
        if (this.snapshot.onboarding.session) this.snapshot.onboarding.session.stage = 'Completed';
        const existing = this.snapshot.peers.find(
          (p) => p.noobId === this.snapshot.onboarding.session?.noobId,
        );
        if (existing)
          Object.assign(existing, {
            online: true,
            accepting: true,
            paused: false,
            unpairedNotice: null,
          });
        else
          this.snapshot.peers.push({
            ...nearbySample,
            settings: { address: null, autoSend: false },
            connectionState: 'connected',
            connectionAddress: '192.168.1.64:24816',
            savedAddress: '192.168.1.64:24816',
            paused: false,
            unpairedNotice: null,
            online: true,
            accepting: true,
          });
        break;
      }
      case 'dismissPairing':
        this.snapshot.onboarding.session = null;
        break;
      case 'probe':
        if (request.data.action === 'copy') await this.sampleCopy();
        else if (request.data.action === 'receive') await this.sampleReceive();
        else await this.sampleFiles();
        return { type: 'done' };
      default: {
        const exhaustive: never = request;
        throw new Error(`Unsupported preview request: ${exhaustive}`);
      }
    }
    this.publish();
    return { type: 'done' };
  }
  private changedHistory() {
    this.snapshot.historyRevision = String(BigInt(this.snapshot.historyRevision) + 1n);
  }
  private publishHost() {
    this.host.revision++;
    for (const receive of this.listeners)
      receive({ type: 'host', data: structuredClone(this.host) });
  }
  async sampleCopy() {
    this.ensureOpen();
    const text = examples[this.sequence % examples.length];
    const activity = this.record('Copied', text.split('\n')[0]);
    this.snapshot.current = {
      revision: activity.sequence,
      kind: 'Text',
      text,
      files: [],
      source: null,
      copiedAt: activity.at,
    };
    this.history.unshift({
      id: String(1000 + Number(activity.sequence)),
      text,
      source: 'local',
      copiedAt: activity.at,
    });
    this.changedHistory();
    this.publish();
  }
  async sampleReceive(noobId = examplePeer.noobId) {
    this.ensureOpen();
    const text = exampleReceived;
    const activity = this.record('Received', text, noobId);
    this.snapshot.current = {
      revision: activity.sequence,
      kind: 'Text',
      text,
      files: [],
      source: noobId,
      copiedAt: activity.at,
    };
    this.history.unshift({
      id: String(1000 + Number(activity.sequence)),
      text,
      source: noobId,
      copiedAt: activity.at,
    });
    this.changedHistory();
    this.publish();
  }
  async sampleFiles() {
    this.ensureOpen();
    const id = { session: this.snapshot.session, sequence: String(++this.sequence) };
    this.snapshot.contentTransfers.unshift({
      key: `fixture-${id.sequence}`,
      id,
      peer: examplePeer.noobId,
      deviceName: examplePeer.deviceName,
      incoming: true,
      kind: 'Files',
      names: [...exampleFileNames],
      at: Date.now(),
      stage: 'Receiving',
      completedBytes: 512,
      totalBytes: 1024,
      savedPaths: [],
    });
    this.snapshot.activities.unshift({
      sequence: String(++this.sequence),
      kind: 'Received',
      summary: exampleFileNames.join(', '),
      source: examplePeer.noobId,
      deviceName: examplePeer.deviceName,
      contentTask: `fixture-${id.sequence}`,
      contentNode: 'started',
      contentStage: 'Receiving',
      at: Date.now(),
    });
    this.later(() => {
      const task = this.snapshot.contentTransfers.find((t) => t.id.sequence === id.sequence);
      if (task?.stage === 'Receiving') {
        this.snapshot.activities.unshift({
          sequence: String(++this.sequence),
          kind: 'Received',
          summary: exampleFileNames.join(', '),
          source: examplePeer.noobId,
          deviceName: examplePeer.deviceName,
          contentTask: task.key,
          contentNode: 'finished',
          contentStage: 'Completed',
          at: Date.now(),
        });
        Object.assign(task, {
          stage: 'Completed',
          completedBytes: 1024,
          savedPaths: exampleFileNames.map((name) => `/Downloads/Nooboard/${name}`),
        });
      }
    });
    this.publish();
  }
  async toggleConnection(noobId = examplePeer.noobId) {
    const p = this.snapshot.peers.find((p) => p.noobId === noobId);
    if (p) p.online = !p.online;
    this.publish();
  }
  async setPeerState(noobId: string, state: PeerConnectionState) {
    const peer = this.snapshot.peers.find((p) => p.noobId === noobId);
    if (!peer) return;
    this.snapshot.onboarding.nearby = this.snapshot.onboarding.nearby.filter(
      (p) => p.noobId !== noobId,
    );
    if (state !== 'offline')
      this.snapshot.onboarding.nearby.push({
        key: noobId,
        noobId,
        deviceName: peer.deviceName,
        addresses: ['192.168.1.38:24817'],
        syncPort: 24816,
      });
    peer.online = state === 'connected' || state === 'paused';
    peer.paused = state === 'paused';
    peer.accepting = state === 'connected';
    peer.unpairedNotice = state === 'unpaired' ? String(++this.sequence) : null;
    this.publish();
  }
  async toggleAccepting(noobId: string) {
    const p = this.snapshot.peers.find((p) => p.noobId === noobId);
    if (p) p.accepting = !p.accepting;
    this.publish();
  }
  async reset() {
    this.ensureOpen();
    this.clearTimers();
    this.sites.reset();
    this.snapshot = snapshotFixture();
    this.terminal.reset();
    this.history = historyFixture();
    this.sequence = 1;
    this.publish();
  }
  private clearTimers() {
    this.timers.forEach(clearTimeout);
    this.timers.clear();
  }
  dispose() {
    this.disposed = true;
    this.terminal.dispose();
    this.sites.reset();
    this.clearTimers();
    this.listeners.clear();
  }
}
export type PreviewControls = Pick<
  PreviewBackend,
  | 'sampleCopy'
  | 'sampleReceive'
  | 'sampleFiles'
  | 'toggleConnection'
  | 'setPeerState'
  | 'toggleAccepting'
  | 'reset'
>;
