import { Check } from 'lucide-react';

/** A switch the size of a button, for the two equal columns of `.tiles`. */
export function ToggleTile({ label, hint, dot, checked, disabled, onChange }: { label: string; hint?: string; /** Colour of these things on the map. */ dot?: string; checked: boolean; disabled?: boolean; onChange(on: boolean): void }) {
  return (
    <button type="button" role="switch" className="tile" aria-checked={checked} disabled={disabled} onClick={() => onChange(!checked)}>
      {dot && <i className="tile__dot" style={{ background: dot }} aria-hidden />}
      <span>
        {label}
        {hint && (
          <>
            {/* Read aloud as a separate phrase. */}
            <span className="jm-sr">. </span>
            <small>{hint}</small>
          </>
        )}
      </span>
      {checked && <Check size={16} aria-hidden />}
    </button>
  );
}
