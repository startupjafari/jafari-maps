import { Button, IconButton, Note, Range, State, TextField, toast } from '@jafari/maps-ui';
import { ArrowDown, ArrowUp, ChevronDown, ChevronUp, Clapperboard, LocateFixed, Play, Plus, RefreshCw, Trash2 } from 'lucide-react';
import { useState, useSyncExternalStore } from 'react';
import { useLang } from '../../i18n';
import { tourDict } from '../../i18n/tour';
import { search } from '../../lib/api';
import { useDataset, useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { formatCoords, inBounds } from '../../lib/geo';
import { useStore } from '../../lib/store';
import { cameraStore, mapState, useMap } from '../../map/controller';
import { usePlaces } from '../places/store';
import { Sheet } from '../Sheet';
import { ToggleTile } from '../ToggleTile';
import { CITIES, cityOf } from './cities';
import { aroundHere, fromSpace, HOLD, MOST, placeByPlace, type Scene, WAY } from './scenes';
import { addScene, change, moveScene, patchScene, play, retake, tour, useTour } from './store';
import './tour.css';

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const useCalm = () =>
  useSyncExternalStore(
    (f) => {
      calm.addEventListener('change', f);
      return () => calm.removeEventListener('change', f);
    },
    () => calm.matches,
  );

export default function TourSheet({ onClose }: { onClose(): void }) {
  const c = tourDict[useLang()];
  const loop = useTour((s) => s.loop);
  const wide = useTour((s) => s.wide);
  const still = useCalm();
  return (
    <Sheet id="tour" title={c.title} onClose={onClose}>
      <div className="section">
        <p className="muted small">{c.openText}</p>
        {still && <Note>{c.reduced}</Note>}
      </div>
      <Ready />
      <Own />
      <div className="section">
        <div className="tiles">
          <ToggleTile label={c.loop} hint={c.loopHint} checked={loop} onChange={(v) => change({ loop: v })} />
          <ToggleTile label={c.wide} hint={c.wideHint} checked={wide} disabled={!document.fullscreenEnabled} onChange={(v) => change({ wide: v })} />
        </div>
      </div>
    </Sheet>
  );
}

/** Shows made of what is on the map and of what the map knows: a city that it does not find is not shown. */
function Ready() {
  const lang = useLang();
  const c = tourDict[lang];
  const f = useFormat();
  const map = useMap();
  const dataset = useDataset();
  const saved = usePlaces((s) => s.items) ?? [];
  const { loop, wide } = useTour((s) => s);
  const asked = dataset ? CITIES.filter((x) => inBounds(x.position, dataset.bbox)) : [];
  const { data } = useLoad(dataset && asked.length ? `tour ${dataset.id} ${dataset.version} ${lang}` : null, async (signal) =>
    (await Promise.all(asked.map((x) => search({ q: x.name, lang, near: x.position, limit: 10, dataset: dataset!.id }, signal).then((hits) => cityOf(x, hits))))).filter((x) => x !== null),
  );
  const cities = data ?? [];
  const here = () => mapState.get().map!.camera();
  const list = [
    { id: 'space', name: c.space, text: c.spaceText, make: () => fromSpace(c.space, here()) },
    { id: 'around', name: c.around, text: c.aroundText, make: () => aroundHere(c.around, here()) },
    cities.length > 1 && { id: 'cities', name: c.cities, text: c.citiesText(cities.map((x) => x.name).join(', ')), make: () => placeByPlace(cities, 13.5) },
    saved.length > 1 && { id: 'mine', name: c.mine, text: c.mineText(f.number(saved.length)), make: () => placeByPlace(saved, 15) },
  ].filter((x) => x !== false);
  return (
    <div className="section">
      <h3>{c.ready}</h3>
      <ul className="scenes list--bleed">
        {list.map(({ id, name, text, make }) => (
          <li key={id}>
            <button type="button" className="row" disabled={!map} onClick={() => play(make(), { loop, wide })}>
              <Play size={20} aria-hidden />
              <span className="row__text">
                <span className="row__title">
                  <span className="jm-sr">{c.play}: </span>
                  {name}
                </span>
                <span className="row__sub row__title--wrap">{text}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Own() {
  const c = tourDict[useLang()];
  const f = useFormat();
  const map = useMap();
  const { scenes, loop, wide, kept } = useTour((s) => s);
  const [open, setOpen] = useState<string | null>(null);
  const [say, setSay] = useState('');
  return (
    <div className="section">
      <h3>{c.own}</h3>
      {scenes.length ? (
        <ol className="scenes list--bleed">
          {scenes.map((s, i) => (
            <li key={s.id}>
              <button type="button" className="row" aria-expanded={open === s.id} onClick={() => setOpen(open === s.id ? null : s.id)}>
                <span className="jm-sr">{c.tune} </span>
                <span className="scenes__number jm-num">{f.number(i + 1)}</span>
                <span className="row__text">
                  <span className="row__title">{s.name}</span>
                  <span className="row__sub jm-num">
                    {formatCoords(s.center, s.zoom > 8 ? 3 : 2)}, {c.zoom(f.number(Math.round(s.zoom * 10) / 10))}
                  </span>
                </span>
                {open === s.id ? <ChevronUp size={18} aria-hidden /> : <ChevronDown size={18} aria-hidden />}
              </button>
              {open === s.id && <Editor scene={s} index={i} count={scenes.length} say={setSay} />}
            </li>
          ))}
        </ol>
      ) : (
        <State icon={Clapperboard} title={c.empty} text={c.emptyText} />
      )}
      <p className="jm-sr" role="status">
        {say}
      </p>
      <div className="actions">
        <Button
          icon={Plus}
          disabled={!map || scenes.length >= MOST}
          onClick={() => {
            const s = addScene();
            if (s) setSay(c.added(s.name));
          }}
        >
          {c.add}
        </Button>
        <Button variant="primary" icon={Play} disabled={!map || !scenes.length} onClick={() => play(scenes, { loop, wide })}>
          {c.play}
        </Button>
      </div>
      {scenes.length >= MOST && <p className="muted small">{c.full(f.number(MOST))}</p>}
      {!kept ? <Note tone="warning">{c.notKept}</Note> : scenes.length > 0 && <p className="muted small">{c.kept}</p>}
    </div>
  );
}

function Editor({ scene: s, index, count, say }: { scene: Scene; index: number; count: number; say(text: string): void }) {
  const lang = useLang();
  const c = tourDict[lang];
  const f = useFormat();
  const map = useMap();
  const moving = useStore(cameraStore, () => map?.isMoving() ?? false);
  const set = (patch: Partial<Scene>) => patchScene(s.id, patch);
  const move = (by: -1 | 1) => {
    const to = moveScene(s.id, by);
    if (to !== null) say(c.moved(s.name, f.number(to + 1)));
  };
  return (
    <div className="scene">
      <TextField label={c.name} value={s.name} maxLength={80} onChange={(e) => set({ name: e.target.value })} onBlur={() => !s.name.trim() && set({ name: c.scene(String(index + 1)) })} />
      <Range label={c.way} value={s.way ?? 0} min={0} max={WAY} step={1} text={s.way === null ? c.auto : c.seconds(f.number(s.way))} onChange={(v) => set({ way: v || null })} />
      <Range label={c.hold} value={s.hold} min={0} max={HOLD} step={1} text={!s.hold && s.orbit ? c.auto : c.seconds(f.number(s.hold))} onChange={(hold) => set({ hold })} />
      <Range label={c.orbit} value={s.orbit} min={0} max={360} step={15} text={s.orbit ? c.degrees(f.number(s.orbit)) : c.none} onChange={(orbit) => set({ orbit })} />
      {s.sun !== null && (
        <p className="muted small">{c.sun(new Intl.DateTimeFormat(lang === 'kk' ? 'ru' : lang, { dateStyle: 'short', timeStyle: 'short' }).format(s.sun))}</p>
      )}
      <div className="scene__buttons">
        <IconButton label={c.up} icon={ArrowUp} disabled={index === 0} onClick={() => move(-1)} />
        <IconButton label={c.down} icon={ArrowDown} disabled={index === count - 1} onClick={() => move(1)} />
        <IconButton label={c.here} icon={LocateFixed} disabled={!map} onClick={() => map?.flyTo({ center: s.center, zoom: s.zoom, bearing: s.bearing, pitch: s.pitch })} />
        <IconButton label={c.retake} icon={RefreshCw} disabled={!map || moving} onClick={() => (retake(s.id), say(c.retaken))} />
        <IconButton
          label={c.remove}
          icon={Trash2}
          onClick={() => {
            const { scenes } = tour.get();
            change({ scenes: scenes.filter((x) => x.id !== s.id) });
            toast(c.removed, {
              action: {
                label: c.undo,
                run: () => {
                  const now = tour.get().scenes;
                  if (!now.some((x) => x.id === s.id) && now.length < MOST) change({ scenes: [...now.slice(0, index), s, ...now.slice(index)] });
                },
              },
            });
          }}
        />
      </div>
    </div>
  );
}
