import { Button, TextField } from '@jafari/maps-ui';
import { useEffect, useState } from 'react';
import { useLang, useT } from '../../i18n';
import type { Vehicle } from '../../lib/api';
import { num } from '../../i18n/plural';
import { refine, type Size, SIZES, VEHICLE_MAX } from '../../lib/nav';
import { ToggleTile } from '../ToggleTile';

/** What the router takes for a field left empty (routing::vehicle::Vehicle). */
export const TYPICAL: Record<Size, number> = { height: 4, width: 2.55, length: 16.5, weight: 40, axle_load: 10 };

const read = (s: string) => Number(s.trim().replace(',', '.'));
/** The value as it goes into the request, or null when it cannot be used. */
export function parseSize(k: Size, s: string): number | null {
  const v = read(s);
  return s.trim() && v >= 0.01 && v <= VEHICLE_MAX[k] ? Math.round(v * 100) / 100 : null;
}

/** Applied as soon as a value makes sense: the route follows, like with every other choice here. */
export function VehicleForm({ value, rejected }: { value: Vehicle; rejected: boolean }) {
  const t = useT();
  const lang = useLang();
  const v = t.route.vehicle;
  const text = (k: Size) => (value[k] === undefined ? '' : num(lang, value[k], 2));
  const [draft, setDraft] = useState<Partial<Record<Size, string>>>({});
  // Values restored by the Back button or reset win over what was typed.
  useEffect(() => setDraft({}), [value]);
  const apply = (k: Size, s: string) => {
    const { [k]: _, ...rest } = value;
    const n = parseSize(k, s);
    if (!s.trim()) refine({ vehicle: rest, alt: 0 });
    else if (n !== null && n !== value[k]) refine({ vehicle: { ...rest, [k]: n }, alt: 0 });
    else if (n !== null) setDraft(({ [k]: __, ...d }) => d);
  };
  // An axle never carries more than the whole truck weighs; the router says no to that.
  const heavy = (value.axle_load ?? 0) > (value.weight ?? TYPICAL.weight);
  const weight = value.weight ?? TYPICAL.weight;
  const typical = (k: Size) => (k === 'axle_load' ? Math.min(TYPICAL.axle_load, weight) : TYPICAL[k]);
  return (
    <div className="section">
      <div className="section__head">
        <h3>{v.title}</h3>
        <Button variant="ghost" disabled={!Object.keys(value).length && !Object.keys(draft).length} onClick={() => (setDraft({}), refine({ vehicle: {}, alt: 0 }))}>
          {v.reset}
        </Button>
      </div>
      <div className="vehicle">
        {SIZES.map((k) => {
          const s = draft[k];
          const bad = s !== undefined && !!s.trim() && parseSize(k, s) === null;
          return (
            <TextField
              key={k}
              label={v[k]}
              inputMode="decimal"
              autoComplete="off"
              maxLength={6}
              placeholder={num(lang, typical(k), 2)}
              value={s ?? text(k)}
              error={bad || (k === 'axle_load' && heavy) ? v.range(num(lang, 0.01, 2), num(lang, k === 'axle_load' ? weight : VEHICLE_MAX[k], 2)) : null}
              onChange={(e) => setDraft({ ...draft, [k]: e.target.value })}
              onBlur={() => s !== undefined && apply(k, s)}
              onKeyDown={(e) => e.key === 'Enter' && s !== undefined && apply(k, s)}
            />
          );
        })}
        <div className="vehicle__hazmat">
          <ToggleTile
            label={v.hazmat}
            checked={!!value.hazmat}
            onChange={(on) => {
              const { hazmat: _, ...rest } = value;
              refine({ vehicle: on ? { ...rest, hazmat: true } : rest, alt: 0 });
            }}
          />
        </div>
      </div>
      <p className="muted small">{v.typical}</p>
      {rejected && (
        <p className="jm-field__error" role="alert">
          {t.route.badVehicle}. {t.route.badVehicleText}
        </p>
      )}
    </div>
  );
}
