import type { Clip } from './motions';

export const duration: Record<Clip, number> = {
  idle: 5,
  offline: 6,
  paused: 0.6,
  curious: 0.84,
  hop: 0.72,
  capture: 0.68,
  send: 1.05,
  receive_text: 1.08,
  receive_file: 0.95,
  success: 0.56,
  error: 0.86,
  resume: 0.58,
};
const clamp = (value: number) => Math.max(0, Math.min(value, 1));
const pulse = (p: number) => Math.sin(Math.PI * clamp(p)) ** 2;
function ease(value: number) {
  const t = clamp(value);
  return t * t * (3 - 2 * t);
}

// Angles are relative to the relaxed pose. A planted foot only leaves the surface during flight.
export function companionPose(clip: Clip, time: number) {
  const p = clamp(time / duration[clip]);
  const rest = clip === 'idle' || clip === 'offline';
  const breathing = rest ? Math.sin(time * 2.2) : 0;
  const jump = clip === 'hop' || clip === 'send' || clip === 'receive_text';
  const launch = clamp((p - 0.21) / 0.47);
  const arc = jump ? 4 * launch * (1 - launch) : 0;
  const crouch = jump ? pulse(p / 0.22) + 0.58 * pulse((p - 0.68) / 0.24) : 0;
  const sleeping = clip === 'paused' ? ease(p) : clip === 'resume' ? 1 - ease(p) : 0;
  const turn = clip === 'curious' || clip === 'error' ? pulse(p) : 0;
  const nod = clip === 'capture' || clip === 'receive_file' || clip === 'success' ? pulse(p) : 0;
  const blink = rest
    ? pulse((((time + 0.5) % 3.9) - 2.4) / 0.19)
    : jump || nod
      ? pulse((p - 0.08) / 0.15)
      : 0;
  const direction = clip === 'receive_text' ? 1 : clip === 'send' ? -1 : 0;
  return {
    height: 0.245 * arc,
    stretch: 0.012 * breathing - 0.095 * crouch - 0.16 * sleeping + 0.03 * arc,
    wing: arc * 0.89 + turn * 0.11 + 0.025 * breathing,
    eyes: Math.max(0.055, 1 - blink - sleeping),
    tilt: turn * (clip === 'error' ? -0.32 : 0.28) + 0.03 * breathing + direction * arc * 0.16,
    pitch: 0.28 * nod + 0.2 * sleeping + 0.12 * crouch - 0.09 * arc,
    yaw: direction * 0.4 * pulse(p) + 0.21 * turn,
    curl: 0.26 * arc - 0.21 * crouch + 0.04 * breathing,
  };
}
