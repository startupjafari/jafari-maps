import { TextField } from '@jafari/maps-ui';

/** Six digits, or a recovery code: letters, digits and dashes. */
export const cleanCode = (s: string) => {
  const bare = s.replace(/\s+/g, '');
  return /^[\d-]+$/.test(bare) && bare.replace(/-/g, '').length === 6 ? bare.replace(/-/g, '') : bare;
};

export function CodeField({ value, error, label, hint, onChange }: { value: string; error?: string; label: string; hint?: string; onChange(v: string): void }) {
  return (
    <TextField
      label={label}
      hint={hint}
      error={error}
      value={value}
      required
      autoFocus
      maxLength={40}
      autoComplete="one-time-code"
      autoCapitalize="none"
      spellCheck={false}
      onChange={(e) => onChange(e.target.value)}
    />
  );
}
