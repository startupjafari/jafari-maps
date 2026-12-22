/** Jafari Maps mark: the family's J (bar, stem, detached module) whose hook
 *  closes into the tip of a map pin. Outlines on the 24-unit brand grid. */
export function Mark({ size = 24 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden>
      <path d="M10 5.5H15V11.96L11 16.6 6.94 11.87 4.26 14.13 11 22 18.5 13.24V2H10Z" />
      <rect x="4.5" y="2" width="3.5" height="3.5" rx=".7" />
    </svg>
  );
}
