import type { LucideIcon } from 'lucide-react';
import type { KeyboardEvent, ReactNode } from 'react';

export interface ChoiceItem {
  id: string;
  label: string;
  hint?: ReactNode;
  icon?: LucideIcon;
}

/** One of many: tiles in two equal columns, or rows of a list. One stop for Tab, the arrows move the choice; with nothing chosen
 *  they only move the focus to the first. */
export function Choice({ label, items, value, rows, onChange }: { label: string; items: readonly ChoiceItem[]; value: string | null; rows?: boolean; onChange(id: string): void }) {
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step || !items.length) return;
    e.preventDefault();
    const now = items.findIndex((i) => i.id === value);
    const next = now < 0 ? 0 : (now + step + items.length) % items.length;
    onChange(items[next]!.id);
    e.currentTarget.querySelectorAll<HTMLElement>('[role=radio]')[next]?.focus();
  };
  const some = items.some((i) => i.id === value);
  return (
    <div role="radiogroup" aria-label={label} className={rows ? 'choice-rows' : 'tiles'} onKeyDown={keys}>
      {items.map(({ id, label: name, hint, icon: Icon }, i) => (
        <button key={id} type="button" role="radio" className={rows ? 'row choice-row' : 'tile choice'} aria-checked={id === value} tabIndex={id === value || (!some && i === 0) ? 0 : -1} onClick={() => onChange(id)}>
          {Icon && <Icon size={18} aria-hidden />}
          <span className={rows ? 'row__text' : undefined}>
            <span className={rows ? 'row__title row__title--wrap' : undefined}>{name}</span>
            {hint && (
              <>
                <span className="jm-sr">. </span>
                {rows ? <span className="row__sub choice-row__sub">{hint}</span> : <small>{hint}</small>}
              </>
            )}
          </span>
          {rows && <i className="choice-row__mark" aria-hidden />}
        </button>
      ))}
    </div>
  );
}
