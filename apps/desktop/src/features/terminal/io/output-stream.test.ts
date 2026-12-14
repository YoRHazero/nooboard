import { expect, it, vi } from 'vitest';
import type { TerminalRunView, TerminalTarget } from '../../../shared/types';
import type { Reply } from '../../../shared/contracts.generated';
import type { TerminalTransport } from '../../../shared/backend-contract';
import { terminalFixture } from '../../../preview/terminal';
import { createTerminalStore } from '../store';
import { TerminalStreams } from './output-stream';
import { TerminalBuffer } from './replay-buffer';
const run = (target: TerminalTarget): TerminalRunView => ({
  target,
  name: target.id,
  phase: 'running',
  readyMarkerReceived: false,
});
function pendingTransport() {
  let finish!: (reply: Reply) => void;
  let signal!: AbortSignal;
  const transport: TerminalTransport = {
    request: vi.fn(async (): Promise<Reply> => ({ type: 'done' })),
    open: vi.fn((_action, _receive, abort) => {
      signal = abort;
      return new Promise<Reply>((resolve) => {
        finish = resolve;
      });
    }),
  };
  return {
    transport,
    finish: (target: TerminalTarget) => finish({ type: 'terminalOpened', data: { target } }),
    aborted: () => signal.aborted,
  };
}
it('does not reveal a command or retain its stream when collapsed before its start reply arrives', async () => {
  const workspace = terminalFixture();
  const ui = createTerminalStore();
  const pending = pendingTransport();
  const io = new TerminalStreams(
    pending.transport,
    () => true,
    () => 64,
    ui,
    () => workspace,
  );
  const target: TerminalTarget = { kind: 'command', id: 'run' };
  const opening = io.start({ kind: 'command', id: 'config' });
  workspace.runs = [run(target)];
  io.reconcile(workspace);
  ui.getState().collapse(target, workspace);
  pending.finish(target);
  await opening;
  expect(ui.getState().selected).toBeNull();
  expect(ui.getState().collapsed).toContain('command:run');
  expect(io.buffer(target)).toBeUndefined();
  expect(pending.aborted()).toBe(true);
  expect(pending.transport.request).not.toHaveBeenCalled();
  io.dispose();
});
it('an attachment finishing late does not take focus from another terminal', async () => {
  const workspace = terminalFixture();
  const first: TerminalTarget = { kind: 'terminal', id: 'first' };
  const second: TerminalTarget = { kind: 'terminal', id: 'second' };
  workspace.runs = [run(first), run(second)];
  const ui = createTerminalStore();
  const pending = pendingTransport();
  const io = new TerminalStreams(
    pending.transport,
    () => true,
    () => 64,
    ui,
    () => workspace,
  );
  io.reconcile(workspace);
  ui.getState().select(first);
  const attaching = io.attach(first);
  ui.getState().select(second);
  pending.finish(first);
  await attaching;
  expect(ui.getState().selected).toEqual(second);
  expect(io.buffer(first)).toBeDefined();
  io.dispose();
  expect(pending.aborted()).toBe(true);
});
it('reveals a minimized Shared command when an explicit start reuses it', async () => {
  const workspace = terminalFixture();
  const target: TerminalTarget = { kind: 'command', id: 'existing' };
  workspace.runs = [run(target)];
  const ui = createTerminalStore();
  const pending = pendingTransport();
  const io = new TerminalStreams(
    pending.transport,
    () => true,
    () => 64,
    ui,
    () => workspace,
  );
  io.reconcile(workspace);
  ui.getState().collapse(target, workspace);

  const opening = io.start({ kind: 'command', id: 'config' }, 'shared');
  pending.finish(target);
  expect(await opening).toEqual(target);
  expect(ui.getState().selected).toEqual(target);
  expect(ui.getState().collapsed).not.toContain('command:existing');
  expect(io.buffer(target)).toBeDefined();
  io.dispose();
});
it('an ended event received before the start reply cannot resurrect an output subscription', async () => {
  const workspace = terminalFixture();
  const ui = createTerminalStore();
  const pending = pendingTransport();
  const io = new TerminalStreams(
    pending.transport,
    () => true,
    () => 64,
    ui,
    () => workspace,
  );
  const opening = io.startLocal('shell');
  const target: TerminalTarget = { kind: 'terminal', id: 'ended' };
  io.ended({ kind: target.kind, id: target.id, name: 'shell', result: 'exited', cleanup: [] });
  pending.finish(target);
  await opening;
  expect(io.buffer(target)).toBeUndefined();
  expect(ui.getState().pending).toEqual([]);
  expect(pending.aborted()).toBe(true);
  io.dispose();
});
it('waits for renderer consumption and keeps only the bounded replay window', async () => {
  const buffer = new TerminalBuffer('subscription', new AbortController(), () => 3);
  let release!: () => void;
  const observed = buffer.observe(
    () =>
      new Promise<void>((resolve) => {
        release = resolve;
      }),
  );
  let acknowledged = false;
  const received = buffer
    .accept({ type: 'data', data: { offset: '0', sequence: '1', bytes: [1, 2, 3, 4, 5] } })
    .then(() => {
      acknowledged = true;
    });
  await Promise.resolve();
  expect(acknowledged).toBe(false);
  release();
  await received;
  observed.unsubscribe();
  const replay = buffer.observe(() => {});
  expect([...replay.bytes]).toEqual([3, 4, 5]);
  expect(replay.offset).toBe(2n);
  buffer.dispose();
  expect(buffer.abort.signal.aborted).toBe(true);
});
it('resumes replay at a gap and replaces retained bytes on a discontinuous offset', async () => {
  const buffer = new TerminalBuffer('subscription', new AbortController(), () => 3);
  const start = 9_007_199_254_740_993n;
  await buffer.accept({ type: 'data', data: { sequence: '1', offset: '0', bytes: [0] } });
  await buffer.accept({ type: 'gap', data: { sequence: '2', offset: String(start) } });
  const gap = buffer.observe(() => {});
  expect(gap.offset).toBe(start);
  expect([...gap.bytes]).toEqual([]);
  gap.unsubscribe();

  await buffer.accept({
    type: 'data',
    data: { sequence: '3', offset: String(start), bytes: [1, 2] },
  });
  await buffer.accept({
    type: 'data',
    data: { sequence: '4', offset: String(start + 2n), bytes: [3, 4] },
  });
  const trimmed = buffer.observe(() => {});
  expect(trimmed.offset).toBe(start + 1n);
  expect([...trimmed.bytes]).toEqual([2, 3, 4]);
  trimmed.unsubscribe();

  await buffer.accept({
    type: 'data',
    data: { sequence: '5', offset: String(start + 8n), bytes: [5] },
  });
  await buffer.accept({ type: 'closed' });
  const replay = buffer.observe(() => {});
  expect(replay.offset).toBe(start + 8n);
  expect([...replay.bytes]).toEqual([5]);
  expect(replay.closed).toBe(true);
  buffer.dispose();
});

