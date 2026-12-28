import { Button, Dialog, Note, Segmented, Select, TextField, toast } from '@jafari/maps-ui';
import { Database, Map as MapIcon } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { CLASS_KEYS, className } from '../../../i18n/classes';
import { anyName, saveTheme, type SourceState, type Theme } from '../../../lib/sources';
import { ToggleTile } from '../../ToggleTile';
import { cleanNames, LookFields, NameFields, TextArea } from './fields';
import { FormError, nameOfSource, sentence } from './parts';

const FRESH: Omit<Theme, 'id'> = { names: {}, group: 'services', color: '#6ca8ff', icon: 'map-pin', classes: [], source: null, filter: {}, min_zoom: 0, access: null };

/** A layer over what is already here: classes of the map, or a part of one source. */
export function ThemeDialog({ theme, sources, onClose, onSaved }: { theme?: Theme; sources: readonly SourceState[]; onClose(): void; onSaved(): void }) {
  const t = useT();
  const lang = useLang();
  const d = t.admin.sources;
  const [v, setV] = useState<Omit<Theme, 'id'>>(theme ?? FRESH);
  const [q, setQ] = useState('');
  const [kinds, setKinds] = useState(v.filter.kind?.join('\n') ?? '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = (p: Partial<Theme>) => {
    setError(null);
    setV({ ...v, ...p });
  };
  const usable = sources.filter((s) => s.current && s.definition.shape !== 'raster');
  const from = v.source === null ? 'map' : 'source';
  const source = sources.find((s) => s.definition.id === v.source);
  const word = q.trim().toLowerCase();
  const classes = CLASS_KEYS.map((id) => ({ id, name: className(id, lang) }))
    .filter((c) => !word || v.classes.includes(c.id) || c.name.toLowerCase().includes(word) || c.id.includes(word))
    .sort((a, b) => Number(v.classes.includes(b.id)) - Number(v.classes.includes(a.id)) || a.name.localeCompare(b.name));
  const categories = source?.definition.categories ?? [];
  const picked = v.filter.categories ?? [];
  const flip = (list: readonly string[], x: string) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);
  return (
    <Dialog title={theme ? d.editLayer : d.byTheme} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          if (from === 'map' && !v.classes.length) return setError(d.noClasses);
          setBusy(true);
          const kind = kinds.split(/[\s,]+/).filter(Boolean);
          try {
            await saveTheme(
              {
                names: cleanNames(v.names), group: v.group, color: v.color, icon: v.icon, min_zoom: v.min_zoom, access: v.access, source: v.source,
                classes: from === 'map' ? v.classes : [],
                filter: from === 'map' ? (kind.length ? { kind } : {}) : picked.length ? { categories: picked } : {},
              },
              theme?.id,
            );
            toast(d.saved);
            onSaved();
          } catch (x) {
            setError(sentence(x));
            setBusy(false);
          }
        }}
      >
        <NameFields value={v.names} onChange={(names) => set({ names })} />
        <Segmented
          label={d.from}
          value={from}
          options={[
            { value: 'map', label: d.ofMap, icon: MapIcon },
            { value: 'source', label: d.ofSource, icon: Database },
          ]}
          onChange={(x) => (x === 'map' ? set({ source: null, filter: {} }) : usable[0] ? set({ source: usable[0].definition.id, filter: {} }) : setError(d.noSourceData))}
        />
        {from === 'map' ? (
          <>
            <TextField label={d.classes} hint={d.classesHint(v.classes.length)} type="search" placeholder={d.classesFind} value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && e.preventDefault()} />
            {classes.length ? (
              <div className="tiles tiles--scroll" role="group" aria-label={d.classes}>
                {classes.map((c) => (
                  <ToggleTile key={c.id} label={c.name} checked={v.classes.includes(c.id)} onChange={() => set({ classes: flip(v.classes, c.id) })} />
                ))}
              </div>
            ) : (
              <p className="muted">{d.nothing}</p>
            )}
            <TextArea label={`${d.tags}, ${t.app.optional}`} hint={d.tagsHint} value={kinds} placeholder="amenity=dentist" onChange={setKinds} />
          </>
        ) : (
          <>
            <Select label={d.source} value={v.source!} onChange={(id) => set({ source: id, filter: {} })} options={(source && !usable.includes(source) ? [source, ...usable] : usable).map((s) => ({ value: s.definition.id, label: nameOfSource(s, lang) }))} />
            {categories.length > 0 ? (
              <div className="stack stack--tight">
                <span className="jm-field__label" id="theme-cats">
                  {d.onlyCategories}
                </span>
                <div className="tiles" role="group" aria-labelledby="theme-cats">
                  {categories.map((c) => (
                    <ToggleTile key={c.id} label={anyName(c.names, lang, c.id)} checked={picked.includes(c.id)} onChange={() => set({ filter: { categories: flip(picked, c.id) } })} />
                  ))}
                </div>
              </div>
            ) : (
              <Note>{d.noCategories}</Note>
            )}
          </>
        )}
        <LookFields group={v.group} color={v.color} onGroup={(group) => set({ group })} onColor={(color) => set({ color })} />
        <TextField label={d.minZoom} hint={d.minZoomHint} type="number" inputMode="numeric" min={0} max={20} required value={v.min_zoom} onChange={(e) => set({ min_zoom: Math.min(20, Math.max(0, Math.trunc(Number(e.target.value)) || 0)) })} />
        <FormError>{error}</FormError>
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {t.app.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
