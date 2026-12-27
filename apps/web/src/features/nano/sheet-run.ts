import { ArrowLeft, Check, Download, FileUp, MapPinned, Paperclip, Trash2, X } from 'lucide-react';
import type { LngLat } from '@jafari/maps';
import { sheetDict } from '../../i18n/nano-sheet';
import { explain } from '../../lib/errors';
import { datasets } from '../../lib/data';
import { getBorders } from '../../lib/statistics';
import { freeCentre } from '../../map/controller';
import { addPlace, type Place as Saved, places, removePlace, updatePlace } from '../places/store';
import { countries, find, type Place, WORLD_STATISTICS } from './facts';
import { frameRows } from './own';
import { makeFinder } from './own-find';
import { saveCsv } from './own-save';
import { findPlaces, own, putTable, snapshotOwn, type Spot } from './own-store';
import { nameOf, roleOf, type Table, understandTable } from './own-table';
import { allDocs, dropDoc, keepDoc, putDoc, searchDocs, type Doc } from './own-docs';
import { checkTable, type Kind, type World } from './sheet-check';
import { compareTables, joinTables } from './sheet-join';
import { chosenOf, type SheetAsk } from './sheet-words';
import { nano } from './store';
import type { Answer, Doing, How } from './turns';
import { did } from './undo';

/** An answer to a press: what was said before gives way to it. */
const tell = (a: Answer) => nano.set({ answer: { own: true, ...a } });
const MOST = 100;
let earlier: (() => void) | null = null;

const howOf = (d: Doing, method?: string): How => {
  const { name, book, sheet } = own.get();
  const t = sheetDict[d.lang];
  return { sources: [{ name: t.source(name, book && book.sheets.length > 1 ? book.sheets[sheet]! : '') }], method: [method, t.method].filter(Boolean).join(' ') };
};
/** Chooses files by the hand of the user: a browser does not let it be done without a press. */
export function pickFiles(accept: string, multiple: boolean, then: (files: File[]) => void) {
  const input = Object.assign(document.createElement('input'), { type: 'file', accept, multiple });
  input.onchange = () => input.files?.length && then([...input.files]);
  input.click();
}
const openPicked = (accept: string) => pickFiles(accept, true, (files) => void import('./OwnFile').then((m) => m.openOwn(files)));
const PAPERS = '.docx,.pdf,.eml,.txt,.md';

const exported = (t: Table, lang: Doing['lang'], name: string) => saveCsv(t.columns.map((c) => c.title), t.cells, name, lang);
/** Puts a table in place of the open one, and remembers how it was. */
function replace(what: string, o: Parameters<typeof putTable>[0]) {
  const back = snapshotOwn();
  earlier = back;
  putTable(o);
  did({ what, undo: back });
}

