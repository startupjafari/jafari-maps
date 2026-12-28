import type { Source } from './api';
import { useWords } from './body';

const web = (u: string | undefined) => (u && /^https?:\/\//.test(u) ? u : undefined);

/** Whose the data is. `full`: with the citation and the licence the source asks for. */
export function SourceFact({ source: s, full }: { source: Source | null; full?: boolean }) {
  const c = useWords();
  if (!s) return c.noData;
  const name = s.product ?? s.attribution ?? s.id;
  return (
    <>
      {web(s.url) ? (
        <a className="link" href={web(s.url)} target="_blank" rel="noopener noreferrer">
          {name}
        </a>
      ) : (
        name
      )}
      {full && s.attribution && s.attribution !== name && <span className="cap muted small">{s.attribution}</span>}
      {full && s.citation && (
        <span className="cap muted small" lang="en">
          {s.citation}
        </span>
      )}
      {full && s.license && (
        <span className="cap muted small">
          {c.licence}: {s.license.replace(/^LicenseRef-/, '')}
        </span>
      )}
    </>
  );
}
