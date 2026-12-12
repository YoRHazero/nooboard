import { Desk, HomeOverview, HomeStage } from '../features/home';
interface Props {
  onDevices(): void;
  onSettings(): void;
  onTransfers(key?: string): void;
  motionPreview?: boolean;
}
export function HomePage(props: Props) {
  if (!props.motionPreview) return <Desk {...props} />;
  return (
    <div className="home-page">
      <HomeOverview onDevices={props.onDevices} />
      <HomeStage {...props} />
    </div>
  );
}
