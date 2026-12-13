import { useId } from 'react';
import { keyOutline, type Support } from './support';

// Separate the deforming surface from the fixed hit region and readable label.
export function SendPad({ support }: { support: Support }) {
  const id = 'pad' + useId().replace(/[^a-z0-9]/gi, '');
  return (
    <svg
      ref={support.bindKey}
      className="send-pad"
      viewBox="0 0 300 72"
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={id + 'face'} x2="0" y2="1">
          <stop stopColor="var(--key-top)" />
          <stop offset="1" stopColor="var(--key-base)" />
        </linearGradient>
        <radialGradient id={id + 'shade'} cx="50%" cy="12%" r="40%">
          <stop stopColor="#151920" stopOpacity=".32" />
          <stop offset="1" stopColor="#151920" stopOpacity="0" />
        </radialGradient>
        <path id={id} d={keyOutline(6)} />
      </defs>
      <use className="pad-focus" href={'#' + id} fill="none" />
      <use href={'#' + id} fill={'url(#' + id + 'face)'} />
      <use className="pad-feedback" href={'#' + id} fill="currentColor" />
      <use href={'#' + id} fill={'url(#' + id + 'shade)'} className="pad-shade" />
    </svg>
  );
}
