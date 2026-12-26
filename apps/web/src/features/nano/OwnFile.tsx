import type { FillOverlay, Language, LineOverlay, LngLat, PointsOverlay } from '@jafari/maps';
import { Button, IconButton, Select } from '@jafari/maps-ui';
import { ArrowRight, ChevronDown, ChevronUp, Download, Eye, FileSpreadsheet, Paperclip, Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { ownDict } from '../../i18n/nano-own';
import { num } from '../../i18n/plural';
import { useMap, useMapClick, useOverlay } from '../../map/controller';
import { frameRows, say } from './own';
import { AT_MOST } from './own-find';
import { chooseAddress, chooseSheet, dropOwn, findPlaces, own, type Spot, stopFinding, takeFiles, useOwn } from './own-store';
import { type Column, measures, nameOf, roleOf, type Table } from './own-table';
import { saveCsv } from './own-save';
import { settings } from '../../lib/settings';
import { halt, show } from './show';
import { nano } from './store';
import './own.css';

/** The button of a file of the user in the line. */
export default function OwnFile() {
  const d = ownDict[useLang()];
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <input
        ref={input}
        type="file"
        hidden
        multiple
        accept=".xlsx,.xlsm,.xls,.csv,.tsv,.txt,.md,.geojson,.json,.docx,.pdf,.eml,.kml,.kmz,.zip,.shp,.dbf,.prj,.cpg,.shx,.gpkg,image/*,.heic"
        onChange={(e) => {
          const files = [...(e.target.files ?? [])];
          // The same file may be chosen again after it was changed.
          e.target.value = '';
          if (files.length) void openOwn(files);
        }}
      />
      <button type="button" className="nano__clip" aria-label={d.add} data-tip={d.add} onClick={() => input.current?.click()}>
        <Paperclip size={20} aria-hidden />
      </button>
    </>
  );
}

export async function openOwn(files: readonly File[]) {
  if (!['idle', 'done'].includes(nano.get().phase)) halt();
  // An answer about another file would mislead.
  nano.set({ phase: 'idle', stops: [], answer: null, problem: null });
  await takeFiles(files);
}

/* ---- on the map ---- */

const LOW_TO_HIGH = ['#f6b13d', '#ef7d4f', '#d8486d', '#9c2f8e', '#5a2a9c'];
const GROUPS = ['#2563eb', '#d9480f', '#0b7a5a', '#a61e8c', '#8a5100', '#0e7490', '#c42b2b', '#5b3fd1'];
const REST = '#64748b';

interface Look {
  color(row: number): string;
  width(row: number): number;
  /** For the legend. */
  range?: [number, number];
  groups?: { name: string; color: string }[];
  /** There are more groups than colours. */
  more?: boolean;
}
function lookOf(t: Table, column: number | null): Look {
  const c = column === null ? undefined : t.columns[column];
  if (!c || column === null) return { color: () => GROUPS[0]!, width: () => 16 };
  if (c.kind === 'text') {
    const counts = new Map<string, number>();
    for (const r of t.cells) if (r[column] !== null) counts.set(String(r[column]), (counts.get(String(r[column])) ?? 0) + 1);
    const names = [...counts].sort((a, b) => b[1] - a[1]).slice(0, GROUPS.length).map(([k]) => k);
    const colors = new Map(names.map((k, i) => [k, GROUPS[i]!]));
    return { color: (i) => colors.get(String(t.cells[i]![column])) ?? REST, width: () => 16, groups: names.map((name) => ({ name, color: colors.get(name)! })), more: counts.size > names.length };
  }
  let [min, max] = [Infinity, -Infinity];
  for (const r of t.values) if (r[column] !== null) [min, max] = [Math.min(min, r[column]!), Math.max(max, r[column]!)];
  const k = (i: number) => (max > min ? (t.values[i]![column]! - min) / (max - min) : 0.5);
  return {
    color: (i) => (t.values[i]![column] === null ? REST : LOW_TO_HIGH[Math.min(4, Math.floor(k(i) * 5))]!),
    width: (i) => (t.values[i]![column] === null ? 12 : 14 + 14 * Math.sqrt(k(i))),
    range: min < max ? [min, max] : undefined,
  };
}

