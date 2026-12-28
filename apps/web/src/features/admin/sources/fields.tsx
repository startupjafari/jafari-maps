import type { Language } from '@jafari/maps';
import { Note, Select, Switch, Swatches, TextField } from '@jafari/maps-ui';
import { useEffect, useId, useRef } from 'react';
import { LANGUAGE_NAMES, useLang, useT } from '../../../i18n';
import { type Group, GROUPS, type License, type Names } from '../../../lib/sources';
import { COLORS } from '../../places/store';

const ORDER: readonly Language[] = ['kk', 'ru', 'en'];
/** One name is enough: the others fall back to it. The language of the person comes first. */
export function NameFields({ value, onChange }: { value: Names; onChange(n: Names): void }) {
  const t = useT();
  const lang = useLang();
  const d = t.admin.sources;
  const some = Object.values(value).some((x) => x?.trim());
  return (
    <>
      {[lang, ...ORDER.filter((l) => l !== lang)].map((l, i) => (
        <TextField
          key={l}
          label={`${d.name}, ${LANGUAGE_NAMES[l]}`}
          hint={i === 0 ? d.nameHint : undefined}
          value={value[l] ?? ''}
          maxLength={120}
          required={i === 0 && !some}
          onChange={(e) => onChange({ ...value, [l]: e.target.value })}
        />
      ))}
    </>
  );
}
export const cleanNames = (n: Names): Names => Object.fromEntries(Object.entries(n).flatMap(([k, v]) => (v?.trim() ? [[k, v.trim()]] : [])));

export function LookFields({ group, color, onGroup, onColor }: { group: string; color: string; onGroup(g: Group): void; onColor(c: string): void }) {
  const t = useT();
  const d = t.admin.sources;
  return (
    <>
      <Select<Group> label={d.group} value={group as Group} onChange={onGroup} options={GROUPS.map((g) => ({ value: g, label: d.groups[g] }))} />
      <div className="jm-field">
        <span className="jm-field__label">{d.color}</span>
        <Swatches label={d.color} value={color} onChange={onColor} options={COLORS.map((c) => ({ value: c.value, label: t.colors[c.key] }))} />
      </div>
    </>
  );
}

/** What well-known licences allow; anything else is told by the person who has read the terms. */
const KNOWN = {
  'CC0-1.0': 'https://creativecommons.org/publicdomain/zero/1.0/',
  'CC-BY-4.0': 'https://creativecommons.org/licenses/by/4.0/',
  'ODbL-1.0': 'https://opendatacommons.org/licenses/odbl/1-0/',
  'PDDL-1.0': 'https://opendatacommons.org/licenses/pddl/1-0/',
} as const;
type Known = keyof typeof KNOWN | 'own' | 'other';
const OWN = 'LicenseRef-Internal';

export const EMPTY_LICENSE: License = { id: OWN, attribution: '', url: '', store: true, redistribute: false, commercial: true };

export function LicenseFields({ value: v, onChange, rights = true }: { value: License; onChange(l: License): void; rights?: boolean }) {
  const t = useT();
  const d = t.admin.sources;
  const kind: Known = v.id in KNOWN ? (v.id as Known) : v.id === OWN ? 'own' : 'other';
  const set = (p: Partial<License>) => onChange({ ...v, ...p });
  return (
    <>
      <Select<Known>
        label={d.license}
        value={kind}
        onChange={(k) =>
          k === 'own'
            ? set({ id: OWN, url: '', store: true, redistribute: false, commercial: true })
            : k === 'other'
              ? set({ id: '', url: '', store: false, redistribute: false, commercial: false })
              : set({ id: k, url: KNOWN[k], store: true, redistribute: true, commercial: true })
        }
        options={[{ value: 'own', label: d.licenseOwn }, ...Object.keys(KNOWN).map((k) => ({ value: k as Known, label: k })), { value: 'other', label: d.licenseOther }]}
      />
      {kind === 'other' && <TextField label={d.licenseId} hint={d.licenseIdHint} value={v.id} required maxLength={64} pattern="[A-Za-z0-9.\-+]+" onChange={(e) => set({ id: e.target.value })} />}
      <TextField label={d.attribution} hint={d.attributionHint} value={v.attribution} required maxLength={300} onChange={(e) => set({ attribution: e.target.value })} />
      {kind === 'other' && <TextField label={d.licenseUrl} type="url" value={v.url} placeholder="https://" required maxLength={500} onChange={(e) => set({ url: e.target.value })} />}
      {rights && kind === 'other' && (
        <div role="group" aria-label={d.rightsTitle}>
          <span className="jm-field__label">{d.rightsTitle}</span>
          <p className="jm-field__hint">{d.rightsHint}</p>
          {(['store', 'redistribute', 'commercial'] as const).map((k) => (
            <Switch key={k} label={d.rights[k]} checked={v[k]} onChange={(on) => set({ [k]: on })} />
          ))}
        </div>
      )}
    </>
  );
}

export function TextArea({ label, hint, error, value, rows = 2, onChange, ...rest }: { label: string; hint?: string; error?: string | null; value: string; rows?: number; required?: boolean; placeholder?: string; onChange(v: string): void }) {
  const id = useId();
  return (
    <div className="jm-field">
      <label className="jm-field__label" htmlFor={id}>
        {label}
      </label>
      <textarea
        id={id}
        className="jm-input"
        rows={rows}
        spellCheck={false}
        value={value}
        aria-invalid={!!error || undefined}
        aria-describedby={[hint && `${id}h`, error && `${id}e`].filter(Boolean).join(' ') || undefined}
        onChange={(e) => onChange(e.target.value)}
        {...rest}
      />
      {hint && (
        <p id={`${id}h`} className="jm-field__hint">
          {hint}
        </p>
      )}
      {error && (
        <p id={`${id}e`} className="jm-field__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** Whom new data is open to. Closed unless it is said otherwise: what was public once cannot be taken back. */
export function AudienceField({ open, onChange }: { open: boolean; onChange(open: boolean): void }) {
  const d = useT().admin.sources;
  const said = useRef<HTMLDivElement>(null);
  // The field is the last of a long form: its warning must not stay below the edge.
  useEffect(() => {
    if (open) said.current?.scrollIntoView({ block: 'nearest' });
  }, [open]);
  return (
    <div className="stack stack--tight">
      <Select<'staff' | 'all'> label={d.seenBy} value={open ? 'all' : 'staff'} options={[{ value: 'staff', label: d.staff }, { value: 'all', label: d.anyone }]} onChange={(v) => onChange(v === 'all')} />
      <div role="status" ref={said}>
        {open ? <Note tone="warning">{d.publicHint}</Note> : <p className="jm-field__hint">{d.staffHint}</p>}
      </div>
    </div>
  );
}
