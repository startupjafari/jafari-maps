import { type ReactNode, useId } from 'react';

export type StatusTone = 'success' | 'neutral' | 'warning' | 'danger';

/** A state in one or two words. The word says it, the colour of the dot only repeats. */
export function Status({ tone, children }: { tone: StatusTone; children: ReactNode }) {
  return (
    <span className="jm-status" data-tone={tone}>
      {children}
    </span>
  );
}

interface RangeProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  /** The value in words, `70 %`. */
  text: string;
  onChange(v: number): void;
}

/** A slider under its name and value. */
export function Range({ label, value, min, max, step, text, onChange }: RangeProps) {
  const id = useId();
  return (
    <div className="jm-field">
      <label className="jm-field__label jm-range__label" htmlFor={id}>
        {label} <span className="jm-range__value jm-num">{text}</span>
      </label>
      <input id={id} className="jm-range" type="range" min={min} max={max} step={step} value={value} aria-valuetext={text} onChange={(e) => onChange(Number(e.target.value))} />
    </div>
  );
}
