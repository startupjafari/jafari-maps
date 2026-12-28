import { Check } from 'lucide-react';
import type { KeyboardEvent, ReactNode } from 'react';
import './view.css';

export interface LookItem {
  id: string;
  label: string;
  /** A small picture of it, or a sign where there is nothing to show. */
  picture?: string;
  icon?: ReactNode;
  /** The id of the words that say why it cannot be chosen. */
  closed?: string;
}
/** Looks of a map with small pictures of it, one of them on: the same column for every world. */
export function Looks({ label, items, value, onChange }: { label: string; items: readonly LookItem[]; value: string | null; onChange(id: string): void }) {
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    const open = items.filter((c) => !c.closed);
    if (!step || !open.length) return;
    e.preventDefault();
    const next = open[(Math.max(0, open.findIndex((c) => c.id === value)) + step + open.length) % open.length]!;
    onChange(next.id);
    e.currentTarget.querySelector<HTMLElement>(`[data-style="${next.id}"]`)?.focus();
  };
  return (
    <div role="radiogroup" aria-label={label} className="styles" onKeyDown={keys}>
      {items.map((c) => (
        <button
          key={c.id}
          type="button"
          role="radio"
          data-style={c.id}
          aria-checked={c.id === value}
          aria-describedby={c.closed}
          disabled={!!c.closed}
          tabIndex={c.id === value ? 0 : -1}
          className={c.icon ? 'style style--system' : 'style'}
          onClick={() => onChange(c.id)}
        >
          {c.icon ? <i aria-hidden>{c.icon}</i> : <img src={c.picture} alt="" width={200} height={128} draggable={false} />}
          <span>{c.label}</span>
          {c.id === value && <Check size={16} aria-hidden />}
        </button>
      ))}
    </div>
  );
}
