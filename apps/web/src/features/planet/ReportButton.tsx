import type { LngLat } from '@jafari/maps';
import { Button, toast } from '@jafari/maps-ui';
import { FileText } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { nanoDict } from '../../i18n/nano';
import { date, num } from '../../i18n/plural';
import { getElevations } from '../../lib/api';
import { usePlace } from '../../lib/place';
import { type BodyFact, getValues, say, type Source } from './api';
import { useBody, useWords } from './body';
import { skyAt } from './geo';
import { useSky } from './moment';
import { EDGE, sunTimes } from './suntimes';
import { useAmount, useDay, useFactText, useReading } from './words';

/** The same report as of a place of the Earth, of what is known here: the place, the layers, the sky, and whose the data are. */
export function ReportButton({ name, kind, at, facts = {} }: { name: string; kind?: string | null; at: LngLat; facts?: Record<string, BodyFact> }) {
  const lang = useLang();
  const c = useWords();
  const place = usePlace();
  const amount = useAmount();
  const reading = useReading();
  const text = useFactText();
  const day = useDay();
  const { id: body, dataset, layers, radius, sky } = useBody();
  const { at: moment, sun, earth } = useSky();
  const [busy, setBusy] = useState(false);
  const make = async () => {
    setBusy(true);
    try {
      const asked = layers.filter((l) => l.values).slice(0, 16);
      const { signal } = new AbortController();
      const [{ savePaper }, height, values] = await Promise.all([import('../report/paper'), dataset.terrain ? getElevations([at], dataset.id, signal) : [null], asked.length ? getValues(body, [at], asked.map((l) => l.id), signal) : ({} as Record<string, (number | null)[]>)]);
      const row = (label: string, value: string) => ({ name: label, value, level: null });
      const deg = (v: number) => `${num(lang, v, 1).replace('-', '\u2212')}°`;
      const s = sun && skyAt(at, sun);
      const e = earth && skyAt(at, earth.position, earth.km ? (earth.km * 1000) / radius : Infinity);
      const next = sky.data?.sun ? sunTimes(sky.data.sun, at, moment) : null;
      const hour = (ms: number) => c.sky.about(date(lang, Math.round(ms / 3_600_000) * 3_600_000, true));
      const whose = (x: Source | null | undefined) => x?.attribution || x?.product || x?.id || '';
      await savePaper({
        lang,
        title: name,
        sub: [kind, c.bodies[body]?.name, dataset.version].filter(Boolean).join(' · '),
        blocks: [
          { heading: c.report.place, text: c.bodies[body]?.heights ?? c.heights, rows: [row(c.coords, place(at, 4)), row(c.height, height[0] != null ? amount(height[0], 'm', 0) : c.noData)] },
          ...(Object.keys(facts).length ? [{ heading: c.report.about, rows: Object.entries(facts).map(([k, f]) => row(c.facts[k] ?? k, [text(f), f.confidence && c.sure[f.confidence]].filter(Boolean).join('. '))) }] : []),
          ...(s
            ? [{
                heading: c.sky.title,
                text: c.sky.smooth,
                rows: [
                  row(c.sky.moment, date(lang, moment, true)),
                  row(c.sky.sun, `${s.elevation > EDGE ? c.sky.day : c.sky.night}. ${s.elevation > 0 ? c.sky.above(deg(s.elevation), deg(s.azimuth)) : c.sky.below(deg(-s.elevation))}`),
                  ...(next?.rise ? [row(c.sky.rise, hour(next.rise))] : []),
                  ...(next?.set ? [row(c.sky.set, hour(next.set))] : []),
                  ...(e ? [row(c.sky.earth, e.elevation > 0 ? c.sky.above(deg(e.elevation), deg(e.azimuth)) : c.sky.hidden)] : []),
                ],
              }]
            : []),
          ...(asked.length
            ? [{
                heading: c.here.layers,
                rows: asked.map((l) => {
                  const v = values[l.id]?.[0];
                  const when = l.acquired?.filter(Boolean).map(day).join(' – ');
                  return row(say(l.names, lang, l.id), [v === null || v === undefined ? c.noData : reading(l, v), when && `${c.layers.acquired}: ${when}`].filter(Boolean).join('. '));
                }),
              }]
            : []),
        ],
        sources: [...new Set([...(dataset.attribution ?? []).map((a) => a.text), ...asked.map((l) => whose(l.source)), ...Object.values(facts).map((f) => whose(f.source)), whose(sky.data?.source)])],
        limits: c.report.limits,
      });
      toast(nanoDict[lang].pdf.ready);
    } catch (e) {
      console.error('The report could not be made:', e);
      toast(c.report.failed, { tone: 'error' });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Button icon={FileText} loading={busy} onClick={make}>
      {nanoDict[lang].report}
    </Button>
  );
}
