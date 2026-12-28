import type { LngLat } from '@jafari/maps';
import { IconButton } from '@jafari/maps-ui';
import { Copy } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { date } from '../../i18n/plural';
import { usePlace } from '../../lib/place';
import { copy } from '../../lib/share';
import { type Landing, say } from './api';
import { useWords } from './body';
import { SourceFact } from './Source';
import { useAmount } from './words';

export const Line = ({ label, children }: { label: string; children: React.ReactNode }) => (
  <div className="fact">
    <dt>{label}</dt>
    <dd>{children}</dd>
  </div>
);

/** The place and how exact it is. */
function Place({ at, accuracy }: { at: LngLat; accuracy: number | null }) {
  const t = useT();
  const c = useWords();
  const amount = useAmount();
  const place = usePlace();
  return (
    <div className="fact">
      <dt>{c.coords}</dt>
      <dd className="fact__copy">
        <span>
          <span className="jm-num">{place(at, 4)}</span>
          <span className="cap muted small">
            {accuracy === null ? c.missions.noAccuracy : c.missions.accuracy(amount(accuracy, 'm'))}
          </span>
        </span>
        <IconButton label={t.object.copyCoords} icon={Copy} size={18} onClick={() => void copy(`${at[1].toFixed(5)}, ${at[0].toFixed(5)}`)} />
      </dd>
    </div>
  );
}

/** What the list of missions tells of one craft: the same in the list and in the card. */
export function LandingFacts({ site: l }: { site: Landing }) {
  const c = useWords();
  const lang = useLang();
  return (
    <>
      <Line label={c.missions.date}>{l.date === null ? c.missions.noDate : date(lang, l.date)}</Line>
      <Line label={c.missions.operator}>{l.operator ?? c.noData}</Line>
      <Line label={c.missions.what}>{say(l.kind, lang) || c.noData}</Line>
      <Line label={c.missions.end}>{say(l.outcome, lang) || c.noData}</Line>
      <Place at={l.position} accuracy={l.accuracy_m} />
      {l.things.length > 0 && <Line label={c.missions.beside}>{l.things.map((o) => say(o.names, lang, o.id)).join(', ')}</Line>}
    </>
  );
}

/** Whose the place and the other facts are. */
export function LandingOrigin({ site: l }: { site: Landing }) {
  const c = useWords();
  return (
    <dl className="facts facts--flush">
      {l.confidence && <Line label={c.missions.found}>{c.sure[l.confidence]}</Line>}
      <Line label={c.missions.placeSource}>
        <SourceFact source={l.source} full />
      </Line>
      {l.facts.length > 0 && (
        <Line label={c.missions.factSource}>
          {l.facts.map((s, i) => (
            <span key={i} className="cap">
              <SourceFact source={s} />
            </span>
          ))}
        </Line>
      )}
    </dl>
  );
}
