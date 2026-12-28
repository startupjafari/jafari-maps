import { Check, ChevronDown } from 'lucide-react';
import { type KeyboardEvent, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';

export interface SelectOption<T extends string> {
  value: T;
  label: string;
  /** A small picture before the label, such as a flag. */
  image?: string;
}

interface SelectProps<T extends string> {
  label: string;
  value: T;
  options: readonly SelectOption<NoInfer<T>>[];
  onChange(v: T): void;
  /** Hide the visible label (it stays the accessible name). */
  bare?: boolean;
  disabled?: boolean;
}

/** Select-only combobox (WAI-ARIA APG). The list lives in the top layer, so
 *  neither a scrolling sheet nor a modal dialog can clip it. */
export function Select<T extends string>({ label, value, options, onChange, bare, disabled }: SelectProps<T>) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const typed = useRef({ text: '', at: 0 });
  const index = options.findIndex((o) => o.value === value);

  const show = () => {
    setActive(Math.max(0, index));
    setOpen(true);
  };
  const pick = (i: number) => {
    const o = options[i];
    if (o && o.value !== value) onChange(o.value);
    setOpen(false);
  };

  useLayoutEffect(() => {
    const ul = list.current;
    const b = button.current;
    if (!open || !ul || !b) return;
    ul.showPopover();
    const r = b.getBoundingClientRect();
    const h = Math.min(320, ul.scrollHeight + 2);
    const below = innerHeight - r.bottom - 8;
    const up = below < h && r.top > below;
    // A compact field may be narrower than its choices.
    const w = Math.max(r.width, Math.min(176, innerWidth - 16));
    ul.style.left = `${Math.max(8, Math.min(r.left, innerWidth - w - 8))}px`;
    ul.style.width = `${w}px`;
    ul.style.maxHeight = `${Math.min(320, (up ? r.top : innerHeight - r.bottom) - 12)}px`;
    ul.style.top = up ? 'auto' : `${r.bottom + 4}px`;
    ul.style.bottom = up ? `${innerHeight - r.top + 4}px` : 'auto';
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const close = (e: Event) => {
      if (e.target instanceof Node && (list.current?.contains(e.target) || button.current?.contains(e.target))) return;
      setOpen(false);
    };
    // The event of a scroll comes a frame later, maybe one from before the list was opened: only a button that has moved matters.
    const at = button.current?.getBoundingClientRect();
    const moved = (e: Event) => {
      const now = button.current?.getBoundingClientRect();
      if (!at || !now || Math.abs(now.top - at.top) > 1 || Math.abs(now.left - at.left) > 1) close(e);
    };
    addEventListener('pointerdown', close, true);
    addEventListener('scroll', moved, true);
    addEventListener('resize', close);
    return () => {
      removeEventListener('pointerdown', close, true);
      removeEventListener('scroll', moved, true);
      removeEventListener('resize', close);
    };
  }, [open]);

  useEffect(() => {
    if (open) document.getElementById(`${id}-${active}`)?.scrollIntoView({ block: 'nearest' });
  }, [open, active, id]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (!open) {
      if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(e.key)) {
        e.preventDefault();
        show();
      }
      return;
    }
    const last = options.length - 1;
    if (e.key === 'ArrowDown') setActive(Math.min(last, active + 1));
    else if (e.key === 'ArrowUp') setActive(Math.max(0, active - 1));
    else if (e.key === 'Home') setActive(0);
    else if (e.key === 'End') setActive(last);
    else if (e.key === 'Enter' || e.key === ' ') pick(active);
    else if (e.key === 'Escape') setOpen(false);
    else if (e.key === 'Tab') return setOpen(false);
    else if (e.key.length === 1) {
      const t = typed.current;
      t.text = e.timeStamp - t.at > 700 ? e.key : t.text + e.key;
      t.at = e.timeStamp;
      const hit = options.findIndex((o) => o.label.toLowerCase().startsWith(t.text.toLowerCase()));
      if (hit >= 0) setActive(hit);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <div className="jm-field">
      <span id={`${id}-l`} className={bare ? 'jm-sr' : 'jm-field__label'}>
        {label}
      </span>
      <button
        ref={button}
        type="button"
        role="combobox"
        className="jm-input jm-select"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? `${id}-list` : undefined}
        aria-labelledby={`${id}-l`}
        aria-activedescendant={open ? `${id}-${active}` : undefined}
        disabled={disabled}
        onClick={() => (open ? setOpen(false) : show())}
        onKeyDown={onKeyDown}
      >
        {options[index]?.image && <img src={options[index].image} alt="" className="jm-option__image" />}
        <span>{options[index]?.label ?? '—'}</span>
        <ChevronDown size={18} aria-hidden />
      </button>
      {open && (
        <ul ref={list} id={`${id}-list`} role="listbox" aria-labelledby={`${id}-l`} className="jm-listbox" popover="manual">
          {options.map((o, i) => (
            <li
              key={o.value}
              id={`${id}-${i}`}
              role="option"
              className="jm-option"
              aria-selected={o.value === value}
              data-active={i === active || undefined}
              onPointerMove={() => setActive(i)}
              onClick={() => pick(i)}
            >
              {o.image && <img src={o.image} alt="" className="jm-option__image" />}
              <span>{o.label}</span>
              {o.value === value && <Check size={18} aria-hidden />}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
