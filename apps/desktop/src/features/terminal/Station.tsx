import { ConfigurationPanel } from './ConfigurationPanel';
import { TerminalPanel } from './TerminalPanel';
import { RemoteFilesPanel } from './RemoteFilesPanel';
import { Switchboard } from './Switchboard';
import { useWorkbenchVisible } from './store';

export function Station() {
  const working = useWorkbenchVisible();
  return (
    <section className="terminal-page">
      <div className="station-board" inert={working}>
        <ConfigurationPanel />
        <Switchboard />
      </div>
      {working && (
        <div className="terminal-workbench">
          <TerminalPanel />
          <RemoteFilesPanel />
        </div>
      )}
    </section>
  );
}
