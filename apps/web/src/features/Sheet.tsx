import { IconButton } from '@jafari/maps-ui';
import { ArrowLeft, X } from 'lucide-react';
import { type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useT } from '../i18n';
import { usePhone } from '../lib/media';
import { setPadding } from '../map/controller';

type Snap = 'peek' | 'half' | 'full';
const SNAPS: readonly Snap[] = ['peek', 'half', 'full'];
const PEEK = 172;

interface SheetProps {
  /** Changes with the subject: focus and scroll start anew. */
  id: string;
  title: string;
  /** Replaces the visible title; `title` stays the accessible name. */
  heading?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  snap?: Snap;
  /** Results nearest to the field below them come first, growing upwards. */
  reversed?: boolean;
  /** Take focus when opened (not while the user is typing in the search field). */
  focus?: boolean;
  /** When this changes to something, the map has it to show: a full sheet steps down. */
  mapFirst?: unknown;
  onBack?(): void;
  onClose(): void;
}

/** The one working surface. It stands on the console and grows upwards: beside
 *  the map on wide screens, over it on phones, where its height is dragged. */
export function Sheet({ id, title, heading, actions, children, snap: initial = 'half', reversed, focus = true, mapFirst, onBack, onClose }: SheetProps) {
  const t = useT();
  const phone = usePhone();
  const ref = useRef<HTMLElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const [snap, setSnap] = useState<Snap>(initial);
  const [drag, setDrag] = useState<number | null>(null);
  const start = useRef<{ y: number; h: number; moved: boolean; t: number } | null>(null);

  useEffect(() => setSnap(initial), [id, initial]);
  useEffect(() => {
    if (mapFirst) setSnap((s) => (s === 'full' ? 'half' : s));
  }, [mapFirst]);
  useEffect(() => {
    scroller.current?.scrollTo(0, 0);
    if (focus) titleRef.current?.focus({ preventScroll: true });
  }, [id, focus]);

  // The map keeps its centre in the part of the screen the sheet leaves free.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => {
      const r = el.getBoundingClientRect();
      const root = document.documentElement.style;
      root.setProperty('--jm-sheet-h', `${phone ? r.height : 0}px`);
      setPadding(phone ? { bottom: Math.min(r.height, innerHeight * 0.55) } : { right: r.width });
    };
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    return () => {
      ro.disconnect();
      document.documentElement.style.setProperty('--jm-sheet-h', '0px');
      setPadding({});
    };
  }, [phone]);

  const limit = () => (ref.current?.parentElement?.clientHeight ?? innerHeight) - 56;
  const heightOf = (s: Snap) => (s === 'peek' ? PEEK : s === 'half' ? Math.round(limit() * 0.52) : limit());

  const down = (e: PointerEvent) => {
    if (!phone || (e.target as Element).closest('button:not(.sheet__grip), a, input')) return;
    start.current = { y: e.clientY, h: ref.current!.offsetHeight, moved: false, t: e.timeStamp };
    // On the pressed element, not the header, which would take the click away from the grip.
    (e.target as Element).setPointerCapture(e.pointerId);
  };
  const move = (e: PointerEvent) => {
    const s = start.current;
    if (!s) return;
    const dy = s.y - e.clientY;
    if (!s.moved && Math.abs(dy) < 6) return;
    s.moved = true;
    setDrag(Math.max(60, Math.min(limit(), s.h + dy)));
  };
  const up = (e: PointerEvent) => {
    const s = start.current;
    start.current = null;
    if (!s?.moved) return;
    setDrag(null);
    const h = s.h + s.y - e.clientY;
    // A flick goes one stop in its direction; a slow drag settles on the nearest.
    const speed = (s.y - e.clientY) / Math.max(1, e.timeStamp - s.t);
    if (h < PEEK * 0.7 || (snap === 'peek' && speed < -0.5)) return onClose();
    if (Math.abs(speed) > 0.5) return setSnap(SNAPS[Math.max(0, Math.min(2, SNAPS.indexOf(snap) + Math.sign(speed)))]!);
    setSnap(SNAPS.reduce((a, b) => (Math.abs(heightOf(b) - h) < Math.abs(heightOf(a) - h) ? b : a)));
  };
  const gripKeys = (e: KeyboardEvent) => {
    const step = { ArrowUp: 1, ArrowDown: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    setSnap(SNAPS[Math.max(0, Math.min(2, SNAPS.indexOf(snap) + step))]!);
  };

  return (
    <section
      ref={ref}
      id="sheet"
      className="sheet"
      aria-label={title}
      data-snap={snap}
      data-dragging={drag !== null || undefined}
      style={phone ? { maxHeight: drag ?? heightOf(snap) } : undefined}
    >
      <header className="sheet__head" onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={() => ((start.current = null), setDrag(null))}>
        {phone && (
          <button
            type="button"
            className="sheet__grip"
            aria-label={snap === 'full' ? t.app.collapse : t.app.expand}
            onKeyDown={gripKeys}
            onClick={() => setSnap(snap === 'full' ? 'half' : 'full')}
          />
        )}
        {onBack && <IconButton label={t.app.back} icon={ArrowLeft} className="sheet__back" onClick={onBack} />}
        <div className="sheet__title">
          <h2 ref={titleRef} tabIndex={-1}>
            {title}
          </h2>
          {heading}
        </div>
        {actions}
        <IconButton label={t.app.close} hint={phone ? undefined : 'Esc'} icon={X} onClick={onClose} />
      </header>
      <div ref={scroller} className={reversed ? 'sheet__body sheet__body--up' : 'sheet__body'}>
        {children}
      </div>
    </section>
  );
}
