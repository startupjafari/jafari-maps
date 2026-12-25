import { Button, IconButton, Note, Range, State } from '@jafari/maps-ui';
import { ChartColumn, ChevronDown, CloudSun, EyeOff, FolderOpen, Hexagon, Layers, Satellite, SearchX, Siren } from 'lucide-react';
import { useDeferredValue, useEffect, useId, useMemo, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { satelliteDict } from '../../i18n/satellite';
import { weatherDict } from '../../i18n/weather';
import { type CatalogLayer, isBase, type LayerMarks, nameOf } from '../../lib/catalog';
import { useFormat } from '../../lib/format';
import { distance, inBounds } from '../../lib/geo';
import { layerIcon } from '../../lib/icons';
import { go, useNav } from '../../lib/nav';
import { settings, useSettings, useTheme } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { markTitle } from '../../lib/thingName';
import { cameraStore, mapState } from '../../map/controller';
import { countable } from '../analytics/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { isPicture } from '../satellite/days';
import { ToggleTile } from '../ToggleTile';
import { isForecast } from '../weather/store';
import { ScaleKey } from '../weather/ScaleKey';
import { Issue, Timeline } from '../weather/Timeline';
import { Fresh, SourceLine, StatusTag } from './Fresh';
import { retryMarks, useMarks } from './marks';
import { openMark, openObject, shapePoints } from './pick';
import { categoryColor, ringLayers } from './rings';
import { allOff, choose, countOn, followCatalog, isOn, opacityOf, refreshCatalog, setFilter, setOpacity, toggleKind, useCatalog, useFilters, useOpacities } from './store';

export default function LayersSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const c = t.catalog;
  const lang = useLang();
  const { catalog, error } = useCatalog((s) => s);
  const choices = useNav((n) => n.layers);
  const [text, setText] = useState('');
  const [open, setOpen] = useState<string | null>(null);
  const q = useDeferredValue(text).trim().toLocaleLowerCase(lang);
  useEffect(followCatalog, []);

  const { groups, closed } = useMemo(() => {
    const all = catalog?.layers ?? [];
    const known = catalog?.groups ?? [];
    // A layer is found by its own name, its subcategories and its group, in any of the three languages.
    const words = (l: CatalogLayer) => [l.names, known.find((g) => g.id === l.group)?.names ?? {}, ...l.categories.map((k) => k.names)].flatMap((x) => Object.values(x)).join(' ').toLocaleLowerCase(lang);
    const found = q ? all.filter((l) => words(l).includes(q)) : all;
    const layers = found.filter((l) => !l.closed);
    const rest = layers.filter((l) => !known.some((g) => g.id === l.group));
    return {
      groups: [...known.map((g) => ({ ...g, layers: layers.filter((l) => l.group === g.id) })), { id: '', names: {}, layers: rest }].filter((g) => g.layers.length),
      closed: found.filter((l) => l.closed),
    };
  }, [catalog, q, lang]);
  const on = catalog ? countOn(catalog.layers, choices) : 0;

  return (
    <Sheet
      id="layers"
      title={c.title}
      heading={catalog && on > 0 && <p className="muted">{c.on(on)}</p>}
      onClose={onClose}
      actions={<IconButton label={c.off} icon={EyeOff} disabled={!Object.keys(choices).length} onClick={allOff} />}
    >
      {!catalog ? (
        error && error.code !== 'preparing' ? (
          <Failure error={error} retry={() => void refreshCatalog()} />
        ) : (
          <ListSkeleton rows={8} />
        )
      ) : !catalog.layers.length && !catalog.preparing ? (
        <State icon={Layers} title={c.empty} text={c.emptyText} />
      ) : (
        <>
          <div className="pad stack">
            <input className="jm-input" type="search" enterKeyHint="search" autoComplete="off" aria-label={c.find} placeholder={c.find} value={text} maxLength={60} onChange={(e) => setText(e.target.value)} />
            {error && error.code !== 'preparing' && (
              <div role="status">
                <Note tone="warning">{c.offline}</Note>
              </div>
            )}
            {catalog.counted && (
              <div role="status">
                <Note>{c.counted(catalog.counted.of, catalog.counted.all)}</Note>
              </div>
            )}
            {catalog.preparing && (
              <div role="status">
                <Note>
                  {t.errors.preparing}. {t.errors.preparingText}
                </Note>
              </div>
            )}
          </div>
          {!q && <Ways layers={catalog.layers} />}
          {groups.map((g) => (
            <section key={g.id} aria-labelledby={`layers-${g.id}`} className="themes">
              <h3 id={`layers-${g.id}`}>{nameOf(g.names, lang, c.other)}</h3>
              <ul>
                {g.layers.map((l) => (
                  <Theme key={l.id} layer={l} on={isOn(l, choices)} open={open === l.id} onOpen={() => setOpen(open === l.id ? null : l.id)} />
                ))}
              </ul>
            </section>
          ))}
          {!groups.length && !closed.length && q && <State icon={SearchX} title={c.none} text={c.noneText} />}
          {closed.length > 0 && <Closed key={String(!!q)} layers={closed} open={!!q} />}
          <div className="section">
            <Button icon={FolderOpen} block onClick={() => go({ panel: 'places' })}>
              {c.own}
            </Button>
            <Button icon={Siren} block onClick={() => go({ panel: 'command' })}>
              {t.menu.command}
            </Button>
          </div>
        </>
      )}
    </Sheet>
  );
}