export async function carrySheet(ask: SheetAsk, d: Doing): Promise<void> {
  const t = sheetDict[d.lang];
  const say = (a: Answer) => d.answer({ own: true, ...a });
  const { table, spots, name, before } = own.get();
  const needFile = () => say({ title: t.noTable, text: t.noTableText, actions: [{ label: t.open, icon: FileUp, run: () => openPicked('') }] });
  switch (ask.do) {
    case 'check':
      return table ? check(ask.of, d) : needFile();
    case 'join':
    case 'diff': {
      if (!table || !before) return say({ title: t.two.need, text: t.two.needText, actions: [{ label: t.open, icon: FileUp, run: () => openPicked('') }] });
      return ask.do === 'join' ? join(ask.by, d) : diff(ask.by, d);
    }
    case 'back':
      if (!earlier) return say({ title: t.nothingBack, text: '' });
      earlier();
      earlier = null;
      return say({ title: t.backDone, text: own.get().name });
    case 'locate': {
      if (!table) return needFile();
      if (!own.get().waiting) return say({ title: t.locate.none, text: t.locate.noneText });
      own.set({ asks: true });
      const { ownDict } = await import('../../i18n/nano-own');
      const o = ownDict[d.lang];
      return say({ title: o.askTitle(own.get().waiting), text: o.askText, actions: [{ label: o.askYes(String(own.get().waiting)), icon: MapPinned, run: () => void findPlaces() }] });
    }
    case 'photo': {
      const { photos } = own.get();
      const pick = { label: t.photo.ask, icon: FileUp, run: () => openPicked('image/*,.heic') };
      if (!photos.size || !table) return say({ title: t.photo.ask, text: t.photo.askText, actions: [pick] });
      const at = spots.flatMap((s, i) => (s ? [i] : []));
      if (!at.length) return say({ title: t.photo.none, text: t.photo.noneText(spots.length), actions: [pick] });
      frameRows(at.map((i) => spots[i]!.at));
      return say({ title: t.photo.title, text: t.photo.text(at.length, spots.length - at.length), rows: at.slice(0, MOST).map((i) => ({ name: nameOf(table, i), value: spots[i]!.at.map((x) => x.toFixed(5)).reverse().join(', '), place: placeOf(nameOf(table, i), spots[i]!.at) })), how: { sources: [{ name }], method: 'EXIF GPS' } });
    }
    case 'letter':
      return say({ title: t.letter.title, text: t.letter.text, actions: [{ label: t.open, icon: FileUp, run: () => openPicked(PAPERS) }] });
    case 'add':
      return add(ask.name, ask.where, d);
    case 'rename':
      return rename(ask.from, ask.to, d);
    case 'remove':
      return remove(ask.name, d);
    case 'attach':
      return attach(ask.to, d);
    case 'search': {
      const docs = await allDocs().catch(() => []);
      if (!docs.length) return say({ title: t.docs.empty, text: t.docs.emptyText });
      const found = searchDocs(docs, ask.words);
      const [first] = found;
      if (!first) return say({ title: t.docs.none(ask.words), text: t.docs.noneText(docs.length) });
      say({
        title: t.docs.found(found.length),
        text: `«${first.text}» (${first.doc.name}, ${t.docs.part(first.part)}; ${first.doc.place})`,
        rows: found.map((q) => ({ name: `«${q.text}»`, value: `${q.doc.name}, ${t.docs.part(q.part)}`, place: placeOf(q.doc.place, q.doc.at) })),
        note: t.docs.method,
        how: { sources: [...new Set(found.map((q) => q.doc))].map((x) => ({ name: x.name, at: x.added })), method: t.docs.method },
      });
      return frameRows([...new Set(found.map((q) => q.doc))].map((x) => x.at));
    }
    case 'docs': {
      const docs = await allDocs().catch(() => []);
      if (!docs.length) return say({ title: t.docs.empty, text: t.docs.emptyText });
      return say(listOf(docs, d));
    }
  }
}
const placeOf = (name: string, at: LngLat): Place => ({ name, at, class: 'place', bounds: null, land: null });

// ------------------------------------------------------------------ checks --
async function check(of: Kind | 'all', d: Doing) {
  const t = sheetDict[d.lang];
  const c = t.check;
  const { table, spots, name } = own.get();
  let world: World | null = null;
  if (of === 'all' || of === 'outside') {
    const [s, borders] = await Promise.all([countries().catch(() => null), getBorders(WORLD_STATISTICS, datasets.get().current?.id ?? '', d.signal).catch(() => null)]);
    if (d.signal.aborted) return;
    if (s && borders) world = { lands: s.units, borders };
  }
  const all = checkTable(table!, spots, world, d.lang).filter((r) => of === 'all' || r.kind === of);
  const n = (k: Kind) => all.filter((r) => r.kind === k).reduce((s, r) => s + (k === 'twins' ? r.rows.length - 1 : r.rows.length), 0);
  const lacks = !world && (of === 'all' || of === 'outside') ? c.noBorders : '';
  const how = { ...howOf(d, c.method), ...(lacks && { limits: lacks }) };
  if (!all.length) return d.answer({ title: c.good, text: [c.goodText(table!.cells.length), lacks].filter(Boolean).join(' '), note: name, how, own: true });
  const rows = [...new Set(all.flatMap((r) => r.rows))].sort((a, b) => a - b);
  own.set({ shown: rows, card: null });
  const look = (list: number[]) => () => {
    own.set({ shown: list, card: list.length === 1 ? list[0]! : null });
    frameRows(list.flatMap((i) => (spots[i] ? [spots[i]!.at] : [])));
  };
  const names = (list: number[]) => list.slice(0, 4).map((i) => `${nameOf(table!, i) || c.row(i + 1)} (${c.row(i + 1)})`).join(', ') + (list.length > 4 ? '…' : '');
  d.answer({
    title: c.found(all.reduce((s, r) => s + (r.kind === 'twins' ? 1 : r.rows.length), 0)),
    text: [c.text(table!.cells.length, n('twins'), n('blank'), n('wrong'), n('outside')), lacks].filter(Boolean).join(' '),
    rows: all.slice(0, MOST).map((r) => ({ name: r.what, value: names(r.rows), run: look(r.rows) })),
    note: name,
    how,
    own: true,
    actions: [{ label: t.save, icon: Download, run: () => saveCsv(['№', ...table!.columns.map((x) => x.title), '!'], rows.map((i) => [i + 1, ...table!.cells[i]!, all.filter((r) => r.rows.includes(i)).map((r) => r.what).join('; ')]), name.replace(/\.[^.]+$/, ''), d.lang) }],
  });
  frameRows(rows.flatMap((i) => (spots[i] ? [spots[i]!.at] : [])));
}

