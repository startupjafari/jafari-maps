import { IconButton } from '@jafari/maps-ui';
import { ChevronDown, type LucideIcon } from 'lucide-react';
import { type ReactNode, useId } from 'react';

/** A layer of the list: its switch, and what is under it. The same row as in the layers of the Earth. */
export function LayerRow({ name, sub, icon: Icon, on, disabled, onTurn, more, open, onOpen, children }: { name: string; sub?: ReactNode; icon: LucideIcon; on: boolean; disabled?: boolean; onTurn(on: boolean): void; more: string; open: boolean; onOpen(): void; children: ReactNode }) {
  const id = useId();
  return (
    <li className="theme" data-on={on || undefined}>
      <div className="theme__head">
        <button type="button" role="switch" className="theme__switch" aria-checked={on} aria-labelledby={id} aria-describedby={sub ? `${id}-n` : undefined} disabled={disabled} onClick={() => onTurn(!on)}>
          <span className="theme__icon">
            <Icon size={20} aria-hidden />
          </span>
          <span className="theme__text">
            <span id={id} className="theme__name">
              {name}
            </span>
            {sub && (
              <span id={`${id}-n`} className="theme__sub">
                {sub}
              </span>
            )}
          </span>
          <span className="jm-switch__track" aria-hidden />
        </button>
        <IconButton label={more} icon={ChevronDown} size={18} className="theme__more" aria-expanded={open} aria-controls={open ? `${id}-more` : undefined} onClick={onOpen} />
      </div>
      {open && (
        <div id={`${id}-more`} className="theme__more-body">
          {children}
        </div>
      )}
    </li>
  );
}