it.each(['snapshot', 'event'] as const)(
  'delivers trailing output after the %s signals exit',
  async (first) => {
    const workspace = terminalFixture();
    const target: TerminalTarget = { kind: 'command', id: 'fast' };
    workspace.runs = [run(target)];
    const ui = createTerminalStore();
    const pending = pendingTransport();
    const io = new TerminalStreams(
      pending.transport,
      () => true,
      () => 64,
      ui,
      () => workspace,
    );
    io.reconcile(workspace);
    const opening = io.attach(target);
    pending.finish(target);
    await opening;
    const buffer = io.buffer(target)!;
    const frames: string[] = [];
    buffer.observe((frame) => {
      frames.push(frame.type);
    });
    const exit = () =>
      io.ended({
        kind: target.kind,
        id: target.id,
        name: 'fast',
        result: 'succeeded',
        cleanup: [],
      });
    if (first === 'event') exit();
    workspace.runs = [];
    io.reconcile(workspace);
    if (first === 'snapshot') exit();
    expect(ui.getState().draining).toEqual(target);
    expect(pending.aborted()).toBe(false);
    await buffer.accept({ type: 'data', data: { sequence: '2', offset: '1', bytes: [42] } });
    await buffer.accept({ type: 'closed' });
    expect(frames).toEqual(['data', 'closed']);
    expect(ui.getState().draining).toBeNull();
    expect(io.buffer(target)).toBeUndefined();
    expect(pending.aborted()).toBe(true);
    io.dispose();
  },
);

