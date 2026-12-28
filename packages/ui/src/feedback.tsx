import type { LucideIcon } from 'lucide-react';
import { Info, TriangleAlert, X } from 'lucide-react';
import { type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Button, IconButton } from './controls';

interface DialogProps {
  title: string;
  closeLabel: string;
  onClose(): void;
  children: ReactNode;
  /** alertdialog for questions that must be answered. */
  alert?: boolean;
  /** Only a button inside closes it: for what is shown once and must be kept. */
  locked?: boolean;
  /** A large window of a constant height; only its content scrolls. */
  wide?: boolean;
  /** Stays in sight between the title and the content. */
  bar?: ReactNode;
}

const FOCUSABLE = 'button:not(:disabled), a[href], input:not(:disabled), [tabindex]';

/** Modal on the native <dialog>: focus trap, inert page and Escape come from the browser. */
export function Dialog({ title, closeLabel, onClose, children, alert, locked, wide, bar }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const d = ref.current;
    const back = document.activeElement;
    // What was around it: the dialog may have deleted the row it was opened from.
    const around: Element[] = [];
    for (let e = back?.parentElement; e && e !== document.body; e = e.parentElement) around.push(e);
    if (d && !d.open) d.showModal();
    return () => {
      d?.close();
      if (back instanceof HTMLElement && back.isConnected) return back.focus();
      const near = around.find((e) => e.isConnected && e.querySelector(FOCUSABLE));
      near?.querySelector<HTMLElement>(FOCUSABLE)?.focus();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className={wide ? 'jm-dialog jm-dialog--wide' : 'jm-dialog'}
      role={alert ? 'alertdialog' : undefined}
      aria-labelledby={id}
      onCancel={(e) => {
        // A file picker closed without a choice sends "cancel" up to here.
        if (e.target !== e.currentTarget) return;
        e.preventDefault();
        if (!locked) onClose();
      }}
      // Chrome lets a second Escape through even when the first was refused.
      onClose={(e) => locked && e.currentTarget.isConnected && e.currentTarget.showModal()}
      onKeyDown={(e) => e.stopPropagation()}
      onPointerDown={(e) => {
        if (locked || e.target !== e.currentTarget) return;
        const r = e.currentTarget.getBoundingClientRect();
        if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) onClose();
      }}
    >
      <div className="jm-dialog__head">
        <h2 id={id} className="jm-dialog__title">
          {title}
        </h2>
        {!locked && <IconButton label={closeLabel} icon={X} onClick={onClose} />}
      </div>
      {bar}
      <div className="jm-dialog__body">{children}</div>
    </dialog>
  );
}

interface ConfirmProps {
  title: string;
  text: string;
  confirm: string;
  cancel: string;
  /** May be async: the button shows progress and the dialog stays until it settles. */
  onConfirm(): void | Promise<void>;
  onClose(): void;
  /** The action can be undone: no red button. */
  safe?: boolean;
}

export function ConfirmDialog({ title, text, confirm, cancel, onConfirm, onClose, safe }: ConfirmProps) {
  const [busy, setBusy] = useState(false);
  return (
    <Dialog title={title} closeLabel={cancel} onClose={onClose} alert>
      <p>{text}</p>
      <div className="jm-dialog__foot">
        <Button onClick={onClose} autoFocus>
          {cancel}
        </Button>
        <Button
          variant={safe ? 'primary' : 'danger'}
          loading={busy}
          onClick={async () => {
            setBusy(true);
            try {
              await onConfirm();
              onClose();
            } catch (e) {
              setBusy(false);
              toast(e instanceof Error ? e.message : String(e), { tone: 'error' });
            }
          }}
        >
          {confirm}
        </Button>
      </div>
    </Dialog>
  );
}

export function Skeleton({ width = '100%', height }: { width?: number | string; height?: number }) {
  return <span className="jm-skeleton" style={{ width, height }} aria-hidden />;
}

interface StateProps {
  icon?: LucideIcon;
  tone?: 'neutral' | 'error';
  title: string;
  text?: ReactNode;
  action?: ReactNode;
}

/** Empty, error, offline and "not in this dataset" all share one shape. */
export function State({ icon: Icon, tone = 'neutral', title, text, action }: StateProps) {
  return (
    <div className="jm-state" data-tone={tone} role={tone === 'error' ? 'alert' : undefined}>
      {Icon && <Icon size={22} aria-hidden />}
      <p className="jm-state__title">{title}</p>
      {text && <p className="jm-state__text">{text}</p>}
      {action}
    </div>
  );
}

export function Note({ tone = 'info', children }: { tone?: 'info' | 'warning'; children: ReactNode }) {
  const Icon = tone === 'warning' ? TriangleAlert : Info;
  return (
    <div className="jm-note" data-tone={tone}>
      <Icon size={16} aria-hidden />
      <div>{children}</div>
    </div>
  );
}

