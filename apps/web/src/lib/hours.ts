/** Opening hours of OpenStreetMap, the common subset: weekdays, time spans,
 *  "off" and "24/7". Anything else (dates, holidays, sunrise, weeks) returns
 *  null and the interface shows the source text instead of guessing. */
export type Span = readonly [from: number, to: number];
/** Monday first; an empty day is closed. Minutes from midnight, `to` may pass 1440. */
export type Week = readonly (readonly Span[])[];

const DAYS = ['mo', 'tu', 'we', 'th', 'fr', 'sa', 'su'];

function parseDays(s: string): number[] | null {
  const out = new Set<number>();
  for (const part of s.split(',')) {
    // Public holidays change nothing in an ordinary week.
    if (part === 'ph') continue;
    const [a, b, more] = part.split('-').map((d) => DAYS.indexOf(d));
    if (a === undefined || a < 0 || more !== undefined || b === -1) return null;
    for (let i = a; ; i = (i + 1) % 7) {
      out.add(i);
      if (i === (b ?? a)) break;
    }
  }
  return [...out];
}

function parseTimes(s: string): Span[] | null {
  const out: Span[] = [];
  for (const part of s.split(',')) {
    const m = /^(\d{1,2}):(\d{2})-(\d{1,2}):(\d{2})$/.exec(part);
    if (!m) return null;
    const from = +m[1]! * 60 + +m[2]!;
    let to = +m[3]! * 60 + +m[4]!;
    if (+m[2]! > 59 || +m[4]! > 59 || from >= 1440 || to > 2880) return null;
    if (to <= from) to += 1440;
    out.push([from, to]);
  }
  return out.sort((a, b) => a[0] - b[0]);
}

export function parseHours(raw: string): Week | null {
  const src = raw.toLowerCase().trim();
  if (src.length > 400) return null;
  if (src === '24/7') return Array.from({ length: 7 }, () => [[0, 1440]] as Span[]);
  const week: (readonly Span[])[] = Array.from({ length: 7 }, () => []);
  let any = false;
  for (const rule of src.split(';')) {
    const r = rule
      .trim()
      .replace(/\s*([,\-–])\s*/g, (_, c: string) => (c === '–' ? '-' : c))
      .replace(/\s+/g, ' ');
    if (!r) continue;
    const m = /^((?:mo|tu|we|th|fr|sa|su|ph)(?:[,-](?:mo|tu|we|th|fr|sa|su|ph))*)? ?(.*)$/.exec(r);
    if (!m) return null;
    const days = m[1] ? parseDays(m[1]) : [0, 1, 2, 3, 4, 5, 6];
    const spans = m[2] === 'off' || m[2] === 'closed' ? [] : m[2] === '24/7' ? ([[0, 1440]] as Span[]) : parseTimes(m[2] ?? '');
    if (!days || !spans) return null;
    for (const d of days) week[d] = spans;
    any ||= spans.length > 0;
  }
  return any ? week : null;
}

/** Offsets of whole-country datasets that keep a single time. Elsewhere the zone
 *  of an object is unknown and "open now" is not claimed. Kazakhstan: UTC+5
 *  everywhere since 1 March 2024. */
export const DATASET_UTC_OFFSET: Record<string, number> = { kazakhstan: 300 };

export function openNow(week: Week, offsetMinutes: number, now: Date): { day: number; open: boolean; until: number | null } {
  const local = new Date(now.getTime() + offsetMinutes * 60_000);
  const day = (local.getUTCDay() + 6) % 7;
  const t = local.getUTCHours() * 60 + local.getUTCMinutes();
  for (const [shift, spans] of [
    [0, week[day]!],
    [1440, week[(day + 6) % 7]!],
  ] as const)
    for (const [from, to] of spans)
      if (t + shift >= from && t + shift < to) return { day, open: true, until: to - from >= 1440 ? null : (to - shift) % 1440 };
  return { day, open: false, until: week[day]!.find(([from]) => from > t)?.[0] ?? null };
}

export const clock = (min: number) => `${String(Math.floor(min / 60) % 24).padStart(2, '0')}:${String(min % 60).padStart(2, '0')}`;
