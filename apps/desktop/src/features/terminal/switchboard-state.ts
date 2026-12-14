import type { TerminalRunView, TerminalWorkspaceView } from '../../shared/types';
import { terminalKey } from './identity';

type Lines = Pick<TerminalWorkspaceView, 'dependencies' | 'runs'>;

// Dependencies reference command instances, not configuration IDs. Multiple
// instances of the same config may have different owners and stop independently.
export function connections({ runs, dependencies }: Lines) {
  const index = new Map(runs.map((run, i) => [terminalKey(run.target), i]));
  const links = new Map<string, { source: number; owner: number }>();
  for (const dep of dependencies) {
    if (!dep.runId) continue;
    const source = index.get(terminalKey({ kind: 'command', id: dep.runId }));
    const owner = index.get(terminalKey(dep.owner));
    if (source === undefined || owner === undefined || source === owner) continue;
    links.set(source + '-' + owner, { source, owner });
  }
  return [...links.values()];
}

export function runName(run: TerminalRunView, runs: readonly TerminalRunView[]) {
  // Reusing a title does not make separate shells interchangeable.
  return runs.some(
    (other) => other.name === run.name && terminalKey(other.target) !== terminalKey(run.target),
  )
    ? run.name + ' · ' + run.target.id.slice(0, 5)
    : run.name;
}

export function stopImpact(run: TerminalRunView, workspace: Lines) {
  if (run.target.kind !== 'command') return [];
  const key = terminalKey(run.target);
  return connections(workspace)
    .filter((link) => terminalKey(workspace.runs[link.source].target) === key)
    .map((link) => runName(workspace.runs[link.owner], workspace.runs));
}

export function runSignal(run: TerminalRunView, deps: Lines['dependencies']) {
  if (run.error || run.autoInputError) return 'attention';
  const gate = deps.find(
    (dep) => terminalKey(dep.owner) === terminalKey(run.target) && dep.gate !== 'released',
  );
  if (gate?.gate === 'failed') return 'attention';
  if (run.phase === 'stopping') return 'stopping';
  if (gate) return gate.gate;
  return run.phase;
}
