import type { Source } from './api';
import { useWords } from './body';

/** The mark of a licence as the registers write it; the public domain has a name in every language. */
export function useLicence() {
  const c = useWords();
  return (l: string) => (/^(LicenseRef-)?(\w+-)?PublicDomain$/.test(l) ? c.publicDomain : l.replace(/^LicenseRef-/, ''));
}

const web = (u: string | undefined) => (u && /^https?:\/\//.test(u) ? u : undefined);

/** Whose the data is. `full`: with the file, the citation and the licence the source asks for. */
export function SourceFact({ source: s, full }: { source: Source | null; full?: boolean }) {
  const c = useWords();
  const licence = useLicence();
  if (!s) return c.noData;
  const name = s.attribution ?? s.product ?? s.id;
  return (
    <>
      {web(s.url) ? (
        <a className="link" href={web(s.url)} target="_blank" rel="noopener noreferrer">
          {name}
        </a>
      ) : (
        name
      )}
      {full && s.product && s.product !== name && <span className="cap muted small">{s.product}</span>}
      {full && s.citation && (
        <span className="cap muted small" lang="en">
          {s.citation}
        </span>
      )}
      {full && s.license && (
        <span className="cap muted small">
          {c.licence}: {licence(s.license)}
        </span>
      )}
    </>
  );
}
