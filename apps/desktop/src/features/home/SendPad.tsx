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
          <stop offset=".5" stopColor="var(--key-face)" />
          <stop offset=".87" stopColor="var(--key-base)" />
          <stop offset="1" stopColor="var(--key-edge)" />
        </linearGradient>
        <linearGradient id={id + 'light'} x2=".12" y2="1">
          <stop stopColor="white" stopOpacity=".8" />
          <stop offset=".45" stopColor="white" stopOpacity=".05" />
          <stop offset="1" stopColor="white" stopOpacity=".28" />
        </linearGradient>
        <radialGradient id={id + 'shade'} cx="50%" cy="10%" r="42%">
          <stop stopColor="#241770" stopOpacity=".54" />
          <stop offset="1" stopColor="#231862" stopOpacity="0" />
        </radialGradient>
        <path id={id} d={keyOutline(6)} />
      </defs>
      <use
        href={'#' + id}
        fill={'url(#' + id + 'face)'}
        stroke={'url(#' + id + 'light)'}
        strokeWidth="2"
      />
      <use href={'#' + id} fill={'url(#' + id + 'shade)'} className="pad-shade" />
    </svg>
  );
}
