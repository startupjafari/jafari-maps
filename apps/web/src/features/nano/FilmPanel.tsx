import { Button, IconButton } from '@jafari/maps-ui';
import { Clapperboard, Download, RectangleHorizontal, RectangleVertical, Share2, Volume2, VolumeOff, X } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { filmDict } from '../../i18n/nano-film';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { dropFilm, film, startFilm, useFilm } from './film-store';
import { reel } from './show';
import { useNano } from './store';
import { canSpeak, useVoice, wake } from './voice-speak';
import './film.css';

/** Beside the star: the show that has ended as a file. */
export function FilmButton() {
  const d = filmDict[useLang()];
  // The answer or the places decide whether there is something to film.
  useNano((s) => s.answer ?? s.stops);
  return reel() ? <IconButton label={d.save} icon={Clapperboard} onClick={() => film.set({ step: 'choose' })} /> : null;
}

const clock = (ms: number) => `${Math.floor(ms / 60_000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}`;

/** Takes the place of the buttons while a film is chosen, made and handed over. */
export default function FilmPanel() {
  const lang = useLang();
  const d = filmDict[lang];
  const { step, part, file, url, ms, note } = useFilm((s) => s);
  const loud = useVoice((s) => s.on);
  const speaks = useVoice((s) => s.speak.includes(lang)) && canSpeak(lang) && typeof AudioEncoder !== 'undefined';
  const [voiced, setVoiced] = useState<boolean | null>(null);
  const close = <IconButton label={d.close} icon={X} onClick={dropFilm} />;
  if (step === 'choose') {
    const start = (format: 'wide' | 'tall') => {
      if (voiced ?? loud) wake();
      void startFilm(format, speaks && (voiced ?? loud));
    };
    return (
      <section className="film" aria-label={d.save}>
        <header>
          <p>{d.how}</p>
          {close}
        </header>
        <div className="film__kinds">
          <Button variant="primary" icon={RectangleHorizontal} onClick={() => start('wide')}>
            {d.wide}
          </Button>
          <Button variant="primary" icon={RectangleVertical} onClick={() => start('tall')}>
            {d.tall}
          </Button>
        </div>
        {speaks && (
          <button type="button" role="switch" className="film__voice" aria-checked={voiced ?? loud} onClick={() => setVoiced(!(voiced ?? loud))}>
            {(voiced ?? loud) ? <Volume2 size={20} aria-hidden /> : <VolumeOff size={20} aria-hidden />}
            <span>{d.voice}</span>
            <i aria-hidden />
          </button>
        )}
      </section>
    );
  }
  if (step === 'preparing' || step === 'making' || step === 'finishing')
    return (
      <section className="film" aria-label={d.save}>
        <header>
          <p role="status">
            {d[step]}
            {step === 'making' && <span className="jm-num"> · {num(lang, Math.round(part * 100))}%</span>}
          </p>
          <IconButton label={d.cancel} icon={X} onClick={dropFilm} />
        </header>
        <progress value={step === 'preparing' ? undefined : part} aria-label={d[step]} />
        <p className="film__note">{d.stay}</p>
      </section>
    );
  if (step === 'ready' && file && url) {
    const files = { files: [file] };
    const shares = !!navigator.canShare?.(files) && matchMedia('(pointer: coarse)').matches;
    return (
      <section className="film" aria-label={d.save}>
        <header>
          <p role="status">
            {d.ready}
            <span className="jm-num"> · {d.file(clock(ms), `${num(lang, file.size / 1e6, 1)}\u00A0${unitName('MB', lang)}`)}</span>
          </p>
          {close}
        </header>
        <div className="film__kinds">
          <a className="jm-btn jm-btn--primary" href={url} download={file.name}>
            <Download size={18} aria-hidden />
            {d.download}
          </a>
          {shares && (
            <Button variant="secondary" icon={Share2} onClick={() => void navigator.share(files).catch(() => {})}>
              {d.share}
            </Button>
          )}
        </div>
        {note && <p className="film__note">{d[note]}</p>}
      </section>
    );
  }
  return (
    <section className="film" aria-label={d.save}>
      <header>
        <p role="alert">{step === 'unsupported' ? d.unsupported : d.failed}</p>
        {close}
      </header>
    </section>
  );
}
