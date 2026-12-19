import './cover.css';

// Colophon and engraved figures stay stable across renames and redeploys.
const figures = [
  <g>
    <path d="M3 57H77M40 14v49" opacity=".58" />
    {Array.from({ length: 17 }, (_, i) => {
      const x = 8 + i * 4;
      return (
        <path key={x} d={`M${x} 57V${57 - 40 * Math.exp(-((x - 40) ** 2) / 210)}`} opacity=".6" />
      );
    })}
    <path d="M4 57C30 57 26 17 40 17S50 57 76 57" strokeWidth="1.8" />
    <path d="M4 57C14 57 22 33 43 33S64 57 76 57" strokeDasharray="2 2" />
    <circle cx="40" cy="17" r="2.7" fill="currentColor" />
  </g>,
  <g>
    {Array.from({ length: 9 }, (_, i) => (
      <ellipse key={i} cx="40" cy="40" rx="31" ry="13" transform={`rotate(${i * 20} 40 40)`} />
    ))}
    <circle cx="40" cy="40" r="4" fill="currentColor" />
  </g>,
  <g>
    <circle cx="40" cy="40" r="21" />
    <path d="M53 23.5a21 21 0 0 1-29 30C43 61 63 42 53 23.5Z" fill="currentColor" opacity=".7" />
    <ellipse cx="40" cy="40" rx="37" ry="8" transform="rotate(-30 40 40)" />
    <ellipse cx="40" cy="40" rx="36" ry="5" transform="rotate(-30 40 40)" />
    <path d="M13 12v12m-6-6h12m44 33v14m-7-7h14M38 6v5m-2.5-2.5h5" />
    <circle cx="66" cy="19" r="2.5" fill="currentColor" />
    <circle cx="25" cy="65" r="1.3" />
  </g>,
  <g>
    {Array.from({ length: 12 }, (_, i) => (
      <path key={i} d={`M5 ${27 + i * 3} Q20 ${47 - i * 2} 40 ${26 + i * 2.6} T75 ${29 + i * 2}`} />
    ))}
  </g>,
  <g>
    {[0, 60, 120, 180, 240, 300].map((angle) => (
      <g key={angle} transform={`rotate(${angle} 40 40)`}>
        <path d="M40 40V10L66 25L40 40L27 17.5M40 10L53 32.5" />
        <circle cx="40" cy="10" r="3" fill="currentColor" />
      </g>
    ))}
  </g>,
  <g>
    {Array.from({ length: 7 }, (_, i) => (
      <rect
        key={i}
        x={14 + i * 2}
        y={14 + i * 2}
        width={52 - i * 4}
        height={52 - i * 4}
        transform={`rotate(${i * 9} 40 40)`}
      />
    ))}
    <path d="M35 40h10m-5-5v10" />
  </g>,
];

export function Cover({ id }: { id: string }) {
  const pattern = parseInt(id.slice(-1), 16) % figures.length || 0;
  return (
    <span aria-hidden="true" className="site-cover" data-pattern={pattern}>
      <svg
        viewBox="0 0 100 140"
        stroke="currentColor"
        fill="none"
        strokeWidth="1"
        strokeLinejoin="round"
      >
        <path d="M18 9H92V131H18Z" opacity=".6" />
        <path d="M21 25V12H34M76 12H89V25M89 115V128H76M21 115V128H34" />
        <path d="M41 24H69M46 27H64M41 116H69M46 113H64" />
        <path d="M55 16l3 3-3 3-3-3zM55 118l3 3-3 3-3-3z" fill="currentColor" />
        <g transform="translate(19 34) scale(.9)">{figures[pattern]}</g>
      </svg>
    </span>
  );
}
