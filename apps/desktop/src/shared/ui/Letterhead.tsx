export function Letterhead({ size = 30 }: { size?: number }) {
  return (
    <svg
      aria-hidden="true"
      className="letterhead"
      width={size}
      height={size}
      viewBox="0 0 36 36"
      fill="none"
    >
      <path d="M2.5 13.8 32.6 3.9 24.5 31 15 22 9.1 27.7 10.4 18.9Z" fill="currentColor" />
      <path d="M10.4 18.9 32.6 3.9 15 22 9.1 27.7Z" fill="var(--fold)" />
      <path d="m9.1 27.7 3-8 20.5-15.8-18.2 17.4Z" fill="var(--paper)" />
    </svg>
  );
}
