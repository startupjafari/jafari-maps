import { IconButton } from '@jafari/maps-ui';
import { Search, X } from 'lucide-react';
import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useT } from '../../i18n';
import { isPhone } from '../../lib/media';
import { go, nav, useNav } from '../../lib/nav';
import { searchUi, useSearchUi } from './store';
import { useOptions } from './options';

export const SEARCH_ID = 'search-input';
export const focusSearch = () => document.getElementById(SEARCH_ID)?.focus();

/** Combobox (WAI-ARIA APG, list autocomplete). Its list is the sheet above it. */
export function SearchField() {
  const t = useT();
  const ref = useRef<HTMLInputElement>(null);
  const field = useRef<HTMLDivElement>(null);
  // The sheet below takes the width the field really got beside the tools.
  useLayoutEffect(() => {
    const el = field.current!;
    const ro = new ResizeObserver(() => document.documentElement.style.setProperty('--field-w', `${el.offsetWidth}px`));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const { text, typing, active } = useSearchUi((s) => s);
  const q = useNav((n) => n.q);
  const panel = useNav((n) => n.panel);
  const { options, loading } = useOptions();
  const open = typing && panel === 'search';

  // Submitted elsewhere, or restored by the Back button.
  useEffect(() => {
    if (document.activeElement !== ref.current) searchUi.set({ text: q });
  }, [q]);

  const body = useNav((n) => n.body);
  const submit = () => {
    // Another body has no list of results: the best answer opens.
    const chosen = options[active] ?? (body && text.trim().length >= 2 && !loading ? options[0] : undefined);
    if (chosen) chosen.run();
    else if (!body && text.trim().length >= 2) {
      searchUi.set({ typing: false, area: null });
      go({ panel: 'search', q: text.trim(), object: null });
    } else return setWaits(Boolean(body && loading && text.trim().length >= 2));
    ref.current?.blur();
  };
  // Enter came before the answer: it is done when the answer is here, if the words are still the same.
  const [waits, setWaits] = useState(false);
  useEffect(() => setWaits(false), [text, open]);
  useEffect(() => {
    if (!waits || loading) return;
    setWaits(false);
    submit();
  });

  const onKeyDown = (e: KeyboardEvent) => {
    // The first option is the nearest to the field: above it on a phone, below it elsewhere.
    const away = isPhone() ? 'ArrowUp' : 'ArrowDown';
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      if (!open) searchUi.set({ typing: true });
      const n = options.length;
      if (n) searchUi.set({ active: ((active + (e.key === away ? 1 : -1) + n + 1) % (n + 1)) });
      if (n && searchUi.get().active === n) searchUi.set({ active: -1 });
    } else if (e.key === 'Enter') {
      e.preventDefault();
      submit();
    } else if (e.key === 'Escape') {
      e.stopPropagation();
      if (active >= 0) searchUi.set({ active: -1 });
      else if (text) searchUi.set({ text: '' });
      else {
        ref.current?.blur();
        if (nav.get().panel === 'search') go({ panel: null });
      }
    }
  };

  return (
    <div
      ref={field}
      className="search"
      role="search"
      onBlur={(e) => {
        // Focus moving into the list above is still the same task.
        if (!(e.relatedTarget instanceof Element && e.relatedTarget.closest('#sheet'))) searchUi.set({ typing: false, active: -1 });
      }}
    >
      {loading && open ? <span className="jm-spinner" aria-hidden /> : <Search size={20} aria-hidden />}
      <input
        ref={ref}
        id={SEARCH_ID}
        type="text"
        role="combobox"
        inputMode="search"
        enterKeyHint="search"
        autoComplete="off"
        autoCorrect="off"
        spellCheck={false}
        maxLength={200}
        aria-label={t.search.label}
        aria-autocomplete="list"
        aria-expanded={open && options.length > 0}
        aria-controls="search-options"
        aria-activedescendant={open && active >= 0 && options[active] ? `option-${active}` : undefined}
        placeholder={t.search.placeholder}
        value={text}
        onFocus={() => {
          searchUi.set({ typing: true });
          if (nav.get().panel !== 'search') go({ panel: 'search' });
        }}
        onChange={(e) => searchUi.set({ text: e.target.value, typing: true, active: -1 })}
        onKeyDown={onKeyDown}
      />
      {text ? (
        <IconButton
          label={t.search.clear}
          icon={X}
          onClick={() => {
            searchUi.set({ text: '', active: -1, area: null });
            go({ q: '', object: null, panel: 'search' });
            ref.current?.focus();
          }}
        />
      ) : (
        <kbd aria-hidden>/</kbd>
      )}
    </div>
  );
}
