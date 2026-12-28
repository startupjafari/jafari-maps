import { IconButton } from '@jafari/maps-ui';
import { Pause, Play, RotateCcw } from 'lucide-react';
import { useEffect } from 'react';
import { useLang } from '../../i18n';
import { historyDict } from '../../i18n/nano-history';
import { dayTime, num } from '../../i18n/plural';
import { useStore } from '../../lib/store';
import { useMap } from '../../map/controller';
import { type Player, SPEEDS, strength } from './history';
import './history.css';

/** The clock of a history: how many by now, when, and the strongest so far. */
export default function HistoryCard({ player }: { player: Player }) {
  const lang = useLang();
  const d = historyDict[lang];
  const map = useMap();
  const { at, n, best, playing, speed } = useStore(player.state, (s) => s);
  const { from, to, kind } = player.what;
  useEffect(() => {
    if (!map) return;
    player.attach(map);
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (at === from) {
      if (still) player.show(to);
      else player.play();
    }
    return () => player.detach();
  }, [map, player]);
  const k = (at - from) / (to - from || 1);
  const high = Math.max(...player.bars);
  return (
    <div className="history">
      <div className="history__now">
        <div>
          <strong className="jm-num">{num(lang, n)}</strong>
          <span>{d.count[kind]}</span>
        </div>
        <div>
          <strong className="jm-num">{dayTime(lang, at)}</strong>
          <span>{best && best.value ? `${strength(best, lang)} · ${dayTime(lang, best.at)}` : '\u00A0'}</span>
        </div>
      </div>
      <div className="history__time">
        <svg viewBox={`0 0 ${player.bars.length} 24`} preserveAspectRatio="none" aria-hidden>
          {player.bars.map((b, i) => (b ? <rect key={i} x={i + 0.12} width={0.76} y={24 - Math.max(1.5, 24 * Math.sqrt(b / high))} height={24} data-on={i / player.bars.length < k || undefined} /> : null))}
        </svg>
        <input type="range" aria-label={d.time} aria-valuetext={dayTime(lang, at)} min={0} max={1000} step={1} value={Math.round(k * 1000)} onChange={(e) => {
          player.stop();
          player.show(from + (Number(e.target.value) / 1000) * (to - from));
        }} />
      </div>
      <div className="history__do">
        <IconButton label={playing ? d.pause : at >= to ? d.restart : d.play} icon={playing ? Pause : at >= to ? RotateCcw : Play} onClick={() => (playing ? player.stop() : player.play())} />
        <div role="group" aria-label={d.speed}>
          {SPEEDS.map((s) => (
            <button key={s} type="button" aria-pressed={s === speed} onClick={() => player.speed(s)}>
              {d.times(s)}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
