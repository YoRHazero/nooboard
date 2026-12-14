import { expect, it } from 'vitest';
import { terminalFixture } from '../../preview/terminal';
import type { TerminalRunView } from '../../shared/types';
import { connections, runSignal, stopImpact } from './switchboard-state';

const run = (id: string, kind: 'tunnel' | 'command' | 'terminal'): TerminalRunView => ({
  target: { id, kind },
  name: id,
  phase: 'running',
  readyMarkerReceived: false,
});
const first = { ...run('first', 'command'), configId: 'setup' };
const other = { ...run('other', 'command'), configId: 'setup' };
const tunnel = run('port', 'tunnel');
const shell = run('remote', 'terminal');
const shared = {
  id: 'one',
  owner: tunnel.target,
  runId: first.target.id,
  commandId: 'setup',
  gate: 'released' as const,
};
const workspace = {
  ...terminalFixture(),
  runs: [first, tunnel, other, shell],
  dependencies: [
    shared,
    { ...shared, id: 'two', owner: shell.target },
    { ...shared, id: 'three', owner: shell.target },
  ],
};

it('patches each live consumer once to the specific command instance', () => {
  expect(connections(workspace)).toEqual([
    { source: 0, owner: 1 },
    { source: 0, owner: 3 },
  ]);
  expect(stopImpact(first, workspace)).toEqual(['port', 'remote']);
  expect(stopImpact(other, workspace)).toEqual([]);
  expect(stopImpact(shell, workspace)).toEqual([]);
  expect(connections({ ...workspace, runs: [other, tunnel, shell] })).toEqual([]);
});
it('shows a waiting gate only on the owner, and surfaces errors ahead of waiting', () => {
  const deps = [{ ...shared, gate: 'waitingForRelease' as const }];
  expect(runSignal(tunnel, deps)).toBe('waitingForRelease');
  expect(runSignal(first, deps)).toBe('running');
  expect(runSignal(tunnel, workspace.dependencies)).toBe('running');
  expect(runSignal({ ...tunnel, phase: 'stopping' }, deps)).toBe('stopping');
  expect(runSignal({ ...tunnel, error: 'offline' }, deps)).toBe('attention');
});
