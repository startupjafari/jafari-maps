import { type ReactNode, useId } from 'react';

interface Props {
  title: ReactNode;
  /** 0..1; null: how much is left is not known. */
  value: number | null;
  /** What happens now, in words. */
  text: ReactNode;
  tone?: 'normal' | 'quiet' | 'warning' | 'danger' | 'success';
  valueText?: string;
  children?: ReactNode;
}

/** A thing that takes time: an upload or a job. */
export function Progress({ title, value, text, tone = 'normal', valueText, children }: Props) {
  const id = useId();
  const percent = value === null ? null : Math.round(Math.min(1, Math.max(0, value)) * 100);
  return (
    <li className="progress" data-tone={tone}>
      <div className="progress__text">
        <b id={id}>{title}</b>
        <span className="muted">{text}</span>
      </div>
      <div
        className="progress__bar"
        role="progressbar"
        aria-labelledby={id}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent ?? undefined}
        aria-valuetext={valueText}
      >
        <i style={{ width: `${percent ?? 0}%` }} />
      </div>
      <div className="progress__tools">{children}</div>
    </li>
  );
}
