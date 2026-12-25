import { Button, IconButton, Note, Range, Segmented, State } from '@jafari/maps-ui';
import { ChevronLeft, ChevronRight, EyeOff, Satellite, ZoomIn } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { pictureDate, type SatelliteDict, satelliteDict } from '../../i18n/satellite';
import { type CatalogLayer, type Dated, nameOf, type PictureDay } from '../../lib/catalog';
import { useFormat } from '../../lib/format';
import { useStore } from '../../lib/store';
import { cameraStore, mapState } from '../../map/controller';
import { Choice } from '../Choice';
import { SourceLine } from '../layers/Fresh';
import { followCatalog, opacityOf, refreshCatalog, setOpacity, showOnly, useCatalog, useOpacities } from '../layers/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { covers, deepest, isPicture, metresPerPixel, seenFrom } from './days';
import { chooseDay, seenAt, type Seen, useCentre, useDay, useDays, usePictures } from './store';

const NONE: readonly CatalogLayer[] = [];

/** Pictures of the Earth by days: whose, of what day, how detailed. The comparison of two days will have its place under the dates. */
export default function SatelliteSheet({ onClose }: { onClose(): void }) {
  const lang = useLang();
  const c = satelliteDict[lang];
  const f = useFormat();
  const { catalog, error } = useCatalog((s) => s);
  useEffect(followCatalog, []);
  const at = useCentre();
  const list = (catalog?.layers ?? NONE).filter(isPicture);
  const on = usePictures();
  const l = on.at(-1);
  const hint = (x: CatalogLayer) => {
    const r = x.raster!;
    const dates = r.versions.length > 1 ? c.days(f.number(r.versions.length)) : r.versions[0] ? pictureDate(lang, r.versions[0].at, r.dated) : '';
    return [dates, c.upTo(f.distance(metresPerPixel(at[1], Math.max(r.maxZoom, r.detail?.maxZoom ?? 0))))].filter(Boolean).join(', ');
  };
  return (
    <Sheet id="satellite" title={c.title} onClose={onClose} actions={<IconButton label={c.off} icon={EyeOff} disabled={!l} onClick={() => showOnly(on, null)} />}>
      {!catalog ? (
        error && error.code !== 'preparing' ? (
          <Failure error={error} retry={() => void refreshCatalog()} />
        ) : (
          <ListSkeleton rows={5} />
        )
      ) : !list.length ? (
        <State icon={Satellite} title={c.none} text={c.noneText} />
      ) : (
        <>
          <Choice rows label={c.what} value={l?.id ?? null} items={list.map((x) => ({ id: x.id, label: nameOf(x.names, lang, x.id), hint: hint(x) }))} onChange={(id) => showOnly(list, list.find((x) => x.id === id) ?? null)} />
          {l && <Picture key={l.id} layer={l} at={at} />}
        </>
      )}
    </Sheet>
  );
}

/** Rows before "Show more". */
const FIRST = 8;