interface ToastItem {
  id: number;
  text: string;
  tone: 'info' | 'error';
  action?: { label: string; run(): void };
}
let toasts: readonly ToastItem[] = [];
let nextToast = 1;
const toastSubs = new Set<() => void>();
const setToasts = (t: readonly ToastItem[]) => {
  toasts = t;
  toastSubs.forEach((f) => f());
};

/** Returns the way to take the message away before its time. */
export function toast(text: string, o: { tone?: 'info' | 'error'; action?: ToastItem['action'] } = {}): () => void {
  const id = nextToast++;
  setToasts([...toasts.filter((t) => t.text !== text).slice(-2), { id, text, tone: o.tone ?? 'info', action: o.action }]);
  // Never under the pointer or the focus: someone may be about to press "Undo".
  const expire = () => {
    if (document.querySelector('.jm-toaster:is(:hover, :focus-within)')) setTimeout(expire, 2000);
    else setToasts(toasts.filter((t) => t.id !== id));
  };
  setTimeout(expire, o.action ? 20_000 : o.tone === 'error' ? 8000 : 4000);
  return () => setToasts(toasts.filter((t) => t.id !== id));
}

export function Toaster({ closeLabel }: { closeLabel: string }) {
  const items = useSyncExternalStore(
    (f) => {
      toastSubs.add(f);
      return () => toastSubs.delete(f);
    },
    () => toasts,
  );
  const ref = useRef<HTMLDivElement>(null);
  // Re-enter the top layer on every change so a toast shows above an open dialog.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (el.matches(':popover-open')) el.hidePopover();
    if (items.length) el.showPopover();
  }, [items]);
  return (
    <div ref={ref} className="jm-toaster" popover="manual" role="status" aria-live="polite">
      {items.map((t) => (
        <div key={t.id} className="jm-toast" data-tone={t.tone}>
          <span>{t.text}</span>
          {t.action && (
            <Button
              variant="ghost"
              onClick={() => {
                t.action?.run();
                setToasts(toasts.filter((x) => x.id !== t.id));
              }}
            >
              {t.action.label}
            </Button>
          )}
          <IconButton label={closeLabel} icon={X} size={18} onClick={() => setToasts(toasts.filter((x) => x.id !== t.id))} />
        </div>
      ))}
    </div>
  );
}

/** One tooltip for the whole page; any element opts in with data-tip. */
export function TooltipLayer() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let timer = 0;
    const hide = () => {
      clearTimeout(timer);
      if (ref.current?.matches(':popover-open')) ref.current.hidePopover();
    };
    const show = (target: EventTarget | null, wait: number) => {
      hide();
      const el = target instanceof Element ? target.closest<HTMLElement>('[data-tip]') : null;
      if (!el) return;
      timer = window.setTimeout(() => {
        const tip = ref.current;
        if (!tip || !el.isConnected) return;
        tip.textContent = el.dataset.tip ?? '';
        tip.showPopover();
        const r = el.getBoundingClientRect();
        const t = tip.getBoundingClientRect();
        const x = Math.min(innerWidth - t.width - 8, Math.max(8, r.left + r.width / 2 - t.width / 2));
        const above = r.top - t.height - 6;
        tip.style.left = `${x}px`;
        tip.style.top = `${above > 4 ? above : r.bottom + 6}px`;
        // In a column of buttons a tip above would cover the next one: it stands beside.
        const over = document.elementFromPoint(r.left + r.width / 2, r.top - 8)?.closest('[data-tip]');
        const under = document.elementFromPoint(r.left + r.width / 2, r.bottom + 8)?.closest('[data-tip]');
        if ((over && over !== el) || (above <= 4 && under && under !== el) || el.closest('[data-tips="beside"]')) {
          const left = r.left - t.width - 8;
          tip.style.left = `${left > 4 ? left : r.right + 8}px`;
          tip.style.top = `${r.top + (r.height - t.height) / 2}px`;
        }
      }, wait);
    };
    const over = (e: PointerEvent) => e.pointerType === 'mouse' && show(e.target, 450);
    const focus = (e: FocusEvent) => e.target instanceof Element && e.target.matches(':focus-visible') && show(e.target, 0);
    const key = (e: KeyboardEvent) => e.key === 'Escape' && hide();
    document.addEventListener('pointerover', over);
    document.addEventListener('pointerdown', hide);
    document.addEventListener('focusin', focus);
    document.addEventListener('focusout', hide);
    document.addEventListener('keydown', key);
    return () => {
      hide();
      document.removeEventListener('pointerover', over);
      document.removeEventListener('pointerdown', hide);
      document.removeEventListener('focusin', focus);
      document.removeEventListener('focusout', hide);
      document.removeEventListener('keydown', key);
    };
  }, []);
  return <div ref={ref} className="jm-tip" popover="manual" aria-hidden />;
}