// -------------------------------------------------------------- two tables --
const titles = (t: Table) => t.columns.slice(0, 12).map((c) => `«${c.title}»`).join(', ');
const backTo = (d: Doing) => ({ label: sheetDict[d.lang].back, icon: ArrowLeft, run: () => (earlier?.(), (earlier = null), tell({ title: sheetDict[d.lang].backDone, text: own.get().name })) });
function join(by: string | null, d: Doing) {
  const t = sheetDict[d.lang];
  const { table, spots, name, before } = own.get();
  const [a, b] = [before!, { name, table: table!, spots }];
  const r = joinTables(a, b, by);
  if (!r) return d.answer({ title: t.two.noKey, text: t.two.noKeyText(titles(a.table), titles(b.table)), own: true });
  const how: How = { sources: [{ name: a.name }, { name: b.name }], method: `${t.two.key(r.key)} ${t.method}` };
  const file = `${a.name.replace(/\.[^.]+$/, '')} + ${b.name.replace(/\.[^.]+$/, '')}`;
  replace(t.edit.did.table, { name: file, table: r.table, spots: r.spots, value: null });
  d.answer({
    title: t.two.joined(r.pairs, a.table.cells.length),
    text: t.two.joinedText(r.key, r.alone.length, r.other.length, r.twice.length),
    rows: [...r.twice.map((i) => ({ name: nameOf(a.table, i), value: t.two.twiceIn })), ...r.alone.map((i) => ({ name: nameOf(a.table, i), value: t.two.aloneIn(b.name) })), ...r.other.map((i) => ({ name: nameOf(b.table, i), value: t.two.aloneIn(a.name) }))].slice(0, MOST),
    note: `${a.name}, ${b.name}`, how, own: true,
    actions: [{ label: t.save, icon: Download, run: () => exported(r.table, d.lang, file) }, backTo(d)],
  });
  frameRows(r.spots.flatMap((s) => (s ? [s.at] : [])));
}
function diff(by: string | null, d: Doing) {
  const t = sheetDict[d.lang];
  const { table, spots, name, before } = own.get();
  const b = { name, table: table!, spots };
  const r = compareTables(before!, b, by, t.two);
  const how: How = { sources: [{ name: before!.name }, { name }], method: `${r.key ? t.two.key(r.key) : t.two.byRow} ${t.method}` };
  const text = [t.two.order(before!.name, name), t.two.diffText(r.added, r.removed, r.changed, r.same), t.two.columns(r.more.join(', '), r.less.join(', ')), !r.key && t.two.byRow].filter(Boolean).join(' ');
  const n = r.added + r.removed + r.changed;
  if (!r.table) return d.answer({ title: t.two.diff(n), text, note: `${before!.name}, ${name}`, how, own: true });
  const file = t.two.versions(before!.name, name);
  const change = r.table;
  replace(t.edit.did.table, { name: file, table: change, spots: r.spots, value: 0 });
  d.answer({
    title: t.two.diff(n), text,
    rows: change.cells.slice(0, MOST).map((c, i) => {
      // The columns that say what changed are not the name of the row.
      const title = nameOf(change, i);
      return { name: title === c[0] || title === c[1] ? String(c.slice(2).find((v) => v !== null) ?? '') : title, value: [c[0], r.changed ? c[1] : null].filter(Boolean).join(': '), place: r.spots[i] ? placeOf(title, r.spots[i]!.at) : undefined };
    }),
    note: `${before!.name}, ${name}`, how, own: true,
    actions: [{ label: t.save, icon: Download, run: () => exported(change, d.lang, file) }, backTo(d)],
  });
  frameRows(r.spots.flatMap((s) => (s ? [s.at] : [])));
}

