import { Button, ConfirmDialog, Dialog, IconButton, Note, Select, Skeleton, State, Swatches, TextField } from '@jafari/maps-ui';
import { Bookmark, Download, Eye, EyeOff, FileUp, Layers, LogIn, Maximize, Pencil, SlidersHorizontal, Trash2, Users } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { useT } from '../../i18n';
import { explain } from '../../lib/errors';
import { formatCoords } from '../../lib/geo';
import { type ExportFormat, writeGeoFile } from '../../lib/geofiles';
import { go, useNav } from '../../lib/nav';
import { usePlace } from '../../lib/place';
import { canEditLayers, useSession } from '../../lib/session';
import { download } from '../../lib/share';
import { useStore } from '../../lib/store';
import { reveal } from '../../map/controller';
import { openAuth } from '../auth/store';
import { seek } from '../object/seen';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { AccessDialog } from './AccessDialog';
import { fail, fitLayer, MB, openFiles, layerOpened } from './actions';
import { deleteLayer, ensureData, isShown, type LayerStyle, loadLayers, setAccess, setShown, styled, updateLayer, useLayers, type UserLayer } from './layers';
import { colorOf, type ColorKey, COLORS, loadPlaces, moveToAccount, type Place, removePlace, updatePlace, usePlaces } from './store';

export default function PlacesSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const layers = useRef<HTMLElement>(null);
  const opened = useStore(layerOpened, (s) => s.at);
  // On a phone the halves are one under the other: show where the file went.
  useEffect(() => {
    if (opened) layers.current?.scrollIntoView({ block: 'nearest' });
  }, [opened]);
  return (
    <Sheet id="places" title={t.places.title} onClose={onClose}>
      <div className="halves">
        <section className="half" aria-labelledby="places-saved">
          <h3 id="places-saved">{t.places.tab}</h3>
          <Places />
        </section>
        <section ref={layers} className="half" aria-labelledby="places-layers">
          <h3 id="places-layers">{t.places.layers}</h3>
          <LayerList />
        </section>
      </div>
    </Sheet>
  );
}

function Places() {
  const t = useT();
  const { items, error, remote, leftover } = usePlaces((s) => s);
  const [editing, setEditing] = useState<Place | null>(null);
  const [moving, setMoving] = useState(false);
  const elsewhere = useNav((n) => n.body !== null);
  const onBody = usePlace();
  if (error) return <Failure error={error} retry={() => void loadPlaces()} />;
  if (!items) return <Loading />;
  return (
    <>
      {leftover.length > 0 && (
        <div className="pad">
          <Button
            block
            loading={moving}
            onClick={async () => {
              setMoving(true);
              await moveToAccount().catch(fail);
              setMoving(false);
            }}
          >
            {t.places.move(leftover.length)}
          </Button>
        </div>
      )}
      {!items.length ? (
        <State icon={Bookmark} title={t.places.empty} text={t.places.emptyText} />
      ) : (
        <ul className="list">
          {items.map((p) => (
            <li key={p.id} className="item">
              <button
                type="button"
                className="row"
                onClick={() => {
                  // The card of another body goes there by itself: its zooms are not those of the Earth.
                  if (elsewhere) seek(p.position);
                  go({ panel: 'here', here: p.position });
                  if (!elsewhere) reveal(p.position, { force: true });
                }}
              >
                <span className="bullet" style={{ background: colorOf(p.color) }} aria-hidden />
                <span className="row__text">
                  <span className="row__title">{p.name}</span>
                  <span className="row__sub">{p.note || (elsewhere ? onBody(p.position, 4) : formatCoords(p.position))}</span>
                </span>
              </button>
              <IconButton label={`${t.app.edit}: ${p.name}`} icon={Pencil} size={18} onClick={() => setEditing(p)} />
              <IconButton
                label={`${t.app.delete}: ${p.name}`}
                icon={Trash2}
                size={18}
                onClick={(e) => {
                  const li = e.currentTarget.closest('li');
                  const next = li?.nextElementSibling ?? li?.previousElementSibling;
                  removePlace(p)
                    // The button goes away with its row: the keyboard stays in the list.
                    .then(() => (next?.querySelector('button') ?? document.querySelector<HTMLElement>('#sheet h2'))?.focus())
                    .catch(fail);
                }}
              />
            </li>
          ))}
        </ul>
      )}
      {!remote && (
        <div className="half__foot">
          <Button icon={LogIn} block onClick={openAuth}>
            {t.places.signIn}
          </Button>
          <p className="muted small">{t.places.local}</p>
        </div>
      )}
      {editing && <EditPlace place={editing} onClose={() => setEditing(null)} />}
    </>
  );
}

