import type { LngLat } from '@jafari/maps';
import { IconButton } from '@jafari/maps-ui';
import { Crosshair, GripVertical, LocateFixed, X } from 'lucide-react';
import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from 'react';
import { useT } from '../../i18n';
import { formatCoords, parseCoords } from '../../lib/geo';
import { usePlaces } from '../places/store';
import { locate } from '../../map/me';
import { HitBody, RowBody } from '../search/SearchSheet';
import { usePlaceSearch } from '../search/usePlaceSearch';
import { letter } from './store';

interface Props {
  index: number;
  count: number;
  value: LngLat | null;
  label: string;
  onPick(p: LngLat, label?: string): void;
  onRemove?(): void;
  onMove(to: number): void;
  grip(e: PointerEvent): void;
  lifted: boolean;
  shift: number;
  onFocus(): void;
}

/** One point of the trip: a combobox with places, own favourites and "me". */
export function PointField({ index, count, value, label, onPick, onRemove, onMove, grip, lifted, shift, onFocus }: Props) {
  const t = useT();
  const id = `via-${index}`;
  const l = letter(index);
  const role = index === 0 ? t.route.from : index === count - 1 ? t.route.to : t.route.through;
  const [text, setText] = useState(label);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const saved = usePlaces((s) => s.items);
  useEffect(() => setText(label), [label, value]);

  const edited = open && text !== label;
  const coords = edited ? parseCoords(text) : null;
  const { data } = usePlaceSearch(edited && !coords ? text : '', { limit: 6, delay: 140, keep: true });
  const pick = (p: LngLat, name?: string) => {
    setOpen(false);
    onPick(p, name);
    input.current?.blur();
  };
  type Row = { key: string; body: React.ReactNode; run(): void };
  const needle = edited ? text.trim().toLowerCase() : '';
  const rows: Row[] = coords
    ? [{ key: 'coords', body: <RowBody icon={Crosshair} title={formatCoords(coords)} text={t.search.coords} />, run: () => pick(coords) }]
    : [
        ...(needle
          ? []
          : [
              {
                key: 'me',
                body: <RowBody icon={LocateFixed} title={t.route.me} />,
                run: () => {
                  setOpen(false);
                  void locate().then((p) => p && pick(p, t.route.me));
                },
              },
            ]),
        ...(saved ?? [])
          .filter((p) => !needle || p.name.toLowerCase().includes(needle))
          .slice(0, 3)
          .map((p) => ({ key: p.id, body: <RowBody title={p.name} text={p.note || t.places.tab} />, run: () => pick(p.position, p.name) })),
        ...(needle.length >= 2 ? (data ?? []) : []).map((h) => ({ key: h.id, body: <HitBody hit={h} />, run: () => pick(h.position, h.name || h.address || undefined) })),
      ];

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      setOpen(true);
      setActive((active + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % Math.max(1, rows.length));
    } else if (e.key === 'Enter' && open) {
      e.preventDefault();
      rows[active]?.run();
    } else if (e.key === 'Escape' && open) {
      e.stopPropagation();
      setOpen(false);
      setText(label);
    }
  };

  return (
    <li className="via" data-lifted={lifted || undefined} style={shift ? { translate: `0 ${shift}px` } : undefined}>
      <button
        type="button"
        className="via__grip"
        aria-label={t.route.move(l)}
        onPointerDown={grip}
        onKeyDown={(e) => {
          const to = index + ({ ArrowUp: -1, ArrowDown: 1 }[e.key] ?? 0);
          if (to === index || to < 0 || to >= count) return;
          e.preventDefault();
          onMove(to);
        }}
      >
        <span className="via__letter">{l}</span>
        <GripVertical size={16} aria-hidden />
      </button>
      <div className="via__field">
        <label className="jm-sr" htmlFor={id}>
          {t.route.point(l)}, {role}
        </label>
        <input
          ref={input}
          id={id}
          className="jm-input"
          role="combobox"
          autoComplete="off"
          spellCheck={false}
          maxLength={200}
          aria-autocomplete="list"
          aria-expanded={open && rows.length > 0}
          aria-controls={`${id}-list`}
          aria-activedescendant={open && rows[active] ? `${id}-${active}` : undefined}
          placeholder={role}
          value={text}
          onFocus={(e) => {
            e.target.select();
            setOpen(true);
            setActive(0);
            onFocus();
          }}
          onBlur={() => {
            setOpen(false);
            setText(label);
          }}
          onChange={(e) => {
            setText(e.target.value);
            setOpen(true);
            setActive(0);
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      {onRemove && <IconButton label={t.route.remove(l)} icon={X} size={18} onClick={onRemove} />}
      {open && rows.length > 0 && (
        <ul id={`${id}-list`} role="listbox" aria-label={t.route.point(l)} className="via__list list" onPointerDown={(e) => e.preventDefault()}>
          {rows.map((r, i) => (
            <li
              key={r.key}
              id={`${id}-${i}`}
              role="option"
              aria-selected={i === active}
              data-active={i === active || undefined}
              className="row"
              onPointerMove={() => setActive(i)}
              onClick={r.run}
            >
              {r.body}
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}
