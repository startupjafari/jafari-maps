import { Button, IconButton, Note, Skeleton, State } from '@jafari/maps-ui';
import { ChartColumn, ChevronDown, Database, EyeOff, Flame, Hexagon, Layers, SearchX, Users } from 'lucide-react';
import { type ReactNode, useDeferredValue, useEffect, useId, useMemo, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { date } from '../../i18n/plural';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { useFormat } from '../../lib/format';
import { layerIcon } from '../../lib/icons';
import { go, type Hexes, MAX_LAYERS, type Measure, useNav } from '../../lib/nav';
import { isAdmin, useSession } from '../../lib/session';
import { useSettings } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { cameraStore, mapState } from '../../map/controller';
import { Choice } from '../Choice';
import { followCatalog, isOn, refreshCatalog, useCatalog } from '../layers/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { ToggleTile } from '../ToggleTile';
import { CellCard } from './CellCard';
import { FlowSection } from './FlowSection';
import { Classes } from './Legend';
import { COLUMNS, ofObjects, sideOf } from './model';
import { choose, chooseLayer, countable, isPeople, retryHexes, setWords, takeOff, useChoice, useHexes, useWords } from './store';
import { unitOf } from './words';
import './analytics.css';

const LOOKS = [
  { id: 'cells', icon: Hexagon },
  { id: 'columns', icon: ChartColumn },
  { id: 'heat', icon: Flame },
] as const;

/** What can be asked with one press, the most wanted first. Each is a layer of the catalogue under its own name. */
const TOPICS = ['education', 'health', 'pharmacies', 'shops', 'food', 'transit', 'sport', 'fuel', 'parking'];
const PEOPLE = 'people';
/** How the same thing can be counted: the plain number first. */
const WAYS = { objects: ['count', 'per_thousand', 'density'], people: ['population', 'population_density'] } as const;

/** One question, one press, an answer on the map: what to show comes first, all the rest has a usual value and can be left alone. */
export default function AnalyticsSheet({ onClose }: { onClose(): void }) {
  const lang = useLang();
  const c = analyticsDict[lang];
  useEffect(followCatalog, []);
  const { on, hexes } = useChoice();
  const cell = useHexes((s) => s.cell);
  const pick = (look: Hexes['look']) => {
    choose({ ...hexes, look });
    // Seen from above a column is a cell.
    if (look === 'columns') tilt();
  };
  const ways = ofObjects(hexes.measure) ? WAYS.objects : WAYS.people;
  return (
    <Sheet id="analytics" title={c.title} onClose={onClose} mapFirst={cell?.id} actions={on && <IconButton label={c.off} icon={EyeOff} onClick={takeOff} />}>
      {on && cell && <CellCard cell={cell} hexes={hexes} />}
      <Topics on={on} hexes={hexes} />
      {on && (
        <>
          <Answer hexes={hexes} />
          <div className="section">
            <h3>{c.look}</h3>
            <Choice label={c.look} value={hexes.look} items={LOOKS.map(({ id, icon }) => ({ id, icon, label: c.looks[id], hint: c.lookHints[id] }))} onChange={(id) => pick(id as Hexes['look'])} />
          </div>
          {hexes.look !== 'heat' && (
            <div className="section">
              <h3>{c.measure}</h3>
              <Choice label={c.measure} value={hexes.measure} items={ways.map((id) => ({ id, label: c.measures[id], hint: c.measureHints[id] }))} onChange={(id) => choose({ ...hexes, measure: id as Measure })} />
            </div>
          )}
        </>
      )}
      <More title={c.layers} note={on && ofObjects(hexes.measure) ? c.layersOn(Object.keys(hexes.layers).length, MAX_LAYERS) : c.layersHint}>
        <Picker hexes={hexes} />
      </More>
      <More title={c.flows} note={c.flowsHint}>
        <FlowSection />
      </More>
    </Sheet>
  );
}

/** For those who need it: closed, it is one line. */
function More({ title, note, children }: { title: string; note: string; children: ReactNode }) {
  return (
    <details className="more">
      <summary>
        <span className="row__text">
          <span className="row__title">{title}</span>
          <span className="row__sub">{note}</span>
        </span>
        <ChevronDown size={18} aria-hidden />
      </summary>
      {children}
    </details>
  );
}

function Topics({ on, hexes }: { on: boolean; hexes: Hexes }) {
  const lang = useLang();
  const c = analyticsDict[lang];
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const fromMap = useMapLayers(layers);
  const items = [
    { id: PEOPLE, icon: Users, label: c.livePeople },
    ...TOPICS.flatMap((id) => {
      const l = layers.find((x) => x.id === id && countable(x));
      return l ? [{ id, icon: layerIcon(l.icon), label: nameOf(l.names, lang, id) }] : [];
    }),
  ];
  const ids = Object.keys(hexes.layers);
  const now = !on ? null : !ofObjects(hexes.measure) ? PEOPLE : ids.length === 1 && hexes.layers[ids[0]!] === true ? ids[0]! : null;
  const ask = (id: string) => choose(id === PEOPLE ? { ...hexes, measure: 'population' } : { ...hexes, measure: ofObjects(hexes.measure) ? hexes.measure : 'count', layers: { [id]: true } });
  return (
    <div className="section">
      <h3>{c.question}</h3>
      {!on && <p className="muted small">{c.choose}</p>}
      <Choice label={c.question} value={now} items={items} onChange={ask} />
      {fromMap && JSON.stringify(fromMap) !== JSON.stringify(on && ofObjects(hexes.measure) ? hexes.layers : null) && (
        <Button icon={Layers} block onClick={() => choose({ ...hexes, measure: ofObjects(hexes.measure) ? hexes.measure : 'count', layers: fromMap })}>
          {c.fromMap}
        </Button>
      )}
    </div>
  );
}

/** Of the map only what it was asked to show: rivers and forests are always there. */
function useMapLayers(all: readonly CatalogLayer[]): Hexes['layers'] | null {
  const map = useNav((n) => n.layers);
  const on = all.filter((l) => countable(l) && !isPeople(l) && l.id in map && isOn(l, map)).slice(0, MAX_LAYERS);
  return on.length ? Object.fromEntries(on.map((l) => [l.id, map[l.id]!])) : null;
}

/** From here on the globe is flat enough for columns to be seen only from the side. */
const FLAT = 5;
function tilt() {
  const { map } = mapState.get();
  if (map && map.camera().zoom >= FLAT && map.camera().pitch < 20) map.easeTo({ pitch: 50 }, 700);
}

function Answer({ hexes }: { hexes: Hexes }) {
  const t = useT();
  const lang = useLang();
  const f = useFormat();
  const c = analyticsDict[lang];
  const { shown, loading, error, waiting, cell } = useHexes((s) => s);
  const catalog = useCatalog((s) => s.catalog?.layers) ?? [];
  if (ofObjects(hexes.measure) && !Object.keys(hexes.layers).length)
    return (
      <div className="section">
        <Note>{c.noLayers}</Note>
      </div>
    );
  if (error?.code === 'no_population_data') return <NoPeople />;
  if (!shown)
    return error ? (
      <Failure error={error} retry={retryHexes} waiting={waiting} />
    ) : (
      <div className="section" role="status" aria-label={c.counting}>
        <Skeleton height={24} />
        <Skeleton height={24} width="70%" />
      </div>
    );
  const { data, look, measure } = shown;
  const objects = ofObjects(measure);
  const sourceName = (id: string) => (id === 'osm' ? 'OpenStreetMap' : ((l) => (l ? nameOf(l.source!.names, lang, l.source!.name) : id))(catalog.find((l) => l.source?.id === id)));
  return (
    <section className="section" aria-labelledby="hex-legend" aria-busy={loading}>
      <h3 id="hex-legend">
        {look === 'heat' ? c.legend : `${c.legend}: ${unitOf(c, data.unit)}`}
      </h3>
      {error && <Note tone="warning">{c.before}</Note>}
      {data.cells.length ? <Classes shown={shown} /> : <p className="muted small">{objects ? c.nothing : c.nobody}</p>}
      {look === 'heat' && data.cells.length > 0 && <p className="muted small">{c.relative}</p>}
      {look === 'columns' && <ColumnNotes cells={data.cells.length} />}
      {data.cells.length > 0 && look !== 'heat' && !cell && <p className="muted small">{c.cellHint}</p>}
      {data.withoutPeople > 0 && <p className="small">{c.withoutPeople(data.withoutPeople)}</p>}
      {data.estimated && <Note>{c.estimated}</Note>}
      {data.partial && (
        <div role="status">
          <Note>{c.partial}</Note>
        </div>
      )}
      {data.truncated && <Note tone="warning">{c.truncated}</Note>}
      {data.cells.length > 0 && (
        <details className="small-print">
          <summary>{c.about}</summary>
          {look !== 'heat' && (
            <>
              <p>
                {c.total}: <b className="jm-num">{objects ? c.objects(data.total) : c.people(data.total, f.number(data.total))}</b>
              </p>
              <p>
                {c.side(f.distance(sideOf(data.resolution)))}. {c.totalHint}
              </p>
            </>
          )}
          {data.sources.length > 0 && (
            <p className="wrap">
              {c.asOf}: {data.sources.map((s) => `${sourceName(s.id)}${s.observed ? `, ${date(lang, s.observed)}` : ''}`).join('; ')}
            </p>
          )}
        </details>
      )}
      <p className="jm-sr" role="status">
        {loading ? c.counting : data.cells.length ? `${c.measures[measure]}: ${c.cells(data.cells.length)}` : t.app.loading && (objects ? c.nothing : c.nobody)}
      </p>
    </section>
  );
}

/** Why the columns are not seen as columns, if they are not. */
function ColumnNotes({ cells }: { cells: number }) {
  const c = analyticsDict[useLang()];
  const profile = useSettings((s) => s.profile);
  const above = useStore(cameraStore, (x) => x.pitch < 1 && x.zoom >= FLAT);
  const most = COLUMNS[profile];
  if (!most) return <p className="muted small">{c.economy}</p>;
  return (
    <>
      <p className="muted small">{c.height}</p>
      {above && (
        <div className="theme__far">
          <span>{c.flat}</span>
          <Button variant="ghost" onClick={tilt}>
            {c.tilt}
          </Button>
        </div>
      )}
      {cells > most && <p className="muted small">{c.many(most)}</p>}
    </>
  );
}

/** Not zeros but the name of what to install. */
function NoPeople() {
  const c = analyticsDict[useLang()];
  const admin = useSession((s) => isAdmin(s.user));
  return (
    <State
      icon={Database}
      title={c.noPeople}
      text={`${c.noPeopleText(c.kz, c.world)}${admin ? '' : ` ${c.noPeopleAdmin}`}`}
      action={admin && <Button onClick={() => go({ admin: 'sources', source: 'kontur-population-kazakhstan' })}>{c.sources}</Button>}
    />
  );
}

/** The layers of the count: its own, they need not be on the map. */
function Picker({ hexes }: { hexes: Hexes }) {
  const t = useT();
  const lang = useLang();
  const c = analyticsDict[lang];
  const { catalog, error } = useCatalog((s) => s);
  const [text, setText] = useState('');
  const [open, setOpen] = useState<string | null>(null);
  const q = useDeferredValue(text).trim().toLocaleLowerCase(lang);
  const all = useMemo(() => (catalog?.layers ?? []).filter((l) => countable(l) && !isPeople(l)), [catalog]);
  const groups = useMemo(() => {
    const found = q ? all.filter((l) => [l.names, ...l.categories.map((k) => k.names)].flatMap((x) => Object.values(x)).join(' ').toLocaleLowerCase(lang).includes(q)) : all;
    const known = catalog?.groups ?? [];
    return [...known.map((g) => ({ ...g, layers: found.filter((l) => l.group === g.id) })), { id: '', names: {}, layers: found.filter((l) => !known.some((g) => g.id === l.group)) }].filter((g) => g.layers.length);
  }, [all, catalog, q, lang]);
  if (!catalog) return error && error.code !== 'preparing' ? <Failure error={error} retry={() => void refreshCatalog()} /> : <ListSkeleton rows={5} />;
  return (
    <section aria-label={c.layers}>
      <div className="section">
        <input className="jm-input" type="search" autoComplete="off" aria-label={c.find} placeholder={c.find} value={text} maxLength={60} onChange={(e) => setText(e.target.value)} />
      </div>
      {groups.map((g) => (
        <section key={g.id} className="themes" aria-label={nameOf(g.names, lang, t.catalog.other)}>
          <h3>{nameOf(g.names, lang, t.catalog.other)}</h3>
          <ul>
            {g.layers.map((l) => (
              <Row key={l.id} layer={l} hexes={hexes} open={open === l.id} onOpen={() => setOpen(open === l.id ? null : l.id)} />
            ))}
          </ul>
        </section>
      ))}
      {!groups.length && <State icon={SearchX} title={c.notFound} />}
    </section>
  );
}

function Row({ layer: l, hexes, open, onOpen }: { layer: CatalogLayer; hexes: Hexes; open: boolean; onOpen(): void }) {
  const lang = useLang();
  const t = useT();
  const c = analyticsDict[lang];
  const f = useFormat();
  const id = useId();
  const Icon = layerIcon(l.icon);
  const name = nameOf(l.names, lang, l.id);
  const choice = hexes.layers[l.id];
  const on = choice !== undefined;
  const words = useWords()[l.id] ?? '';
  const toggle = (kind: string) => {
    const all = l.categories.map((k) => k.id);
    const chosen = new Set(typeof choice === 'object' ? choice : all);
    if (!chosen.delete(kind)) chosen.add(kind);
    const list = all.filter((x) => chosen.has(x));
    chooseLayer(hexes, l.id, list.length === all.length ? true : list.length ? list : false);
  };
  return (
    <li className="theme" data-on={on || undefined}>
      <div className="theme__head">
        <button type="button" role="switch" className="theme__switch" aria-checked={on} aria-labelledby={id} onClick={() => chooseLayer(hexes, l.id, !on)}>
          <span className="theme__icon" style={{ color: l.color }}>
            <Icon size={20} aria-hidden />
          </span>
          <span className="theme__text">
            <span id={id} className="theme__name">
              {name}
            </span>
            <span className="theme__sub">
              {typeof choice === 'object' && <span>{choice.map((k) => nameOf(l.categories.find((x) => x.id === k)?.names ?? {}, lang, k)).join(', ')}</span>}
              {on && words.trim() && <span>«{words.trim()}»</span>}
            </span>
          </span>
          <span className="jm-switch__track" aria-hidden />
        </button>
        <IconButton label={c.settingsOf(name)} icon={ChevronDown} size={18} className="theme__more" aria-expanded={open} aria-controls={open ? `${id}-more` : undefined} onClick={onOpen} />
      </div>
      {open && (
        <div id={`${id}-more`} className="theme__more-body">
          <Words id={l.id} label={c.filter} value={words} />
          {l.categories.length > 1 && (
            <div className="stack stack--tight">
              <h4>{t.catalog.kinds}</h4>
              <div className="tiles" role="group" aria-label={t.catalog.kinds}>
                {l.categories.map((k) => (
                  <ToggleTile
                    key={k.id}
                    label={nameOf(k.names, lang, k.id)}
                    hint={k.count !== null ? f.number(k.count) : undefined}
                    checked={on && (typeof choice === 'object' ? choice.includes(k.id) : true)}
                    disabled={!on}
                    onChange={() => toggle(k.id)}
                  />
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </li>
  );
}

/** Written down when the typing rests. */
function Words({ id, label, value }: { id: string; label: string; value: string }) {
  const [text, setText] = useState(value);
  useEffect(() => {
    if (text === value) return;
    const timer = setTimeout(() => setWords(id, text), 400);
    return () => clearTimeout(timer);
  }, [text, id]);
  return <input className="jm-input" type="search" autoComplete="off" aria-label={label} placeholder={label} value={text} maxLength={100} onChange={(e) => setText(e.target.value)} />;
}