const Loading = () => {
  const t = useT();
  return (
    <div className="pad stack" role="status" aria-label={t.app.loading}>
      <Skeleton height={32} />
      <Skeleton height={32} />
      <Skeleton height={32} />
    </div>
  );
};

function EditPlace({ place, onClose }: { place: Place; onClose(): void }) {
  const t = useT();
  const id = useId();
  const [name, setName] = useState(place.name);
  const [note, setNote] = useState(place.note);
  const [color, setColor] = useState<ColorKey>(place.color);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog title={t.places.edit} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          setBusy(true);
          try {
            await updatePlace(place.id, { name: name.trim(), note: note.trim(), color, position: place.position });
            onClose();
          } catch (err) {
            fail(err);
            setBusy(false);
          }
        }}
      >
        <TextField label={t.places.name} value={name} maxLength={200} required onChange={(e) => setName(e.target.value)} />
        <div className="jm-field">
          <label className="jm-field__label" htmlFor={id}>
            {t.places.note} <span className="muted">({t.app.optional})</span>
          </label>
          <textarea id={id} className="jm-input" rows={3} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} />
        </div>
        <ColorField value={colorOf(color)} onChange={(v) => setColor(COLORS.find((c) => c.value === v)!.key)} />
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy} disabled={!name.trim()}>
            {t.app.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function ColorField({ value, onChange }: { value: string; onChange(v: string): void }) {
  const t = useT();
  return (
    <div className="jm-field">
      <span className="jm-field__label">{t.places.color}</span>
      <Swatches label={t.places.color} value={value} onChange={onChange} options={COLORS.map((c) => ({ value: c.value, label: t.colors[c.key] }))} />
    </div>
  );
}

function LayerList() {
  const t = useT();
  const state = useLayers((s) => s);
  const { items, error, remote } = state;
  const may = useSession((s) => !s.user || canEditLayers(s.user)) || !remote;
  const file = useRef<HTMLInputElement>(null);
  const [dialog, setDialog] = useState<{ kind: 'style' | 'export' | 'access' | 'delete'; layer: UserLayer } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  /** Dialogs and fitting need the geometry; a shared layer may not have it yet. */
  const withData = async (l: UserLayer, then: (l: UserLayer) => void) => {
    setBusy(l.id);
    try {
      const full = await ensureData(l.id);
      if (full) then(full);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };
  if (error) return <Failure error={error} retry={() => void loadLayers()} />;
  if (!items) return <Loading />;
  return (
    <>
      {!items.length ? (
        <State icon={Layers} title={t.layers.empty} text={may ? t.layers.emptyText : undefined} />
      ) : (
        <ul className="list">
          {items.map((l) => {
            const on = isShown(state, l.id);
            return (
              <li key={l.id} className="layer">
                <div className="layer__head">
                  <span className="bullet" style={{ background: l.style.color, opacity: on ? 1 : 0.35 }} aria-hidden />
                  <span className="row__text">
                    <span className="row__title">{l.name}</span>
                    <span className="row__sub">
                      {t.layers.features(l.count)}
                      {l.access && (l.access.users ? `, ${t.layers.access.some(l.access.users.length)}` : l.access.role !== 'viewer' && `, ${t.layers.access.short[l.access.role]}`)}
                    </span>
                  </span>
                  <IconButton
                    label={`${on ? t.layers.hide : t.layers.show}: ${l.name}`}
                    icon={on ? Eye : EyeOff}
                    size={18}
                    aria-busy={busy === l.id || undefined}
                    onClick={() => {
                      setShown(l.id, !on);
                      if (!on && !l.data) void withData(l, () => {});
                    }}
                  />
                </div>
                <div className="layer__tools" role="group" aria-label={t.layers.actions(l.name)}>
                  <IconButton label={t.layers.fit} icon={Maximize} size={18} onClick={() => void withData(l, (x) => (setShown(l.id, true), fitLayer(x)))} />
                  {may && <IconButton label={t.layers.style} icon={SlidersHorizontal} size={18} onClick={() => void withData(l, (layer) => setDialog({ kind: 'style', layer }))} />}
                  {may && l.access && <IconButton label={t.layers.access.title} icon={Users} size={18} onClick={() => setDialog({ kind: 'access', layer: l })} />}
                  <IconButton label={t.layers.export} icon={Download} size={18} onClick={() => void withData(l, (layer) => setDialog({ kind: 'export', layer }))} />
                  {may && <IconButton label={t.app.delete} icon={Trash2} size={18} onClick={() => setDialog({ kind: 'delete', layer: l })} />}
                </div>
              </li>
            );
          })}
        </ul>
      )}
      <div className="half__foot">
        {may && (
          <>
            <Button icon={FileUp} block onClick={() => file.current?.click()}>
              {t.layers.import}
            </Button>
            <input
              ref={file}
              type="file"
              hidden
              multiple
              accept=".geojson,.json,.gpx,.kml,application/geo+json,application/gpx+xml,application/vnd.google-earth.kml+xml"
              onChange={(e) => {
                const files = [...(e.target.files ?? [])];
                e.target.value = '';
                void openFiles(files);
              }}
            />
          </>
        )}
        <p className="muted small">
          {may && t.layers.importHint(MB)} {remote ? t.layers.remote : t.layers.local}
        </p>
      </div>
      {dialog?.kind === 'style' && <StyleDialog layer={dialog.layer} onClose={() => setDialog(null)} />}
      {dialog?.kind === 'access' && <AccessDialog name={dialog.layer.name} access={dialog.layer.access} save={(access) => setAccess(dialog.layer, access!)} onClose={() => setDialog(null)} />}
      {dialog?.kind === 'export' && <ExportDialog layer={dialog.layer} onClose={() => setDialog(null)} />}
      {dialog?.kind === 'delete' && (
        <ConfirmDialog
          title={t.layers.delete}
          text={t.layers.deleteText(dialog.layer.name)}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onConfirm={() => deleteLayer(dialog.layer.id).catch((e) => Promise.reject(new Error(explain(e).title)))}
          onClose={() => setDialog(null)}
        />
      )}
    </>
  );
}

function StyleDialog({ layer, onClose }: { layer: UserLayer; onClose(): void }) {
  const t = useT();
  const [name, setName] = useState(layer.name);
  const [style, setStyle] = useState<LayerStyle>(layer.style);
  const [busy, setBusy] = useState(false);
  const id = useId();
  const range = (key: 'width' | 'opacity', label: string, min: number, max: number, step: number, text: string) => (
    <div className="jm-field">
      <label className="jm-field__label range__label" htmlFor={`${id}${key}`}>
        {label} <span className="muted jm-num">{text}</span>
      </label>
      <input
        id={`${id}${key}`}
        className="range"
        type="range"
        min={min}
        max={max}
        step={step}
        value={style[key]}
        aria-valuetext={text}
        onChange={(e) => setStyle({ ...style, [key]: Number(e.target.value) })}
      />
    </div>
  );
  return (
    <Dialog title={t.layers.style} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!layer.data) return;
          setBusy(true);
          try {
            await updateLayer({ ...layer, data: layer.data, name: name.trim(), style });
            onClose();
          } catch (err) {
            fail(err);
            setBusy(false);
          }
        }}
      >
        <TextField label={t.layers.name} value={name} maxLength={120} required onChange={(e) => setName(e.target.value)} />
        <ColorField value={style.color} onChange={(color) => setStyle({ ...style, color })} />
        {range('width', t.layers.width, 1, 12, 1, `${style.width} px`)}
        {range('opacity', t.layers.opacity, 0.1, 1, 0.1, `${Math.round(style.opacity * 100)}\u00A0%`)}
        <svg viewBox="0 0 320 56" className="preview" aria-hidden>
          <path d="M20 40 100 14 170 38 300 18V56H20Z" fill={style.color} opacity={style.opacity * 0.22} />
          <path d="M20 40 100 14 170 38 300 18" fill="none" stroke={style.color} strokeWidth={style.width} opacity={style.opacity} strokeLinejoin="round" />
        </svg>
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy} disabled={!name.trim()}>
            {t.app.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

const MIME: Record<ExportFormat, string> = { geojson: 'application/geo+json', gpx: 'application/gpx+xml', kml: 'application/vnd.google-earth.kml+xml' };

function ExportDialog({ layer, onClose }: { layer: UserLayer; onClose(): void }) {
  const t = useT();
  const [format, setFormat] = useState<ExportFormat>('geojson');
  return (
    <Dialog title={`${t.layers.export}: ${layer.name}`} closeLabel={t.app.close} onClose={onClose}>
      <Select<ExportFormat>
        label={t.layers.format}
        value={format}
        onChange={setFormat}
        options={[
          { value: 'geojson', label: 'GeoJSON' },
          { value: 'gpx', label: 'GPX' },
          { value: 'kml', label: 'KML' },
        ]}
      />
      {format === 'gpx' && <Note>{t.layers.gpxNote}</Note>}
      <div className="jm-dialog__foot">
        <Button onClick={onClose}>{t.app.cancel}</Button>
        <Button
          variant="primary"
          icon={Download}
          onClick={() => {
            const data = layer.data;
            if (!data) return;
            const text = format === 'geojson' ? JSON.stringify(styled(data, layer.style)) : writeGeoFile(data, format, layer.name);
            download(`${layer.name}.${format}`, text, MIME[format]);
            onClose();
          }}
        >
          {t.layers.export}
        </Button>
      </div>
    </Dialog>
  );
}
