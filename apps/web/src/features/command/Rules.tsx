import type { Overlay } from '@jafari/maps';
import { Button, ConfirmDialog, IconButton, Note, Segmented, Select, State, Switch, TextField, toast } from '@jafari/maps-ui';
import { ArrowLeft, BellPlus, Crosshair, ListChecks, Pencil, Scan, Trash2, Undo2 } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import { useT } from '../../i18n';
import { useFormat } from '../../lib/format';
import { explain } from '../../lib/errors';
import { densify, selfIntersects } from '../../lib/geo';
import { usePhone } from '../../lib/media';
import { canEditLayers, useSession } from '../../lib/session';
import { freeCentre, useMapClick, useMapColors, useOverlay, usePins, viewBounds } from '../../map/controller';
import { useLayers } from '../places/layers';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { ToggleTile } from '../ToggleTile';
import { type Area, crossesDateLine, deleteWatch, getWatches, KINDS, type Kind, LEVELS, type Level, saveWatch, type Watch } from './model';
import { Trouble } from './parts';
import { command, type Draft, draftOf, usePoll, useCommand, useWords } from './store';

const RING = 500;

export function Rules() {
  const w = useWords();
  const r = w.rules;
  const editor = useSession((s) => canEditLayers(s.user));
  const draft = useCommand((s) => s.draft);
  if (!editor) return <State icon={ListChecks} title={r.viewer} text={r.viewerText} />;
  return draft ? <Form draft={draft} /> : <List />;
}

function List() {
  const w = useWords();
  const r = w.rules;
  const t = useT();
  const f = useFormat();
  const poll = usePoll('watches', getWatches);
  const layers = useLayers((s) => s.items);
  const [remove, setRemove] = useState<Watch | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const list = poll.data;
  const colors = useMapColors();
  const rings = useMemo(() => (list ?? []).flatMap((x) => (x.enabled && x.area && 'polygon' in x.area && x.area.polygon.length > 2 ? [ringOf(x.area.polygon)] : [])), [list]);
  useOverlay('command/rules', useMemo((): Overlay | null => (rings.length ? { type: 'line', coordinates: rings, color: colors.measure, width: 2, order: 28, outline: { color: colors.casing, width: 1.5 } } : null), [rings, colors]));
  if (!list) return poll.error ? <Failure error={poll.error} retry={poll.reload} /> : <ListSkeleton rows={4} />;
  const where = (a: Area | null) =>
    !a ? r.everywhere : 'polygon' in a ? r.polygonOf(a.polygon.length) : r.nearLayer(layers?.find((l) => l.id === a.layer)?.name ?? r.hiddenLayer, f.distance(a.radius_km * 1000));
  const turn = async (x: Watch) => {
    setBusy(x.id);
    try {
      await saveWatch(x.id, { enabled: !x.enabled });
      poll.reload();
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    } finally {
      setBusy(null);
    }
  };
  return (
    <>
      <Trouble poll={poll} />
      <div className="pad">
        <Button variant="primary" block icon={BellPlus} onClick={() => command.set({ draft: { id: null, name: '', kinds: [], severity: 'warning', ...draftOf(null) } })}>
          {r.add}
        </Button>
      </div>
      {!list.length && <State icon={ListChecks} title={r.empty} text={r.emptyText} />}
      <ul aria-label={w.tabs.rules}>
        {list.map((x) => (
          <li key={x.id} className="section">
            <Switch label={x.name} hint={x.enabled ? undefined : r.off} checked={x.enabled} disabled={busy === x.id} onChange={() => void turn(x)} />
            <p className="small">
              {x.kinds.length % KINDS.length === 0 ? r.allKinds : x.kinds.map((k) => w.kinds[k]).join(', ')}. {w.levelsFrom[x.severity]}, {where(x.area)}.
            </p>
            {x.author && <p className="muted small">{r.author(x.author)}</p>}
            {x.layerMissing && <Note tone="warning">{r.missing}</Note>}
            {x.skipped > 0 && <Note tone="warning">{r.skipped(x.skipped)}</Note>}
            <div className="tiles">
              <Button icon={Pencil} aria-label={`${t.app.edit}: ${x.name}`} onClick={() => command.set({ draft: { id: x.id, name: x.name, kinds: x.kinds.length === KINDS.length ? [] : x.kinds, severity: x.severity, ...draftOf(x.area) } })}>
                {t.app.edit}
              </Button>
              <Button variant="danger" icon={Trash2} aria-label={`${t.app.delete}: ${x.name}`} onClick={() => setRemove(x)}>
                {t.app.delete}
              </Button>
            </div>
          </li>
        ))}
      </ul>
      <p className="pad muted small">{r.note}</p>
      {remove && (
        <ConfirmDialog
          title={r.deleteTitle}
          text={r.deleteText(remove.name)}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onClose={() => setRemove(null)}
          onConfirm={() => deleteWatch(remove.id).then(() => (toast(r.deleted), poll.reload()), (e: unknown) => Promise.reject(new Error(explain(e).title)))}
        />
      )}
    </>
  );
}

/** The server compares by straight sides on the map, and the side is drawn so. */
const ringOf = (p: Draft['polygon']) => [...p, p[0]!];