/** Lines and areas under their points, in the colours of these. */
function useShapes() {
  const table = useOwn((s) => s.table);
  const spots = useOwn((s) => s.spots);
  const shown = useOwn((s) => s.shown);
  const value = useOwn((s) => s.value);
  const { lines, areas } = useMemo(() => {
    const rows = (shown ?? spots.map((_, i) => i)).filter((i) => spots[i]?.shape);
    if (!table || !rows.length) return { lines: null, areas: null };
    const look = lookOf(table, value);
    const of = (type: 'LineString' | 'Polygon') => rows.filter((i) => spots[i]!.shape!.type === type);
    const [l, a] = [of('LineString'), of('Polygon')];
    return {
      lines: l.length ? ({ type: 'line', coordinates: l.map((i) => spots[i]!.shape!.coordinates as LngLat[]), colors: l.map(look.color), color: GROUPS[0]!, width: 4, outline: { color: '#ffffff', width: 1 }, order: 17 } satisfies LineOverlay) : null,
      areas: a.length ? ({ type: 'fill', coordinates: a.map((i) => spots[i]!.shape!.coordinates as LngLat[][]), colors: a.map(look.color), color: GROUPS[0]!, opacity: 0.3, outline: { color: '#ffffff', width: 1.5 }, order: 16 } satisfies FillOverlay) : null,
    };
  }, [table, spots, shown, value]);
  useOverlay('nano-own-lines', lines);
  useOverlay('nano-own-areas', areas);
}

const POINTS = 'nano-own';
const ROUGH = 'nano-own-rough';
const useDrawn = (sure: boolean) => {
  const table = useOwn((s) => s.table);
  const spots = useOwn((s) => s.spots);
  const shown = useOwn((s) => s.shown);
  const value = useOwn((s) => s.value);
  return useMemo(() => {
    const rows = (shown ?? spots.map((_, i) => i)).filter((i) => spots[i] && (spots[i].sure !== 'rough') === sure);
    if (!table || !rows.length) return { rows, overlay: null };
    const look = lookOf(table, value);
    const at = rows.map((i): LngLat => spots[i]!.at);
    const common = { type: 'points', coordinates: at, cluster: { radius: 44, minPoints: 3, textColor: '#ffffff' } } as const;
    const overlay: PointsOverlay = sure
      ? { ...common, color: '#2563eb', colors: rows.map(look.color), widths: rows.map(look.width), outline: { color: '#ffffff', width: 2 }, order: 22 }
      : // A place that is not certain never looks like one that is.
        { ...common, color: '#8a5100', colors: rows.map(() => '#fff4dc'), widths: rows.map(() => 26), icons: rows.map(() => 'warning'), textColor: '#8a5100', outline: { color: '#8a5100', width: 2 }, order: 23 };
    return { rows, overlay };
  }, [table, spots, shown, value, sure]);
};

