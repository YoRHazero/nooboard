/** The live wire and the feet share the same sag through --line-drop. */
export function Lookout() {
  return (
    <div className="signal-lookout" aria-hidden="true">
      <div className="signal-sky">
        <i />
        <div />
      </div>
      <div className="signal-jamb" />
      <svg className="signal-wire" viewBox="0 0 520 60" preserveAspectRatio="none" fill="none">
        <path d="M25 1 Q260 117 495 1" stroke="#37271e" strokeWidth="6" strokeLinecap="round" />
        <path d="M25 0 Q260 116 495 0" stroke="#79553c" strokeWidth="2.1" />
      </svg>
      <i className="wire-clip" />
      <i className="wire-clip" />
    </div>
  );
}