function Picture({ layer: l, at }: { layer: CatalogLayer; at: [number, number] }) {
  const t = useT();
  const lang = useLang();
  const c = satelliteDict[lang];
  const f = useFormat();
  const r = l.raster!;
  const day = useDay(l);
  const load = useDays(l, at);
  const seen = seenAt(l, day, at, load);
  const [scope, setScope] = useState<'here' | 'all'>('here');
  const [more, setMore] = useState(false);
  const far = useStore(cameraStore, (x) => x.zoom < seenFrom(r));
  const opacity = opacityOf(l, useOpacities());
  const about = nameOf(l.about, lang, '');

  const here = scope === 'here' && r.places;
  const days: readonly (PictureDay | (typeof r.versions)[number])[] = here ? (load.data ?? []) : r.versions;
  const say = (ms: number) => pictureDate(lang, ms, r.dated);
  // In the list of a place the day whose picture is seen is marked, also when a later one was chosen.
  const marked = here ? (seen?.is === 'day' ? seen.day.version : null) : (day?.version ?? null);
  const i = days.findIndex((d) => d.version === marked);
  const older = i < 0 ? days.find((d) => day && d.at < day.at) : days[i + 1];
  const newer = i < 0 ? [...days].reverse().find((d) => day && d.at > day.at) : days[i - 1];
  const rows = more ? days : days.slice(0, Math.max(FIRST, i + 2));
  const percent = (v: number) => `${f.number(v * 100)}\u00A0%`;
  const hint = (d: PictureDay | (typeof r.versions)[number]) => {
    if (!('cloud' in d)) return undefined;
    return [d.cloud !== null && c.cloud(percent(d.cloud)), d.covered !== null && d.covered < 0.995 && c.covered(percent(d.covered))].filter(Boolean).join(', ') || undefined;
  };
  return (
    <>
      <div className="section">
        <div className="section__head">
          <h3>{c.date}</h3>
          {days.length > 1 && (
            <span className="days__steps">
              <IconButton label={c.older} icon={ChevronLeft} disabled={!older} onClick={() => older && chooseDay(l.id, older.version)} />
              <IconButton label={c.newer} icon={ChevronRight} disabled={!newer} onClick={() => newer && chooseDay(l.id, newer.version)} />
            </span>
          )}
        </div>
        <SeenLine seen={seen} dated={r.dated} say={say} chosen={day?.at ?? null} c={c} retry={load.reload} />
        {far && (
          <>
            <Note>{c.far}</Note>
            <Button icon={ZoomIn} onClick={() => mapState.get().map?.easeTo({ zoom: Math.max(seenFrom(r) + 2.2, r.minZoom) }, 500)}>
              {c.closer}
            </Button>
          </>
        )}
        {r.places && r.versions.length > 1 && (
          <Segmented
            label={c.scope}
            value={scope}
            options={[
              { value: 'here', label: c.here },
              { value: 'all', label: c.all },
            ]}
            onChange={(v) => (setScope(v), setMore(false))}
          />
        )}
        {here && load.loading && covers(r, at) ? (
          <ListSkeleton rows={3} />
        ) : (
          days.length > 1 && (
            <div className="list--bleed">
              <Choice rows label={c.date} value={marked} items={rows.map((d) => ({ id: d.version, label: say(d.at), hint: hint(d) }))} onChange={(v) => chooseDay(l.id, v)} />
            </div>
          )
        )}
        {rows.length < days.length && (
          <Button variant="ghost" onClick={() => setMore(true)}>
            {t.app.more}
          </Button>
        )}
      </div>
      <div className="section">
        <p className="small">
          {c.detail(f.distance(metresPerPixel(at[1], deepest(r, at, seen?.is === 'day' ? seen.day.zoom : null))), deepest(r, at, seen?.is === 'day' ? seen.day.zoom : null))}
        </p>
        <Range label={c.opacity} value={opacity} min={0.1} max={1} step={0.1} text={`${Math.round(opacity * 100)}\u00A0%`} onChange={(v) => setOpacity(l.id, v)} />
      </div>
      <div className="section">
        <h3>{c.about}</h3>
        {about && <p className="muted small">{about}</p>}
        {l.source && <SourceLine source={l.source} />}
      </div>
    </>
  );
}

/** Of what day the picture is; the chosen day is not always it. */
function SeenLine({ seen, dated, say, chosen, c, retry }: { seen: Seen | null; dated: Dated; say(ms: number): string; chosen: number | null; c: SatelliteDict; retry(): void }) {
  const t = useT();
  if (!seen) return null;
  if (seen.is === 'failed')
    return (
      <>
        <Note tone="warning">{c.failed}</Note>
        <Button onClick={retry}>{t.app.retry}</Button>
      </>
    );
  if (seen.is === 'day' || seen.is === 'whole')
    return (
      <div role="status" className="stack stack--tight">
        <p>
          {seen.is === 'day' && dated === 'day' ? c.shown : c.shownAll} <strong>{say(seen.is === 'day' ? seen.day.at : seen.at)}</strong>
        </p>
        {seen.is === 'day' && !seen.exact && chosen !== null && <p className="muted small">{c.other(say(chosen))}</p>}
      </div>
    );
  return (
    <p role="status" className="muted">
      {seen.is === 'loading' ? c.looking : seen.is === 'outside' ? c.outside : seen.is === 'nothing' ? c.nothing : c.later(say(seen.first.at))}
    </p>
  );
}