/** Points of the file, their presses, and a file that is dropped on the map. Is there as long as Nano is open. */
export function OwnOnMap() {
  const lang = useLang();
  const d = ownDict[lang];
  const map = useMap();
  const sure = useDrawn(true);
  const rough = useDrawn(false);
  useOverlay(POINTS, sure.overlay);
  useOverlay(ROUGH, rough.overlay);
  useShapes();
  usePaste();
  const [over, setOver] = useState(false);
  useEffect(() => dropOwn, []);

  useMapClick(
    sure.overlay || rough.overlay
      ? (e) => {
          const hit = map?.queryOverlays(e.point, 10).find((h) => h.overlay === POINTS || h.overlay === ROUGH);
          if (!hit) {
            if (own.get().card === null) return false;
            own.set({ card: null });
            return true;
          }
          if (hit.type === 'cluster') map!.flyTo({ center: hit.position, zoom: Math.min(17, (hit.zoom ?? map!.camera().zoom) + 0.6) });
          else own.set({ card: (hit.overlay === POINTS ? sure : rough).rows[hit.index!] ?? null });
          return true;
        }
      : null,
  );

  // The first points, and again when the search for addresses has ended.
  const table = useOwn((s) => s.table);
  const finding = useOwn((s) => s.finding !== null);
  useEffect(() => {
    if (table && !finding && nano.get().phase === 'idle') frameRows(own.get().spots.flatMap((s) => (s ? [s.at] : [])));
  }, [table, finding]);

  useEffect(() => {
    let depth = 0;
    const files = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files');
    const set = (n: number) => setOver((depth = Math.max(0, n)) > 0);
    const on: { [K in 'dragenter' | 'dragover' | 'dragleave' | 'drop']: (e: DragEvent) => void } = {
      dragenter: (e) => files(e) && set(depth + 1),
      dragleave: (e) => files(e) && set(depth - 1),
      // Without this the browser would leave the map and open the file.
      dragover: (e) => files(e) && e.preventDefault(),
      drop(e) {
        if (!files(e)) return;
        e.preventDefault();
        set(0);
        const dropped = [...e.dataTransfer!.files];
        if (dropped.length) void openOwn(dropped);
      },
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || own.get().card === null) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      own.set({ card: null });
    };
    for (const [k, f] of Object.entries(on)) addEventListener(k as 'drop', f as (e: DragEvent) => void);
    addEventListener('keydown', escape, true);
    return () => {
      for (const [k, f] of Object.entries(on)) removeEventListener(k as 'drop', f as (e: DragEvent) => void);
      removeEventListener('keydown', escape, true);
    };
  }, []);
  return over ? (
    <div className="own-drop">
      <p>
        <FileSpreadsheet size={32} aria-hidden />
        <strong>{d.drop}</strong>
        {d.dropHint}
      </p>
    </div>
  ) : null;
}

/** A letter that is pasted is read like a file; a request in one line is still a request. */
function usePaste() {
  useEffect(() => {
    const paste = (e: ClipboardEvent) => {
      if (e.target instanceof HTMLElement && e.target.closest('input, textarea') && e.target.id !== 'nano-input') return;
      const files = [...(e.clipboardData?.files ?? [])];
      const text = e.clipboardData?.getData('text/plain') ?? '';
      if (!files.length && text.length <= 300 && text.trim().split('\n').length < 3) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      void openOwn(files.length ? files : [pasted(text)]);
    };
    addEventListener('paste', paste, true);
    return () => removeEventListener('paste', paste, true);
  }, []);
}
/** Cells of a spreadsheet come with tabs between them. */
export const pasted = (text: string) => new File([text], `${ownDict[settings.get().language].pasted}.${/\t/.test(text.split('\n')[0] ?? '') ? 'tsv' : 'txt'}`, { type: 'text/plain' });

/* ---- over the line ---- */

