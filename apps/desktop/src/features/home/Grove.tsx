import type { Support } from './support';

export function Grove({ support }: { support: Support }) {
  return (
    <div className="grove" aria-hidden="true">
      <div className="sky">
        <div className="sun" />
        <div className="clouds" />
        <div className="valley" />
      </div>
      <div ref={support.bindCanopy} className="canopy" />
    </div>
  );
}

/** The two routes share the binding. The paper and its shadow stay mounted
 * even when the content, focus and scroll position change. */
export function Stationery({ support }: { support: Support }) {
  return (
    <div className="stationery" aria-hidden="true">
      <div className="book-cover" />
      <div className="index-paper" />
      <div className="underleaf" />
      <div className="letter-paper" />
      <div className="book-spine" />
      <div ref={support.bindPeg} className="letter-peg">
        <i />
      </div>
    </div>
  );
}
