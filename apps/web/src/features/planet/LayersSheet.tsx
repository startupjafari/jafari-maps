import { Button, IconButton, Note, State } from '@jafari/maps-ui';
import { EyeOff, FolderOpen, SearchX } from 'lucide-react';
import { useDeferredValue, useEffect, useMemo, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { go, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { Sheet } from '../Sheet';
import { type BodyLayer, GROUPS, say } from './api';
import { useBody, useWords } from './body';
import { groupIcon } from './groups';
import { Details } from './LayerDetails';
import { LayerRow } from './LayerRow';
import { MissionLayers, type Part, partOf } from './MissionLists';
import { chosen as picked, useMissions } from './missions';
import { LANDINGS, MOST_LAYERS, putAway, putOn, TRACKS, turn } from './store';
import { useSunShines } from './SunOnBody';
import { useAmount } from './words';

/** All that lies over the picture of the ground: what has been measured, and what of the missions is known. */
export default function LayersSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const c = useWords();
  const lang = useLang();
  const { layers, missions } = useBody();
  const chosen = useNav((n) => n.bodyLayers);
  const [text, setText] = useState('');
  const [open, setOpen] = useState<string | null>(null);
  const q = useDeferredValue(text).trim().toLocaleLowerCase(lang);
  const over = layers.filter((l) => !l.base);
  const on = over.filter((l) => l.id in chosen).length;
  const others = Object.keys(chosen).filter((id) => !layers.some((l) => l.id === id));
  const { data } = useSunShines();
  const groups = useMemo(() => {
    const known: readonly string[] = GROUPS;
    // By its own name and that of its group, in any of the three languages.
    const words = (l: BodyLayer) => [...Object.values(l.names), c.groups[l.group] ?? ''].join(' ').toLocaleLowerCase(lang);
    const found = layers.filter((l) => !l.base && (!q || words(l).includes(q)));
    return [...GROUPS, ...new Set(found.map((l) => l.group).filter((g) => !known.includes(g)))].map((g) => [g, found.filter((l) => l.group === g)] as const).filter(([, list]) => list.length);
  }, [layers, q, c, lang]);
  const withMissions = missions && (!q || [c.missions.title, c.missions.landings, c.missions.tracks, c.missions.orbits].join(' ').toLocaleLowerCase(lang).includes(q));

  // An address with the missions, a press on a landing, a button of a card: the list opens on what was asked for, and the map shows it.
  const asked = useNav((n) => n.panel === 'missions');
  const id = useStore(picked, (s) => s.id);
  const list = useMissions(asked && missions).data;
  const [part, setPart] = useState<Part>(null);
  useEffect(() => {
    if (asked) turn([LANDINGS, TRACKS], true);
  }, [asked]);
  useEffect(() => {
    // A row that closes does not close the list it is in.
    if (asked && list) setPart((now) => (id === null ? (now ?? 'landings') : partOf(id, list)));
  }, [asked, id, list]);
  useEffect(() => () => void picked.set({ id: null }), []);
  return (
    <Sheet
      id="layers"
      title={t.catalog.title}
      heading={on + others.length > 0 && <p className="muted">{t.catalog.on(on + others.length)}</p>}
      onClose={onClose}
      actions={<IconButton label={t.catalog.off} icon={EyeOff} disabled={!on && !others.length} onClick={() => turn([...over.map((l) => l.id), ...others], false)} />}
      footer={
        <Button icon={FolderOpen} block onClick={() => go({ panel: 'places' })}>
          {t.catalog.own}
        </Button>
      }
    >
      <div className="pad stack">
        <input className="jm-input" type="search" enterKeyHint="search" autoComplete="off" aria-label={t.catalog.find} placeholder={t.catalog.find} value={text} maxLength={60} onChange={(e) => setText(e.target.value)} />
        {data && <p className="muted small">{c.time.even}</p>}
        {on >= MOST_LAYERS && <Note>{c.layers.most(MOST_LAYERS)}</Note>}
      </div>
      {withMissions && <MissionLayers part={part} onPart={setPart} />}
      {groups.map(([g, list]) => (
        <section key={g} className="themes">
          <h3>{c.groups[g] ?? g}</h3>
          <ul>
            {list.map((l) => (
              <Row key={l.id} layer={l} on={l.id in chosen} full={on >= MOST_LAYERS} open={open === l.id} onOpen={() => setOpen(open === l.id ? null : l.id)} />
            ))}
          </ul>
        </section>
      ))}
      {!groups.length && !withMissions && <State icon={SearchX} title={q ? t.catalog.none : c.layers.none} text={q ? c.layers.tryOther : c.layers.noneText} />}
    </Sheet>
  );
}

function Row({ layer: l, on, full, open, onOpen }: { layer: BodyLayer; on: boolean; full: boolean; open: boolean; onOpen(): void }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const name = say(l.names, lang, l.id);
  return (
    <LayerRow
      name={name}
      sub={
        <>
          {!!l.resolution_m && <span className="jm-num">{c.layers.perPixel(amount(l.resolution_m, 'm'))}</span>}
          {l.caveat && <span>{c.layers.readNote}</span>}
        </>
      }
      icon={groupIcon(l.group)}
      on={on}
      disabled={!on && full}
      onTurn={(yes) => (yes ? putOn(l) : putAway(l.id))}
      more={c.layers.about(name)}
      open={open}
      onOpen={onOpen}
    >
      <Details layer={l} on={on} />
    </LayerRow>
  );
}