/** What is known of the file, or the row that was pressed. */
export function OwnPlate() {
  const lang = useLang();
  const d = ownDict[lang];
  const s = useOwn((x) => x);
  const [more, setMore] = useState(false);
  if (!s.name) return null;
  if (s.table && s.card !== null) return <Card table={s.table} row={s.card} lang={lang} />;
  const n = (v: number) => num(lang, v);
  const { table, spots } = s;
  const sheetSelect = (list: readonly string[]) => <Select label={d.sheet} value={String(s.sheet)} options={list.map((x, i) => ({ value: String(i), label: x }))} onChange={(v) => void chooseSheet(Number(v))} />;
  const placed = spots.filter((x) => x && x.sure !== 'rough').length;
  const rough = spots.flatMap((x, i) => (x?.sure === 'rough' ? [i] : []));
  const lost = spots.flatMap((x, i) => (x ? [] : [i]));
  const hasPlaces = !!table && (['address', 'city', 'region', 'lat', 'pair'] as const).some((r) => roleOf(table, r) >= 0);
  const bare = !!table && !hasPlaces && placed === 0;
  const look = table && lookOf(table, s.value);
  const column = table && s.value !== null ? table.columns[s.value]! : null;
  const options = table ? table.columns.flatMap((c, i) => (measures(table).includes(i) || (c.kind === 'text' && s.value === i) ? [{ value: String(i), label: c.title }] : [])) : [];
  const ready = !!table && !s.finding && !bare;
  const sheets = s.book?.sheets ?? [];
  const shapes = spots.filter((x) => x?.shape).length;
  const deep = ready && (rough.length > 0 || lost.length > 0 || table.totals > 0 || table.skipped > 0 || sheets.length > 1);
  return (
    <section className="own" aria-label={d.region}>
      <div className="own__body">
      <header>
        <FileSpreadsheet size={22} aria-hidden />
        <div className="own__name">
          <strong>{s.name}</strong>
          {s.reading ? (
            <span role="status">{d.reading}</span>
          ) : (
            table && (
              <span className="jm-num">
                {[d.rows(table.cells.length), d.onMap(n(placed)), rough.length > 0 && d.rough(n(rough.length)), ready && lost.length > s.waiting && d.lost(n(lost.length - s.waiting)), ready && s.waiting > 0 && d.waiting(n(s.waiting))].filter(Boolean).join(' · ')}
              </span>
            )
          )}
        </div>
        {deep && <IconButton label={d.details} icon={more ? ChevronDown : ChevronUp} aria-expanded={more} onClick={() => setMore(!more)} />}
        <IconButton label={d.remove} icon={X} onClick={dropOwn} />
      </header>
      {s.fault && <p className="own__fault" role="alert">{d.faults[s.fault]}</p>}
      {s.note && <p>{d.notes[s.note]}</p>}
      {shapes > 0 && <p>{d.shapes(n(shapes))}</p>}
      {s.asks && !s.finding && (
        <div className="own__ask" role="group" aria-label={d.askTitle(s.waiting)}>
          <strong>{d.askTitle(s.waiting)}</strong>
          <p>{d.askText}</p>
          <div className="own__do">
            <Button variant="primary" icon={Search} onClick={() => void findPlaces()}>
              {d.askYes(n(Math.min(AT_MOST, s.waiting)))}
            </Button>
            <Button onClick={() => own.set({ asks: false })}>{d.askNo}</Button>
          </div>
        </div>
      )}
      {s.finding && (
        <div className="own__finding">
          <div>
            <p role="status" className="jm-num">{s.finding.wait ? d.wait(n(s.finding.wait)) : d.finding(n(s.finding.done), n(s.finding.all))}</p>
            <progress max={s.finding.all} value={s.finding.done} aria-label={d.finding(n(s.finding.done), n(s.finding.all))} />
            <p>{d.privacy}</p>
          </div>
          <Button onClick={stopFinding}>{d.stop}</Button>
        </div>
      )}
      {s.choice && table && (
        <div className="own__chips" role="group" aria-label={d.which}>
          {s.choice.columns.map((c) => (
            <button
              key={c}
              type="button"
              onClick={() => {
                const { text, word } = s.choice!;
                own.set({ picked: new Map(s.picked).set(word, c), choice: null });
                void show(text);
              }}
            >
              {table.columns[c]!.title}
            </button>
          ))}
        </div>
      )}
      {bare && (
        <>
          <p>{d.noPlace}</p>
          {sheets.length > 1 && sheetSelect(sheets)}
          <Select<string> label={d.where} value="" options={[{ value: '', label: d.choose }, ...table.columns.flatMap((c, i) => (c.kind === 'text' ? [{ value: String(i), label: c.title }] : []))]} onChange={(v) => v && chooseAddress(Number(v))} />
        </>
      )}
      {ready && !s.choice && options.length > 0 && (
        <div className="own__do">
          <Select bare label={d.value} value={s.value === null ? '' : String(s.value)} options={[{ value: '', label: d.none }, ...options]} onChange={(v) => own.set({ value: v === '' ? null : Number(v) })} />
        </div>
      )}
      {look?.range && column && ready && !s.choice && (
        <p className="own__legend jm-num">
          {say(column, look.range[0], lang)}
          <span aria-hidden style={{ background: `linear-gradient(to right, ${LOW_TO_HIGH.join(', ')})` }} />
          {say(column, look.range[1], lang)}
        </p>
      )}
      {look?.groups && ready && (
        <ul className="own__groups">
          {look.groups.map((g) => (
            <li key={g.name}>
              <span aria-hidden style={{ background: g.color }} />
              {g.name}
            </li>
          ))}
          {look.more && (
            <li>
              <span aria-hidden style={{ background: REST }} />
              {d.others}
            </li>
          )}
        </ul>
      )}
      {more && deep && (
        <div className="own__more">
          {sheets.length > 1 && sheetSelect(sheets)}
          {(table.totals > 0 || table.skipped > 0) && <p>{[table.totals > 0 && d.totals, table.skipped > 0 && d.skipped(n(table.skipped))].filter(Boolean).join(' ')}</p>}
          <Doubts title={d.roughTitle} rows={rough} table={table} spots={spots} lang={lang} />
          {!s.waiting && <Doubts title={d.lostTitle} rows={lost} table={table} spots={spots} lang={lang} />}
        </div>
      )}
      {ready && <Samples table={table} lang={lang} />}
      </div>
      {ready && !s.choice && (
        <div className="own__foot">
          {s.waiting > 0 && !s.asks && (
            <Button icon={Search} onClick={() => void findPlaces()}>
              {d.find(n(Math.min(AT_MOST, s.waiting)))}
            </Button>
          )}
          {s.shown && (
            <Button
              icon={Eye}
              onClick={() => {
                own.set({ shown: null });
                frameRows(spots.flatMap((x) => (x ? [x.at] : [])));
              }}
            >
              {d.all}
            </Button>
          )}
          <Button className="own__csv" icon={Download} onClick={() => save(table, spots, s.shown, s.name, lang)}>
            {s.shown ? d.exportSome(n(s.shown.length)) : d.exportAll}
          </Button>
        </div>
      )}
    </section>
  );
}

