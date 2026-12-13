import { ClipboardPanel } from './ClipboardPanel';

export function Desk({
  onDevices,
  onTransfers,
}: {
  onDevices(): void;
  onTransfers(key?: string): void;
}) {
  return <ClipboardPanel inline onDevices={onDevices} onTransfers={onTransfers} />;
}
