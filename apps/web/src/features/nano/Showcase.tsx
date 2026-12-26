import { useEffect, useState } from 'react';
import { useLang } from '../../i18n';
import { deckDict } from '../../i18n/nano-deck';
import { date } from '../../i18n/plural';
import { useStore } from '../../lib/store';
import { showcase } from './showcase';
import './deck.css';

/** Over the map while it is a show for a hall. */
export default function Showcase() {
  return useStore(showcase, (s) => s.on) ? <Screen /> : null;
}

function Screen() {
  const lang = useLang();
  const { now, n } = useStore(showcase, (s) => s);
  const [time, setTime] = useState(Date.now);
  useEffect(() => {
    const id = setInterval(() => setTime(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  const clock = (timeZone?: string) => new Intl.DateTimeFormat('ru', { hour: '2-digit', minute: '2-digit', timeZone }).format(time);
  return (
    <div className="showcase">
      <div className="showcase__clock">
        <strong>{clock()}</strong>
        <span>{lang === 'kk' ? date(lang, time) : new Intl.DateTimeFormat(lang, { weekday: 'long', day: 'numeric', month: 'long' }).format(time)}</span>
      </div>
      <div className="showcase__exit">{deckDict[lang].showcase.exit}</div>
      {now && (
        <div className="showcase__now" key={n}>
          <span>{now.kind}</span>
          <h2>{now.title}</h2>
          {now.zone && <p>{clock(now.zone)}</p>}
          {now.lines.map((l) => <p key={l}>{l}</p>)}
          {now.note && <small>{now.note}</small>}
        </div>
      )}
    </div>
  );
}
