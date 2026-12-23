import type { Language } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import type { ReactNode } from 'react';
import { useT } from '../../../i18n';
import type { Dict } from '../../../i18n/ru';
import type { LayerAccess } from '../../places/layers';
import { explain } from '../../../lib/errors';
import { anyName, droppedList, hasFailed, isBusy, type SourceState, type SourceStatus } from '../../../lib/sources';

export const nameOfSource = (s: SourceState, lang: Language) => anyName(s.definition.names, lang, s.definition.id);
/** How much is in it: a bare number of objects, or tiles by name. */
export const amountOf = (t: Dict, n: number, tiles: boolean, number: (n: number) => string) => (tiles ? t.admin.sources.amount(n, true) : number(n));
export const audience = (t: Dict, a: LayerAccess | null) =>
  !a ? t.admin.sources.everyone : a.role === 'viewer' && !a.users ? t.admin.sources.toStaff : t.layers.access.role[a.role];
export const themeName = (t: Dict, theme: string) => (t.admin.sources.themes as Record<string, string>)[theme];

/** Why the last attempt brought nothing, or why there will be none: codes of the Data Engine. */
export function sourceProblem(t: Dict, code: string | null | undefined): string {
  const p: Record<string, string> = t.admin.sources.problems;
  if (!code) return p.unknown!;
  if (p[code]) return p[code];
  const http = /^http_(\d{3})$/.exec(code);
  if (http) return t.admin.sources.http(http[1]!);
  return (t.admin.center.problems as Record<string, string>)[code] ?? p.unknown!;
}

const TONE: Record<SourceStatus, string> = { current: 'success', local: 'accent', stale: 'warning', unavailable: 'danger', empty: 'quiet' };
export function StatusTag({ status }: { status: SourceStatus }) {
  const t = useT();
  return <span className={`tag tag--${TONE[status]}`}>{t.catalog.status[status]}</span>;
}

/** The state in words: what the data is, and what the source does right now. */
export function StateOf({ source: s }: { source: SourceState }) {
  const t = useT();
  const d = t.admin.sources;
  const busy = isBusy(s);
  return (
    <>
      <StatusTag status={s.status} />
      {busy && <span className="line muted">{d.runState[s.last_run!.state]}</span>}
      {!busy && hasFailed(s) && <span className="line danger">{sourceProblem(t, s.last_run!.error ?? s.last_run!.state)}</span>}
      {!busy && !s.enabled && s.current && s.definition.request && s.blocked !== 'air_gapped' && <span className="line muted">{d.paused}</span>}
    </>
  );
}

/** What was thrown away and why, in words and numbers. */
export function droppedText(t: Dict, dropped: Record<string, number>, number: (n: number) => string) {
  const names: Record<string, string> = t.admin.sources.dropped;
  return droppedList(dropped)
    .map(([k, n]) => `${names[k] ?? k}: ${number(n)}`)
    .join(', ');
}

export const sentence = (e: unknown) => {
  const { title, text } = explain(e);
  return [title, text].filter(Boolean).join('. ');
};
export const refused = (e: unknown) => toast(sentence(e), { tone: 'error' });

export const Link = ({ href, children }: { href: string | undefined; children: ReactNode }) =>
  href && /^https?:/.test(href) ? (
    <a href={href} target="_blank" rel="noopener noreferrer">
      {children}
    </a>
  ) : (
    children
  );

export const FormError = ({ children }: { children: ReactNode }) =>
  children ? (
    <p className="jm-field__error" role="alert">
      {children}
    </p>
  ) : null;
