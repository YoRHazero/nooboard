import { useId } from 'react';

// All visual feedback stays within the enamel sign. The ropes are decorative.
export function SendPad() {
  const id = 'sign' + useId().replace(/[^a-z0-9]/gi, '');
  return (
    <svg className="send-pad" viewBox="0 0 200 56" preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id={id + 'face'} x2="0" y2="1">
          <stop stopColor="var(--key-top)" />
          <stop offset="1" stopColor="var(--key-base)" />
        </linearGradient>
        <linearGradient id={id + 'gold'} x2="0.6" y2="1">
          <stop stopColor="#fff3be" />
          <stop offset=".42" stopColor="#eeb657" />
          <stop offset="1" stopColor="#ad6530" />
        </linearGradient>
        <rect id={id} x="1" y="1" rx="15" width="198" height="52" />
      </defs>
      <use className="pad-focus" href={'#' + id} fill="none" />
      <use href={'#' + id} y="3" fill="#183e39" />
      <use href={'#' + id} fill={'url(#' + id + 'face)'} stroke="#ffffff61" />
      <use className="pad-feedback" href={'#' + id} fill="white" />
      {[36, 164].map((x) => (
        <g key={x}>
          <circle cx={x} cy="8" r="4.3" fill="#0d302c" />
          <circle cx={x} cy="8" r="3.5" fill={'url(#' + id + 'gold)'} />
        </g>
      ))}
    </svg>
  );
}
