import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SiteAction, SiteSettings, SitesView } from '../shared/contracts.generated';
import { PreviewBackend } from './backend';

const settings: SiteSettings = { name: 'Bayes', description: '', spa: true, autoStart: false };

describe('Sites preview over the desktop protocol', () => {
  let backend: PreviewBackend;
  let view: SitesView;
  beforeEach(async () => {
    vi.useFakeTimers();
    backend = new PreviewBackend();
    const session = await backend.connect((frame) => {
      if (frame.type === 'snapshot') view = frame.data.sites;
    }, new AbortController().signal);
    view = session.initial.snapshot.sites;
  });
  afterEach(() => {
    backend.dispose();
    vi.useRealTimers();
  });

  async function request(data: SiteAction) {
    const result = await backend.request({ type: 'sites', data });
    if (result.type !== 'sites') throw new Error('Expected site response');
    return result.data;
  }
  async function pick() {
    const result = await request({ type: 'pick' });
    if (result.type !== 'selected') throw new Error('Expected a selection');
    return result.data.token;
  }
  const create = (token: string) =>
    request({ type: 'create', data: { token, settings, startNow: false } });

  it('consumes native selections once, independently of discarded older selections', async () => {
    const old = await pick();
    const token = await pick();
    await request({ type: 'discard', data: { token: old } });
    await expect(create(old)).rejects.toMatchObject({ problem: { code: 'siteSelection' } });
    const task = create(token);
    expect(view.operations).toHaveLength(1);
    expect(view.sites.some((s) => s.name === settings.name)).toBe(false);
    await vi.advanceTimersByTimeAsync(1600);
    await expect(task).resolves.toMatchObject({ type: 'changed' });
    expect(view.operations).toEqual([]);
    expect(view.sites.at(-1)?.run).toBeFalsy();
    await expect(create(token)).rejects.toMatchObject({ problem: { code: 'siteSelection' } });
  });

  it('cancels a replacement without losing the live listener or published timestamp', async () => {
    const book = view.sites[0];
    const task = request({ type: 'redeploy', data: { token: await pick(), site: book.id } });
    const cancelled = expect(task).rejects.toMatchObject({ problem: { code: 'siteCancelled' } });
    await vi.advanceTimersByTimeAsync(400);
    expect(Number(view.operations[0].copied)).toBeGreaterThan(0);
    await request({ type: 'cancel', data: { operation: view.operations[0].id } });
    await cancelled;
    await vi.runAllTimersAsync();
    expect(view.sites[0]).toEqual(book);
    expect(view.operations).toEqual([]);
  });

  it('opens stopped sites and preserves the address on redeploy', async () => {
    const book = view.sites[1];
    const site = book.id;
    await request({ type: 'open', data: { site } });
    const run = view.sites[1].run!;
    expect(run.address).toBe(`http://127.0.0.1:${book.port}/`);
    const replacing = request({ type: 'redeploy', data: { site, token: await pick() } });
    await vi.runAllTimersAsync();
    await replacing;
    expect(view.sites[1].deployedAt).not.toBe(book.deployedAt);
    expect(view.sites[1].run).toEqual(run);
    await request({ type: 'stop', data: { run: run.id } });
    await expect(
      request({
        type: 'update',
        data: { site, settings: { ...settings, port: view.sites[0].port } },
      }),
    ).rejects.toMatchObject({ problem: { code: 'portInUse' } });
    await request({ type: 'delete', data: { site } });
    expect(view.sites.some((s) => s.id === site)).toBe(false);
  });

  it('never publishes a cancelled import into a reset session', async () => {
    const cancelled = expect(create(await pick())).rejects.toMatchObject({
      problem: { code: 'siteCancelled' },
    });
    await backend.reset();
    await cancelled;
    expect(vi.getTimerCount()).toBe(0);
    expect(view.operations).toEqual([]);
    expect(view.sites.some((s) => s.name === settings.name)).toBe(false);
  });
});