function Doubts({ title, rows, table, spots, lang }: { title: string; rows: readonly number[]; table: Table; spots: readonly (Spot | null)[]; lang: Language }) {
  if (!rows.length) return null;
  const d = ownDict[lang];
  return (
    <div className="own__doubts">
      <h3>
        {title}: {num(lang, rows.length)}
      </h3>
      <ul>
        {rows.slice(0, 30).map((i) => (
          <li key={i}>
            {spots[i] ? (
              <button
                type="button"
                onClick={() => {
                  frameRows([spots[i]!.at]);
                  own.set({ card: i });
                }}
              >
                {nameOf(table, i)} <span>→ {spots[i]!.as}</span>
              </button>
            ) : (
              <span>{[nameOf(table, i), ...(['address', 'city'] as const).map((r) => table.cells[i]![roleOf(table, r)])].filter((v, k, a) => v && a.indexOf(v) === k).join(', ')}</span>
            )}
          </li>
        ))}
      </ul>
      {rows.length > 30 && <p>{d.more(num(lang, rows.length - 30))}</p>}
    </div>
  );
}

/** What can be asked of this very table. Only before the first question. */
function Samples({ table, lang }: { table: Table; lang: Language }) {
  const d = ownDict[lang].samples;
  const [idle, setIdle] = useState(nano.get().phase === 'idle');
  useEffect(() => nano.subscribe(() => setIdle(nano.get().phase === 'idle')), []);
  const list = measures(table).filter((i) => !table.columns[i]!.plain);
  const name = (i: number) => table.columns[i]!.label;
  const plan = list.find((i) => /план|жоспар|plan|target/i.test(name(i)));
  const main = list.find((i) => i !== plan);
  const group = (['city', 'region'] as const).map((r) => roleOf(table, r)).find((i) => i >= 0);
  const texts = [main !== undefined && d.top(name(main)), main !== undefined && plan !== undefined && d.less(name(main), name(plan)), group !== undefined && d.group(name(group)), main !== undefined && d.sum(name(main))].filter((x) => x !== false);
  if (!idle || !texts.length) return null;
  return (
    <div className="own__chips">
      {texts.map((x) => (
        <button key={x} type="button" onClick={() => void show(x)}>
          {x}
        </button>
      ))}
    </div>
  );
}