// ------------------------------------------------------------------- edits --
/** The same table with other rows: kinds and roles of its columns stay, so that a new row does not change what they are. */
function rowed(t: Table, cells: Table['cells'], spots: readonly (Spot | null)[]): Table {
  const fresh = understandTable({ rows: [t.columns.map((c) => c.title), ...cells.map((r) => [...r])], at: [null, ...spots.map((s) => s?.at ?? null)], comma: 'decimal', skipped: 0 });
  const old = new Map(t.cells.map((r, i) => [r, t.values[i]!]));
  return { ...t, cells, at: spots.map((s) => (s?.sure === 'file' ? s.at : null)), values: cells.map((r, i) => old.get(r) ?? t.columns.map((c, k) => (c.kind === 'text' ? null : (fresh.columns.length === t.columns.length ? fresh.values[i]?.[k] ?? null : null)))) };
}
async function add(name: string, where: string | null, d: Doing) {
  const t = sheetDict[d.lang].edit;
  if (!name) return d.answer({ title: t.noName, text: t.noNameText, own: true });
  let [at, note]: [LngLat, string] = [freeCentre(), where ? '' : t.centre];
  let sure: Spot['sure'] = 'sure';
  if (where) {
    const dataset = datasets.get().current?.id;
    const parts = where.split(',').map((x) => x.trim());
    const city = parts.length > 1 ? parts.find((p) => !/\d/.test(p)) : '';
    const found = dataset && /\d/.test(where) ? await makeFinder(d.lang, dataset, d.signal)({ address: parts.filter((p) => p !== city).join(', '), city: city ?? '', country: '' }) : null;
    const place = found?.at ? null : await find(where, d.lang, null, d.signal);
    if (d.signal.aborted) return;
    const point = found?.at ?? place?.at;
    if (!point) return d.answer({ title: t.noWhere(where), text: t.noWhereText, own: true });
    at = point;
    if (found?.sure === 'rough' || (!found?.at && /\d/.test(where))) [sure, note] = ['rough', t.rough];
  }
  const { table, spots } = own.get();
  if (table) {
    const [title, address] = [roleOf(table, 'name'), roleOf(table, 'address')];
    const into = title >= 0 ? title : address >= 0 ? address : table.columns.findIndex((c) => c.kind === 'text');
    if (into < 0) return d.answer({ title: t.noTitle, text: '', own: true });
    const row = table.columns.map((_, c) => (c === into ? name : c === address && where ? where : c === roleOf(table, 'lat') ? at[1] : c === roleOf(table, 'lon') ? at[0] : null));
    const next = [...spots, { at, sure, as: where ?? '' }];
    replace(t.did.add(name), { table: rowed(table, [...table.cells, row], next), spots: next });
  } else {
    const had = new Set(places.get().items?.map((p) => p.id));
    try {
      await addPlace({ name, note: where ?? '', position: at, color: 'blue' });
    } catch (e) {
      return d.answer({ title: t.failed, text: explain(e).title, own: true });
    }
    const made = places.get().items?.find((p) => !had.has(p.id));
    if (made) did({ what: t.did.add(name), undo: () => removePlace(made) });
  }
  const p = placeOf(name, at);
  d.answer({ title: t.added(name), text: [note, table ? t.toTable : t.toPlaces].filter(Boolean).join(' '), rows: [{ name, value: `${at[1].toFixed(5)}, ${at[0].toFixed(5)}`, place: p }], own: true, ...(table && { actions: [{ label: sheetDict[d.lang].save, icon: Download, run: () => exported(own.get().table!, d.lang, own.get().name.replace(/\.[^.]+$/, '')) }] }) });
  if (where) d.map.flyTo({ center: at, zoom: sure === 'rough' ? 12 : 15 });
}
type Thing = { name: string; at: LngLat | null } & ({ row: number } | { place: Saved });
/** The open table comes first: it is what the user sees. */
function things(word: string): Thing[] {
  const { table, spots } = own.get();
  const rows = table ? chosenOf(word, table.cells.map((_, row): Thing => ({ name: nameOf(table, row), at: spots[row]?.at ?? null, row })), (x) => x.name) : [];
  return rows.length ? rows : chosenOf(word, (places.get().items ?? []).map((p): Thing => ({ name: p.name, at: p.position, place: p })), (x) => x.name);
}
async function one(word: string, d: Doing, then: (x: Thing) => void | Promise<void>) {
  const t = sheetDict[d.lang].edit;
  const list = things(word);
  if (!list.length) return d.answer({ title: t.noneSuch(word), text: t.noneSuchText, own: true });
  if (list.length === 1) return then(list[0]!);
  d.answer({ title: t.several(list.length), text: t.severalText, rows: list.slice(0, MOST).map((x) => ({ name: x.name, value: 'row' in x ? sheetDict[d.lang].check.row(x.row + 1) : x.place.note, run: () => void then(x) })), own: true });
}
function rename(from: string, to: string, d: Doing) {
  const t = sheetDict[d.lang].edit;
  return one(from, d, (x) => {
    const done = () => tellOr(d, { title: t.renamed(x.name, to), text: 'row' in x ? t.toTable : '', own: true, rows: x.at ? [{ name: to, value: '', place: placeOf(to, x.at) }] : undefined });
    if ('row' in x) {
      const { table, spots } = own.get();
      const c = (['name', 'address', 'city'] as const).map((r) => roleOf(table!, r)).find((i) => i >= 0 && table!.cells[x.row]![i] !== null) ?? table!.cells[x.row]!.findIndex((v) => v !== null);
      if (c < 0) return d.answer({ title: t.noTitle, text: '', own: true });
      replace(t.did.rename(to), { table: rowed(table!, table!.cells.map((r, i) => (i === x.row ? r.map((v, k) => (k === c ? to : v)) : r)), spots), spots });
      return done();
    }
    const { id, ...draft } = x.place;
    return updatePlace(id, { ...draft, name: to }).then(() => {
      did({ what: t.did.rename(to), undo: () => updatePlace(id, draft) });
      done();
    }, (e: unknown) => tellOr(d, { title: t.failed, text: explain(e).title, own: true }));
  });
}
/** While the request is carried out the answer is its own; after a press it takes the place of what was said. */
const tellOr = (d: Doing, a: Answer) => (nano.get().phase === 'done' ? tell(a) : d.answer(a));
function remove(word: string, d: Doing) {
  const t = sheetDict[d.lang].edit;
  return one(word, d, (x) => {
    const go = () => {
      if ('row' in x) {
        const { table, spots } = own.get();
        // The table may have become another one since the question.
        if (!table || nameOf(table, x.row) !== x.name) return tell({ title: t.noneSuch(x.name), text: t.noneSuchText });
        const next = spots.filter((_, i) => i !== x.row);
        replace(t.did.remove(x.name), { table: rowed(table, table.cells.filter((_, i) => i !== x.row), next), spots: next });
        return tell({ title: t.removed(x.name), text: t.toTable });
      }
      const { id: _, ...draft } = x.place;
      removePlace(x.place).then(() => {
        did({ what: t.did.remove(x.name), undo: () => addPlace(draft) });
        tell({ title: t.removed(x.name), text: '' });
      }, (e: unknown) => tell({ title: t.failed, text: explain(e).title }));
    };
    tellOr(d, { title: t.remove(x.name), text: 'row' in x ? t.removeTable : t.removePlaces, rows: x.at ? [{ name: x.name, value: '', place: placeOf(x.name, x.at) }] : undefined, own: true, actions: [{ label: t.yes, icon: Trash2, run: go }, { label: t.no, icon: X, run: () => tell({ title: t.stays(x.name), text: '' }) }] });
  });
}