/** Panels of their own: for what has a time, the forecast and the pictures of days, and for what can be counted. Only for what the server has. */
function Ways({ layers }: { layers: readonly CatalogLayer[] }) {
  const lang = useLang();
  const ways = [
    { panel: 'weather' as const, any: isForecast, icon: CloudSun, words: weatherDict[lang] },
    { panel: 'satellite' as const, any: isPicture, icon: Satellite, words: satelliteDict[lang] },
    { panel: 'analytics' as const, any: countable, icon: Hexagon, words: analyticsDict[lang] },
  ].filter((w) => layers.some(w.any));
  if (!ways.length) return null;
  return (
    <div className="pad tiles">
      {ways.map(({ panel, icon: Icon, words }) => (
        <button key={panel} type="button" className="tile choice" onClick={() => go({ panel })}>
          <Icon size={18} aria-hidden />
          <span>
            {words.open}
            <span className="jm-sr">. </span>
            <small>{words.openHint}</small>
          </span>
        </button>
      ))}
    </div>
  );
}

/** Data the map would have if its owner agreed: one line for those who only look at the map. */
function Closed({ layers, open: first }: { layers: CatalogLayer[]; open: boolean }) {
  const t = useT();
  const c = t.catalog;
  const lang = useLang();
  const id = useId();
  const [open, setOpen] = useState(first);
  return (
    <section className="themes">
      <button type="button" className="themes__fold" aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setOpen(!open)}>
        <span>{c.closedCount(layers.length)}</span>
        <ChevronDown size={18} aria-hidden />
      </button>
      {open && (
        <ul id={id} className="closed">
          {layers.map((l) => {
            const Icon = layerIcon(l.icon);
            return (
              <li key={l.id}>
                <Icon size={20} aria-hidden />
                <div className="stack stack--tight">
                  <p className="theme__name">{nameOf(l.names, lang, l.id)}</p>
                  <p className="muted small">
                    {l.closed && c.closed[l.closed.by]}. {nameOf(l.closed?.reason ?? {}, lang, '')}
                  </p>
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

function Theme({ layer: l, on, open, onOpen }: { layer: CatalogLayer; on: boolean; open: boolean; onOpen(): void }) {
  const t = useT();
  const c = t.catalog;
  const lang = useLang();
  const id = useId();
  const Icon = layerIcon(l.icon);
  const name = nameOf(l.names, lang, l.id);
  const far = useStore(cameraStore, (x) => x.zoom < l.minZoom);
  const bad = l.status === 'stale' || l.status === 'unavailable' || l.status === 'empty';
  // A source nobody has connected yet: the settings say why.
  const nothing = !on && l.origin === 'source' && l.status === 'empty';
  const repeated = useMarks((s) => s.shown[l.id]?.repeatedAll ?? 0);
  // A source knows all its objects; those of the map are counted map by map.
  const some = useCatalog((s) => l.origin === 'map' && !!s.catalog?.counted);
  return (
    <li className="theme" data-on={on || undefined}>
      <div className="theme__head">
        <button type="button" role="switch" className="theme__switch" aria-checked={on} aria-labelledby={id} aria-describedby={`${id}-n`} disabled={nothing} onClick={() => choose(l, on ? false : true)}>
          <span className="theme__icon" style={{ color: l.color }}>
            <Icon size={20} aria-hidden />
          </span>
          <span className="theme__text">
            <span id={id} className="theme__name">
              {name}
            </span>
            <span id={`${id}-n`} className="theme__sub">
              {l.count !== null && !l.statistics && l.geometry !== 'raster' && !(l.status === 'empty' && !l.count) && <span className="jm-num">{some ? c.totalSoFar(l.count) : c.total(l.count)}</span>}
              {on && repeated > 0 && <span className="jm-num">{c.repeatedAll(repeated)}</span>}
              {l.time?.kind === 'forecast' && <span>{c.isForecast}</span>}
              {bad && <StatusTag status={l.status} />}
            </span>
          </span>
          <span className="jm-switch__track" aria-hidden />
        </button>
        <IconButton label={c.settings(name)} icon={ChevronDown} size={18} className="theme__more" aria-expanded={open} aria-controls={open ? `${id}-more` : undefined} onClick={onOpen} />
      </div>
      {on && l.statistics && (
        <div className="theme__far">
          <Button variant="ghost" icon={ChartColumn} onClick={() => go({ panel: 'stats', area: null })}>
            {t.stats.open}
          </Button>
        </div>
      )}
      {on && far && (
        <div className="theme__far">
          <span>{c.closer}</span>
          <Button variant="ghost" onClick={() => mapState.get().map?.easeTo({ zoom: l.minZoom + 0.2 }, 500)}>
            {c.zoomIn}
          </Button>
        </div>
      )}
      {open && (
        <div id={`${id}-more`} className="theme__more-body">
          <Details layer={l} on={on} far={far} />
        </div>
      )}
    </li>
  );
}

const NONE: readonly CatalogLayer[] = [];
function Details({ layer: l, on, far }: { layer: CatalogLayer; on: boolean; far: boolean }) {
  const t = useT();
  const c = t.catalog;
  const lang = useLang();
  const f = useFormat();
  const choice = useNav((n) => n.layers[l.id]);
  const opacity = opacityOf(l, useOpacities());
  const landHidden = useSettings((s) => !s.groups.landcover);
  const base = isBase(l);
  const about = nameOf(l.about, lang, '');
  const colored = l.categories.some((k) => k.color);
  const theme = useTheme();
  const choices = useNav((n) => n.layers);
  const list = useCatalog((s) => s.catalog?.layers) ?? NONE;
  // Alone on the map, its rings are made of categories: the tiles are the key to their colours.
  const ringed = useMarks((s) => ringLayers(list, s.shown, (x) => isOn(x, choices)).map((x) => x.id).join()) === l.id;
  return (
    <>
      <div className="stack stack--tight">
        <p className="small">
          <StatusTag status={l.status} />
        </p>
        <p className="muted small">
          <Fresh time={l.time} />
        </p>
        {l.status !== 'current' && <p className="muted small">{c.statusText[l.status]}</p>}
        {about && <p className="muted small">{about}</p>}
      </div>
      {base && <p className="muted small">{c.base}</p>}
      {l.geometry === 'raster' && <p className="muted small">{c.coverage}</p>}
      {base && landHidden && l.classes.some((x) => x === 'forest' || x === 'park') && (
        <div className="theme__far">
          <span>{c.baseOff}</span>
          <Button
            variant="ghost"
            onClick={() => {
              settings.set({ groups: { ...settings.get().groups, landcover: true } });
              mapState.get().map?.setGroupVisible('landcover', true);
            }}
          >
            {c.baseShow}
          </Button>
        </div>
      )}
      {on && !base && !l.statistics && l.geometry !== 'raster' && !far && <Visible layer={l} />}
      {l.categories.length > 1 && !l.statistics && (
        <div className="stack stack--tight">
          <h4>{c.kinds}</h4>
          {base ? (
            <dl className="kinds">
              {l.categories.map((k) => (
                <div key={k.id}>
                  <dt>{nameOf(k.names, lang, k.id)}</dt>
                  <dd className="jm-num">{k.count !== null && f.number(k.count)}</dd>
                </div>
              ))}
            </dl>
          ) : (
            <div className="tiles" role="group" aria-label={c.kinds}>
              {l.categories.map((k) => (
                <ToggleTile
                  key={k.id}
                  label={nameOf(k.names, lang, k.id)}
                  hint={k.count !== null ? f.number(k.count) : undefined}
                  dot={colored ? (k.color ?? l.color) : ringed ? categoryColor(l, k.id, theme) : undefined}
                  checked={on && (typeof choice === 'object' ? choice.includes(k.id) : true)}
                  disabled={!on}
                  onChange={() => toggleKind(l, k.id)}
                />
              ))}
            </div>
          )}
        </div>
      )}
      {isForecast(l) && (
        <>
          {on && <Timeline layer={l} />}
          <Issue layer={l} />
          <ScaleKey layer={l} />
        </>
      )}
      {isPicture(l) && l.raster!.versions.length > 1 && (
        <Button icon={Satellite} onClick={() => (on || choose(l, true), go({ panel: 'satellite' }))}>
          {satelliteDict[lang].all}
        </Button>
      )}
      {l.legend.length > 0 && !isForecast(l) && !(colored && l.legend.length === l.categories.length) && (
        <div className="stack stack--tight">
          <h4>{c.legend}</h4>
          <ul className="legend">
            {l.legend.map((e, i) => (
              <li key={i}>
                <i style={{ background: e.color }} aria-hidden />
                {nameOf(e.names, lang, '—')}
              </li>
            ))}
          </ul>
        </div>
      )}
      <Range label={c.opacity} value={opacity} min={0.1} max={1} step={0.1} text={`${Math.round(opacity * 100)}\u00A0%`} onChange={(v) => setOpacity(l.id, v)} />
      {l.source && <SourceLine source={l.source} />}
    </>
  );
}

/** Rows before "Show more". */
const FIRST = 6;

/** The filter by name and what the layer shows in the window: the way to its objects without a mouse. */
function Visible({ layer: l }: { layer: CatalogLayer }) {
  const t = useT();
  const c = t.catalog;
  const lang = useLang();
  const filter = useFilters()[l.id] ?? '';
  const [text, setText] = useState(filter);
  const [all, setAll] = useState(false);
  const marks = useMarks((s) => s.shown[l.id]);
  const { loading, error, view } = useMarks((s) => s);
  useEffect(() => {
    const timer = setTimeout(() => setFilter(l.id, text), 300);
    return () => clearTimeout(timer);
  }, [text, l.id]);
  const rows = useMemo(() => (marks && view ? listed(l, marks, view.bbox) : []), [marks, view, l.id]);
  const kinds = new Map(l.categories.map((k) => [k.id, k.names]));
  return (
    <div className="stack stack--tight">
      <h4>{c.shown}</h4>
      <input className="jm-input" type="search" autoComplete="off" aria-label={`${c.filter}. ${c.filterHint}`} placeholder={c.filter} value={text} maxLength={100} onChange={(e) => setText(e.target.value)} />
      <p className="muted small jm-num" role="status">
        {marks ? (marks.total ? c.inView(marks.total) : loading ? c.loading : c.nothing) : error ? (error.code === 'preparing' ? t.errors.preparing : c.failed) : c.loading}
        {marks?.truncated && ` ${c.truncated}`}
        {!!marks?.repeated && <span className="cap">{c.repeated(marks.repeated)}</span>}
      </p>
      {error && !marks && (
        <Button onClick={retryMarks}>{t.app.retry}</Button>
      )}
      {rows.length > 0 && (
        <ul className="list--bleed">
          {rows.slice(0, all ? 100 : FIRST).map((r) => {
            const { title, original } = markTitle({ name: r.name, category: r.kind }, l, lang, t);
            const kind = r.kind && l.categories.length > 1 && !original ? nameOf(kinds.get(r.kind) ?? {}, lang, '') : '';
            return (
              <li key={r.key}>
                <button type="button" className="row" onClick={r.open}>
                  <span className="row__text">
                    <span className="row__title">{r.n > 1 ? c.group(r.n) : title || nameOf(l.names, lang, l.id)}</span>
                    {r.n === 1 && (original || kind) && <span className="row__sub">{original || kind}</span>}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {!all && rows.length > FIRST && (
        <Button variant="ghost" onClick={() => setAll(true)}>
          {t.app.more}
        </Button>
      )}
    </div>
  );
}

interface Row {
  key: string;
  n: number;
  name: string;
  kind: string | null;
  open(): void;
}
/** Nearest to the middle of the map first. */
function listed(l: CatalogLayer, m: LayerMarks, bbox: [number, number, number, number]): Row[] {
  const centre = cameraStore.get().center;
  const rows = [
    ...m.marks.map((x) => ({ key: x.id ?? x.at.join(), at: x.at, n: x.n, name: x.name, kind: x.category, open: () => openMark(l, x) })),
    ...m.shapes.map((x) => {
      const points = shapePoints(x);
      return { key: x.id, at: points[Math.floor(points.length / 2)]!, n: 1, name: x.name, kind: x.category, open: () => openObject(l, x.id) };
    }),
  ];
  return rows
    .filter((r) => inBounds(r.at, bbox))
    .map((r) => ({ ...r, d: distance(centre, r.at) }))
    .sort((a, b) => Number(a.n > 1) - Number(b.n > 1) || a.d - b.d);
}