it('releases an ended stream even if the output channel never closes', () => {
  vi.useFakeTimers();
  try {
    const buffer = new TerminalBuffer('lost', new AbortController(), () => 64);
    const done = vi.fn();
    buffer.drain(done);
    vi.runAllTimers();
    expect(done).toHaveBeenCalledOnce();
    expect(buffer.abort.signal.aborted).toBe(true);
  } finally {
    vi.useRealTimers();
  }
});

it('rebuilds the display without sending terminal replies twice after remount or reattach', () => {
  const workspace = terminalFixture();
  const target: TerminalTarget = { kind: 'command', id: 'running' };
  workspace.runs = [run(target)];
  const ui = createTerminalStore();
  const io = new TerminalStreams(
    undefined,
    () => true,
    () => 64,
    ui,
    () => workspace,
  );
  io.reconcile(workspace);
  const first = io.outputCursor(target);
  const query = new TextEncoder().encode('\x1b[6n');
  const offset = 9_007_199_254_740_993n;
  const replies = vi.fn();
  const rendered: number[] = [];
  const render = (chunk: Uint8Array) => {
    rendered.push(...chunk);
    if (!first.replaying) replies(chunk);
  };
  first.write(offset, query, render);
  ui.getState().collapse(target, workspace);
  ui.getState().select(target);
  const restored = io.outputCursor(target);
  expect(restored).toBe(first);
  restored.write(offset, query, render);
  expect(replies).toHaveBeenCalledTimes(1);
  rendered.length = 0;
  restored.write(offset, new Uint8Array([...query, ...query]), render);
  expect(rendered).toEqual([...query, ...query]);
  expect(replies).toHaveBeenCalledTimes(2);
  expect(replies).toHaveBeenLastCalledWith(query);
  io.reconcile({ ...workspace, runs: [] });
  expect(io.outputCursor(target)).not.toBe(first);
  io.dispose();
});

it('returns to the switchboard without closing the shell or losing output', async () => {
  const workspace = terminalFixture();
  const ui = createTerminalStore();
  const p = pendingTransport();
  const io = new TerminalStreams(
    p.transport,
    () => true,
    () => 64,
    ui,
    () => workspace,
  );
  const target: TerminalTarget = { kind: 'terminal', id: 'live' };
  const opening = io.startLocal('local');
  workspace.runs = [run(target)];
  io.reconcile(workspace);
  p.finish(target);
  await opening;
  expect(ui.getState().workbench).toBe(true);
  const buffer = io.buffer(target)!;
  ui.getState().showBoard();
  expect(ui.getState().workbench).toBe(false);
  expect(p.aborted()).toBe(false);
  await buffer.accept({ type: 'data', data: { sequence: '1', offset: '0', bytes: [65, 66] } });
  io.reconcile(workspace);
  expect(ui.getState().workbench).toBe(false);
  ui.getState().select(target);
  expect(ui.getState().workbench).toBe(true);
  expect(io.buffer(target)).toBe(buffer);
  expect([...buffer.observe(() => {}).bytes]).toEqual([65, 66]);
  expect(p.transport.request).not.toHaveBeenCalled();
  io.dispose();
});
it('keeps commands on the board and ignores late start replies after returning', async () => {
  const ui = createTerminalStore();
  const p = pendingTransport();
  const io = new TerminalStreams(
    p.transport,
    () => true,
    () => 64,
    ui,
    terminalFixture,
  );
  const opening = io.start({ kind: 'command', id: 'config' });
  const command: TerminalTarget = { kind: 'command', id: 'running' };
  p.finish(command);
  await opening;
  expect(ui.getState().workbench).toBe(false);
  ui.getState().select(command);
  const local = io.startLocal('local');
  ui.getState().showBoard();
  p.finish({ kind: 'terminal', id: 'reply' });
  await local;
  expect(ui.getState().workbench).toBe(false);
  expect(ui.getState().selected).toEqual(command);
  io.dispose();
});