// --------------------------------------------------------------- documents --
function listOf(docs: readonly Doc[], d: Doing): Answer {
  const t = sheetDict[d.lang].docs;
  const show = (x: Doc) => () =>
    tell({
      title: x.name, text: `${x.place}. ${t.listText}`,
      rows: x.lines.slice(0, 30).map((l, i) => ({ name: l.slice(0, 300), value: t.part(i + 1) })),
      actions: [
        { label: t.opened, icon: Download, run: () => void import('./own-save').then((m) => m.saveBlob(x.file, x.name)) },
        { label: t.remove, icon: Trash2, run: () => void dropDoc(x.id).then(async () => {
          did({ what: t.did(x.name), undo: async () => void (await putDoc(x)) });
          const left = await allDocs();
          tell(left.length ? listOf(left, d) : { title: t.empty, text: t.emptyText });
        }) },
      ],
    });
  return { title: t.list(docs.length), text: t.listText, rows: docs.slice(0, MOST).map((x) => ({ name: x.name, value: x.place, run: show(x) })), own: true };
}
async function attach(to: string | null, d: Doing) {
  const t = sheetDict[d.lang].docs;
  const link = (name: string, at: LngLat): Answer => ({
    title: t.attach(name), text: t.attachText, own: true, rows: [{ name, value: '', place: placeOf(name, at) }],
    actions: [{ label: t.pick, icon: Paperclip, run: () => pickFiles(`${PAPERS},.xlsx,.csv`, true, (files) => void keep(files, name, at, d)) }],
  });
  if (!to) {
    const last = d.last?.places.at(-1);
    const { card, table, spots } = own.get();
    const row = card !== null && table && spots[card] ? { name: nameOf(table, card), at: spots[card]!.at } : null;
    const p = row ?? last ?? { name: d.map.camera().center.map((x) => x.toFixed(4)).reverse().join(', '), at: freeCentre() };
    return d.answer(link(p.name, p.at));
  }
  const mine = things(to).filter((x) => x.at);
  if (mine.length > 1) return one(to, d, (x) => tellOr(d, link(x.name, x.at!)));
  const p = mine[0] ?? (await find(to, d.lang, null, d.signal));
  if (d.signal.aborted) return;
  const e = sheetDict[d.lang].edit;
  d.answer(p?.at ? link(p.name, p.at) : { title: e.noneSuch(to), text: e.noneSuchText, own: true });
}
async function keep(files: readonly File[], place: string, at: LngLat, d: Doing) {
  const t = sheetDict[d.lang].docs;
  const rows: { name: string; value: string }[] = [];
  let good = 0;
  for (const f of files) {
    try {
      const doc = await keepDoc(f, place, at);
      did({ what: t.did(f.name), undo: async () => void (await dropDoc(doc.id)) });
      good++;
      rows.push({ name: f.name, value: '✓' });
    } catch (e) {
      const { ownDict } = await import('../../i18n/nano-own');
      const fault = e instanceof Error && 'fault' in e ? (ownDict[d.lang].faults as Record<string, string>)[String(e.fault)] : null;
      rows.push({ name: f.name, value: e instanceof RangeError ? t.wide : (fault ?? sheetDict[d.lang].edit.failed) });
    }
  }
  const first = files[0]!.name;
  tell({ title: good ? t.kept(files.length > 1 ? `${first}…` : first, place) : t.failed(first), text: t.attachText, rows, actions: [{ label: t.pick, icon: good ? Check : Paperclip, run: () => pickFiles(`${PAPERS},.xlsx,.csv`, true, (list) => void keep(list, place, at, d)) }] });
}