const cellText = (c: Column, table: Table, row: number, i: number, lang: Language) => {
  const raw = table.cells[row]![i]!;
  const v = table.values[row]![i]!;
  return v === null || c.role === 'lat' || c.role === 'lon' ? String(raw) : say(c, v, lang, c.kind === 'date' ? 0 : 6);
};

/** One row of the table. Its text is only text: nothing in it can be pressed or run. */
function Card({ table, row, lang }: { table: Table; row: number; lang: Language }) {
  const d = ownDict[lang];
  const spots = useOwn((s) => s.spots);
  const shown = useOwn((s) => s.shown);
  const spot = spots[row];
  // Rows of one town may lie on one point.
  const same = useMemo(() => (spot ? (shown ?? spots.map((_, i) => i)).filter((i) => spots[i]?.at[0] === spot.at[0] && spots[i]?.at[1] === spot.at[1]) : [row]), [spots, shown, spot, row]);
  const at = same.indexOf(row);
  const photo = useOwn((s) => s.photos.get(String(table.cells[row]![0] ?? '')));
  const head = nameOf(table, row);
  return (
    <section className="own own--card" aria-label={head}>
      <div className="own__body">
      <header>
        <div>
          <strong aria-live="polite">{head}</strong>
          {same.length > 1 && <span className="jm-num">{d.same(at + 1, same.length)}</span>}
        </div>
        {same.length > 1 && <IconButton label={d.next} icon={ArrowRight} onClick={() => own.set({ card: same[(at + 1) % same.length]! })} />}
        <IconButton label={d.close} icon={X} onClick={() => own.set({ card: null })} />
      </header>
      {photo && <img className="own__photo" src={photo} alt={head} />}
      {spot && spot.sure !== 'file' && <p className={spot.sure === 'rough' ? 'own__fault' : undefined}>{spot.sure === 'rough' ? d.roughHere(spot.as) : d.foundHere(spot.as)}</p>}
      <dl>
        {table.columns.map((c, i) =>
          table.cells[row]![i] === null ? null : (
            <div key={c.title}>
              <dt>{c.label}</dt>
              <dd className={c.kind === 'text' ? undefined : 'jm-num'}>{cellText(c, table, row, i, lang)}</dd>
            </div>
          ),
        )}
      </dl>
      </div>
    </section>
  );
}

function save(table: Table, spots: readonly (Spot | null)[], shown: readonly number[] | null, name: string, lang: Language) {
  const d = ownDict[lang];
  const rows = shown ?? table.cells.map((_, i) => i);
  // What the search has found is worth more than the file had.
  const searched = roleOf(table, 'lat') < 0 && roleOf(table, 'pair') < 0;
  const head = [...table.columns.map((c) => c.title), ...(searched ? [d.lat, d.lon, d.exact] : [])];
  const body = rows.map((i) => [...table.cells[i]!, ...(searched ? [spots[i]?.at[1] ?? null, spots[i]?.at[0] ?? null, d.sure[spots[i]?.sure ?? 'none']] : [])]);
  saveCsv(head, body, `${name.replace(/\.[^.]*$/, '')}-${shown ? shown.length : 'all'}`, lang);
}