function Form({ draft: d }: { draft: Draft }) {
  const w = useWords();
  const r = w.rules;
  const t = useT();
  const layers = useLayers((s) => s.items) ?? [];
  // On a phone the keyboard would hide the map and the heading.
  const phone = usePhone();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = (patch: Partial<Draft>) => {
    setError(null);
    command.set({ draft: { ...d, ...patch } });
  };
  const close = () => command.set({ draft: null });
  const toggle = (k: Kind) => {
    const kinds = d.kinds.includes(k) ? d.kinds.filter((x) => x !== k) : [...d.kinds, k];
    set({ kinds: kinds.length === KINDS.length ? [] : kinds });
  };
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    let area: Area | null = null;
    if (d.mode === 'polygon') {
      const wrong = ringProblem(d.polygon);
      if (wrong) return setError(r[wrong]);
      area = { polygon: d.polygon };
    } else if (d.mode === 'layer') {
      const km = Number(d.radius.replace(',', '.'));
      if (!d.layer) return setError(r.needLayer);
      if (!(km >= 1 && km <= 500)) return setError(r.badRadius);
      area = { layer: d.layer, radius_km: km };
    }
    setBusy(true);
    try {
      await saveWatch(d.id, { name: d.name.trim(), kinds: [...d.kinds], severity: d.severity, area });
      toast(d.id ? r.saved : r.created);
      close();
    } catch (err) {
      const x = explain(err);
      setError([x.title, x.text].filter(Boolean).join('. '));
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit}>
      <div className="command__head">
        <IconButton label={t.app.back} icon={ArrowLeft} onClick={close} />
        <h3>{d.id ? r.edit : r.add}</h3>
      </div>
      <div className="section">
        <TextField label={r.name} value={d.name} required maxLength={120} autoFocus={!phone} onChange={(e) => set({ name: e.target.value })} />
        <div role="group" aria-label={r.kinds} className="stack stack--tight">
          <span className="jm-field__label">{r.kinds}</span>
          <div className="tiles">
            <ToggleTile label={r.allKinds} checked={!d.kinds.length} onChange={() => set({ kinds: [] })} />
            {KINDS.map((k) => (
              <ToggleTile key={k} label={w.kinds[k]} checked={d.kinds.includes(k)} onChange={() => toggle(k)} />
            ))}
          </div>
        </div>
        <Select<Level> label={r.level} value={d.severity} options={LEVELS.map((l) => ({ value: l, label: w.levels[l] }))} onChange={(severity) => set({ severity })} />
        <p className="muted small">{w.rule}</p>
      </div>
      <div className="section">
        <span className="jm-field__label">{r.area}</span>
        <Segmented label={r.area} value={d.mode} options={(['all', 'polygon', 'layer'] as const).map((m) => ({ value: m, label: r.areas[m] }))} onChange={(mode) => set({ mode })} />
        {d.mode === 'polygon' && <Polygon points={d.polygon} onChange={(polygon) => set({ polygon })} />}
        {d.mode === 'layer' &&
          (layers.length ? (
            <>
              <Select label={r.layer} value={d.layer} options={layers.map((l) => ({ value: l.id, label: l.name }))} onChange={(layer) => set({ layer })} />
              <TextField label={r.radius} type="number" inputMode="decimal" min={1} max={500} step="any" value={d.radius} onChange={(e) => set({ radius: e.target.value })} />
            </>
          ) : (
            <Note>{r.noLayers}</Note>
          ))}
      </div>
      <div className="section">
        {error && (
          <p className="jm-field__error" role="alert">
            {error}
          </p>
        )}
        <div className="tiles">
          <Button onClick={close}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {d.id ? t.app.save : r.create}
          </Button>
        </div>
      </div>
    </form>
  );
}

const ringProblem = (p: Draft['polygon']) => (p.length < 3 ? 'needMore' : p.length > RING ? 'tooMany' : crossesDateLine(p) ? 'dateLine' : selfIntersects(p) ? 'crossing' : null);

/** The area on the map: pressed, dragged, or made of the visible part of it. */
function Polygon({ points, onChange }: { points: Draft['polygon']; onChange(p: Draft['polygon']): void }) {
  const w = useWords();
  const r = w.rules;
  const t = useT();
  const colors = useMapColors();
  const add = (p: [number, number]) => points.length < RING && onChange([...points, p]);
  useMapClick((e) => {
    add(e.lngLat);
    return true;
  });
  const wrong = points.length > 2 ? ringProblem(points) : null;
  const line = useMemo((): Overlay | null => (points.length > 1 ? { type: 'line', coordinates: points.length > 2 ? ringOf(points) : densify(points), color: colors.measure, width: 3, order: 31, outline: { color: colors.casing, width: 1.5 } } : null), [points, colors]);
  const fill = useMemo((): Overlay | null => (points.length > 2 && !wrong ? { type: 'fill', coordinates: [ringOf(points)], color: colors.measure, opacity: 0.18, order: 30 } : null), [points, wrong, colors]);
  useOverlay('command/draft', line);
  useOverlay('command/draft-fill', fill);
  usePins(points.map((p, i) => ({ key: `v${i}`, position: p, kind: 'vertex', label: r.vertex(i + 1), onDragEnd: (to) => onChange(points.with(i, to)) })));
  const corners = () => {
    const b = viewBounds();
    if (!b) return;
    const [x0, y0, x1, y1] = b;
    const on = (x: number) => (x > 180 ? x - 360 : x);
    onChange([[on(x0), y0], [on(x1), y0], [on(x1), y1], [on(x0), y1]]);
  };
  return (
    <>
      <p className="muted small">{r.draw}</p>
      <p className="jm-num small" aria-live="polite">
        {r.vertices(points.length)}
      </p>
      {wrong && <Note tone="warning">{r[wrong]}</Note>}
      <div className="tiles">
        <Button icon={Scan} onClick={corners}>
          {r.corners}
        </Button>
        <Button icon={Crosshair} onClick={() => add(freeCentre())}>
          {t.measure.atCenter}
        </Button>
        <Button icon={Undo2} disabled={!points.length} onClick={() => onChange(points.slice(0, -1))}>
          {t.measure.undo}
        </Button>
        <Button icon={Trash2} disabled={!points.length} onClick={() => onChange([])}>
          {t.measure.clear}
        </Button>
      </div>
    </>
  );
}
