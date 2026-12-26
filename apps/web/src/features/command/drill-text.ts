import type { Language } from '@jafari/maps';
import { riskDict } from '../../i18n/nano-risk';
import { num } from '../../i18n/plural';
import type { Entry } from './duty';

/** What was done, in one line. */
export function entryText(e: Entry, lang: Language): string {
  const w = riskDict[lang];
  const { event } = e;
  const what = event ? [w.one[event.kind], event.kind === 'earthquake' && event.value !== null && w.drill.magnitude(num(lang, event.value, 1)), event.names[lang] ?? event.names.en].filter(Boolean).join(', ') : e.action === 'note' ? '' : e.drillName;
  const said = e.action === 'note' ? e.text : [w.journal.does[e.action], what, e.text].filter(Boolean).join(': ');
  return e.drill ? `${w.drill.mark}. ${said}` : said;
}
