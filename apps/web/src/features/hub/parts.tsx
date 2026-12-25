import type { Language } from '@jafari/maps';
import { useLang, useT } from '../../i18n';
import { hubDict, type HubDict } from '../../i18n/hub';
import type { Dict } from '../../i18n/ru';
import { ApiError } from '../../lib/api';
import type { DatasetVersion, RepoPackage } from '../../lib/datacenter';
import { useFormat } from '../../lib/format';
import { type Hub, type HubItem, type HubState, datesOf, partOfId, setAside } from '../../lib/hub';
import { anyName, type SourceState } from '../../lib/sources';
import { sentence, sourceProblem } from '../admin/sources/parts';

/** What the hub is put together with here: dates, files and versions the list itself does not tell. */
export interface Around {
  hub: Hub;
  datasets: readonly DatasetVersion[];
  packages: readonly RepoPackage[];
  sources: readonly SourceState[];
}

export const titleOf = (i: HubItem, lang: Language) => anyName(i.names, lang, partOfId(i.id));
/** Heights and the map of a country have one name: a button needs to tell them apart. */
export const fullTitle = (c: HubDict, i: HubItem, lang: Language) => `${c.kind[i.kind]} «${titleOf(i, lang)}»`;

export function reasonText(t: Dict, c: HubDict, i: HubItem, { hub, datasets }: Around): string | null {
  const later = setAside(i, datasets);
  if (later) return c.newerHere(later);
  if (!i.reason) return null;
  const code = i.reason === 'not_offered' && !hub.repository.configured ? 'not_offered_alone' : i.reason;
  return Object.hasOwn(c.reasons, code) ? c.reasons[code]! : sourceProblem(t, code);
}
/** Why an order was not taken. */
export function refusal(c: HubDict, e: unknown): string {
  if (e instanceof ApiError && Object.hasOwn(c.refusals, e.code)) return c.refusals[e.code]!;
  return sentence(e);
}

const TONE: Record<HubState, string> = { update: 'accent', available: 'quiet', installed: 'success', unavailable: 'warning' };
export function StateTag({ item: i }: { item: HubItem }) {
  const c = hubDict[useLang()];
  return <span className={`tag tag--${TONE[i.state]}`}>{i.busy ? c.busy : c.states[i.state]}</span>;
}

export function VersionCell({ item: i }: { item: HubItem }) {
  const u = useT().admin.updates;
  return <span className="line">{i.update && i.installed ? u.fromTo(i.installed, i.update) : (i.version ?? '—')}</span>;
}

export function DateCell({ item: i, around }: { item: HubItem; around: Around }) {
  const f = useFormat();
  const c = hubDict[useLang()];
  const { next, now } = datesOf(i, around);
  return (
    <>
      <span className="line">{(next ?? now) ? f.date((next ?? now)!) : '—'}</span>
      {next !== null && now !== null && next !== now && <span className="line muted">{c.before(f.date(now))}</span>}
    </>
  );
}

export function SizeCell({ item: i }: { item: HubItem }) {
  const f = useFormat();
  const c = hubDict[useLang()];
  const waits = i.state === 'update' || i.state === 'available';
  if (i.bytes === null) return <span className="muted">{c.unknownSize}</span>;
  if (waits && i.bytes === 0) return <span className="muted">{c.loaded}</span>;
  return (
    <>
      <span className="line">{f.bytes(i.bytes)}</span>
      <span className="line muted">{waits || (i.state === 'unavailable' && i.origin === 'repository') ? c.toLoad : c.onDisk}</span>
    </>
  );
}
