import { IconButton } from '@jafari/maps-ui';
import { Search, X } from 'lucide-react';
import { type KeyboardEvent, useLayoutEffect, useRef } from 'react';
import { useT } from '../../i18n';
import { isPhone } from '../../lib/media';
import { go, nav, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { SEARCH_ID } from '../search/SearchField';
import { useWords } from './body';
import { field, useFound } from './search';

/** Combobox (WAI-ARIA APG); its list is the sheet beside it. The same field as on the Earth, looking through the names of the body. */
export function SearchField() {
  const t = useT();
  const c = useWords();
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const { text, active } = useStore(field, (s) => s);
  const open = useNav((n) => n.panel === 'search');
  const { rows, loading } = useFound();
  // The sheet below takes the width the field really got beside the tools.
  useLayoutEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(() => document.documentElement.style.setProperty('--field-w', `${el.offsetWidth}px`));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const keys = (e: KeyboardEvent) => {
    // The first row is the nearest to the field: above it on a phone, below it elsewhere.
    const away = isPhone() ? 'ArrowUp' : 'ArrowDown';
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      const n = rows.length + 1;
      field.set({ active: ((active + 1 + (e.key === away ? 1 : -1) + n) % n) - 1 });
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const row = rows[Math.max(0, active)];
      if (!row || (loading && active < 0)) return;
      input.current?.blur();
      row.open();
    } else if (e.key === 'Escape') {
      e.stopPropagation();
      if (active >= 0) field.set({ active: -1 });
      else if (text) field.set({ text: '' });
      else {
        input.current?.blur();
        if (nav.get().panel === 'search') go({ panel: null });
      }
    }
  };
  return (
    <div ref={box} className="search" role="search">
      {open && loading ? <span className="jm-spinner" aria-hidden /> : <Search size={20} aria-hidden />}
      <input
        ref={input}
        id={SEARCH_ID}
        type="text"
        role="combobox"
        inputMode="search"
        enterKeyHint="search"
        autoComplete="off"
        autoCorrect="off"
        spellCheck={false}
        maxLength={200}
        aria-label={c.search.label}
        aria-autocomplete="list"
        aria-expanded={open && rows.length > 0}
        aria-controls="search-options"
        aria-activedescendant={open && active >= 0 && rows[active] ? `option-${active}` : undefined}
        placeholder={c.search.placeholder}
        value={text}
        onFocus={() => nav.get().panel !== 'search' && go({ panel: 'search' })}
        onChange={(e) => {
          field.set({ text: e.target.value, active: -1 });
          if (nav.get().panel !== 'search') go({ panel: 'search' });
        }}
        onKeyDown={keys}
      />
      {text ? (
        <IconButton
          label={t.search.clear}
          icon={X}
          onClick={() => {
            field.set({ text: '', active: -1 });
            go({ q: '', object: null, panel: 'search' });
            input.current?.focus();
          }}
        />
      ) : (
        <kbd aria-hidden>/</kbd>
      )}
    </div>
  );
}
