import { IconButton } from '@jafari/maps-ui';
import { Palette } from 'lucide-react';
import { type FocusEvent, type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { useT } from '../../i18n';
import { StylePicker } from './StylePicker';

/** Long enough to cross the gap between the button and the column. */
const LEAVE = 250;

/** The looks of the map in a column beside its button, those of the Earth or the given ones. A mouse only has to come near; a finger and the keyboard press. */
export function useStyleFlyout(looks: ReactNode = <StylePicker />) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLSpanElement>(null);
  const column = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const byKeys = useRef(false);
  const show = (yes: boolean) => {
    clearTimeout(timer.current);
    setOpen(yes);
  };
  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => {
    if (!open) return;
    if (byKeys.current) column.current?.querySelector<HTMLElement>('[aria-checked=true]')?.focus();
    byKeys.current = false;
    const outside = (e: Event) => {
      const at = e.target as Node;
      if (!column.current?.contains(at) && !button.current?.contains(at)) show(false);
    };
    document.addEventListener('pointerdown', outside, true);
    return () => document.removeEventListener('pointerdown', outside, true);
  }, [open]);

  const both = {
    // Not `enter`: React keeps silent about it when what was under the mouse before, such as the veil, has gone.
    onPointerOver: (e: PointerEvent) => e.pointerType === 'mouse' && show(true),
    onPointerLeave: (e: PointerEvent) => {
      if (e.pointerType !== 'mouse') return;
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setOpen(false), LEAVE);
    },
    onKeyDown: (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || !open) return;
      // The sheet behind it stays.
      e.stopPropagation();
      e.nativeEvent.stopImmediatePropagation();
      button.current?.querySelector('button')?.focus();
      show(false);
    },
    onBlur: (e: FocusEvent) => {
      const to = e.relatedTarget as Node | null;
      if (to && !column.current?.contains(to) && !button.current?.contains(to)) show(false);
    },
  };
  return {
    button: (
      <span ref={button} className="flyout__anchor" {...both}>
        <IconButton
          id="mode-view"
          label={t.view.title}
          icon={Palette}
          // The column says it.
          data-tip={undefined}
          aria-expanded={open}
          aria-controls={open ? 'styles' : undefined}
          onClick={(e) => {
            const mouse = (e.nativeEvent as globalThis.PointerEvent).pointerType === 'mouse';
            byKeys.current = e.detail === 0;
            // A mouse has opened it by coming: its press does not close it.
            show(mouse || !open);
          }}
        />
      </span>
    ),
    column: open && (
      <div ref={column} id="styles" className="flyout" {...both}>
        {looks}
      </div>
    ),
  };
}
