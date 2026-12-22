import type { LucideIcon } from 'lucide-react';
import { Check, Eye, EyeOff } from 'lucide-react';
import {
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useId,
  useState,
} from 'react';

export const cx = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(' ');

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
  icon?: LucideIcon;
  loading?: boolean;
  block?: boolean;
  ref?: Ref<HTMLButtonElement>;
}

export function Button({ variant = 'secondary', icon: Icon, loading, block, className, children, disabled, ...rest }: ButtonProps) {
  return (
    <button
      type="button"
      className={cx('jm-btn', `jm-btn--${variant}`, block && 'jm-btn--block', className)}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      {...rest}
    >
      {loading ? <span className="jm-spinner" aria-hidden /> : Icon && <Icon size={18} aria-hidden />}
      {children}
    </button>
  );
}

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  /** Accessible name; also shown as the tooltip. */
  label: string;
  icon: LucideIcon;
  size?: number;
  /** Extra tooltip text, such as a shortcut. */
  hint?: string;
  ref?: Ref<HTMLButtonElement>;
}

export function IconButton({ label, icon: Icon, size = 20, hint, className, ...rest }: IconButtonProps) {
  return (
    <button
      type="button"
      className={cx('jm-iconbtn', className)}
      aria-label={label}
      data-tip={hint ? `${label} · ${hint}` : label}
      {...rest}
    >
      <Icon size={size} aria-hidden />
    </button>
  );
}

interface TextFieldProps extends InputHTMLAttributes<HTMLInputElement> {
  label: string;
  hint?: string;
  error?: string | null;
  ref?: Ref<HTMLInputElement>;
}

export function TextField({ label, hint, error, id, className, ...rest }: TextFieldProps) {
  const auto = useId();
  const fid = id ?? auto;
  const described = [hint && `${fid}-h`, error && `${fid}-e`].filter(Boolean).join(' ') || undefined;
  return (
    <div className={cx('jm-field', className)}>
      <label className="jm-field__label" htmlFor={fid}>
        {label}
      </label>
      <input id={fid} className="jm-input" aria-invalid={!!error || undefined} aria-describedby={described} {...rest} />
      {hint && (
        <p id={`${fid}-h`} className="jm-field__hint">
          {hint}
        </p>
      )}
      {error && (
        <p id={`${fid}-e`} className="jm-field__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

export function PasswordField({ showLabel, hideLabel, ...rest }: TextFieldProps & { showLabel: string; hideLabel: string }) {
  const [shown, setShown] = useState(false);
  return (
    <div style={{ position: 'relative' }}>
      <TextField {...rest} type={shown ? 'text' : 'password'} style={{ paddingRight: 48 }} />
      <IconButton
        label={shown ? hideLabel : showLabel}
        icon={shown ? EyeOff : Eye}
        aria-pressed={shown}
        onClick={() => setShown(!shown)}
        style={{ position: 'absolute', right: 0, top: 25, background: 'none' }}
      />
    </div>
  );
}

interface SwitchProps {
  label: ReactNode;
  hint?: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange(on: boolean): void;
}

export function Switch({ label, hint, checked, disabled, onChange }: SwitchProps) {
  const id = useId();
  return (
    <button
      type="button"
      role="switch"
      className="jm-switch"
      aria-checked={checked}
      aria-labelledby={id}
      aria-describedby={hint ? `${id}-h` : undefined}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    >
      <span className="jm-switch__text">
        <span id={id}>{label}</span>
        {hint && (
          <span id={`${id}-h`} className="jm-switch__hint">
            {hint}
          </span>
        )}
      </span>
      <span className="jm-switch__track" aria-hidden />
    </button>
  );
}

/** Arrow keys move the choice inside a radio group; one stop for Tab. */
function radioKeys<T>(items: readonly T[], value: T, onChange: (v: T) => void) {
  return (e: KeyboardEvent<HTMLElement>) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const i = (Math.max(0, items.indexOf(value)) + step + items.length) % items.length;
    onChange(items[i]!);
    e.currentTarget.querySelectorAll<HTMLElement>('[role=radio]')[i]?.focus();
  };
}

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  icon?: LucideIcon;
}

interface SegmentedProps<T extends string> {
  label: string;
  value: T;
  options: readonly SegmentedOption<NoInfer<T>>[];
  onChange(v: T): void;
}

export function Segmented<T extends string>({ label, value, options, onChange }: SegmentedProps<T>) {
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className="jm-seg"
      onKeyDown={radioKeys(
        options.map((o) => o.value),
        value,
        onChange,
      )}
    >
      {options.map(({ value: v, label: text, icon: Icon }, i) => (
        <button
          key={v}
          type="button"
          role="radio"
          className="jm-seg__item"
          aria-checked={v === value}
          tabIndex={v === value || (i === 0 && !options.some((o) => o.value === value)) ? 0 : -1}
          onClick={() => onChange(v)}
        >
          {Icon && <Icon size={18} aria-hidden />}
          {text}
        </button>
      ))}
    </div>
  );
}

interface SwatchesProps {
  label: string;
  value: string;
  options: readonly { value: string; label: string }[];
  onChange(v: string): void;
}

export function Swatches({ label, value, options, onChange }: SwatchesProps) {
  const known = options.some((o) => o.value === value);
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className="jm-swatches"
      onKeyDown={radioKeys(
        options.map((o) => o.value),
        value,
        onChange,
      )}
    >
      {options.map((o, i) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          className="jm-swatch"
          aria-checked={o.value === value}
          aria-label={o.label}
          data-tip={o.label}
          tabIndex={o.value === value || (!known && i === 0) ? 0 : -1}
          onClick={() => onChange(o.value)}
        >
          <span style={{ background: o.value }}>{o.value === value && <Check size={18} strokeWidth={3} aria-hidden />}</span>
        </button>
      ))}
    </div>
  );
}
