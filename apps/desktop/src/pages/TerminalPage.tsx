import { ConfigurationPanel, TerminalPanel, RemoteFilesPanel } from '../features/terminal';
export function TerminalPage() {
  return (
    <section className="terminal-page">
      <ConfigurationPanel />
      <div className="terminal-workbench">
        <TerminalPanel />
        <RemoteFilesPanel />
      </div>
    </section>
  );
}
