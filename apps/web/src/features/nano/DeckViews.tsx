import { Button, Segmented, TextField, toast } from '@jafari/maps-ui';
import { Copy, ImagePlus, Play, Save, Trash2, X } from 'lucide-react';
import { useEffect, useId, useState } from 'react';
import { useLang } from '../../i18n';
import { deckDict } from '../../i18n/nano-deck';
import { api } from '../../lib/api';
import { EMPTY, nav, serialize } from '../../lib/nav';
import { useSession } from '../../lib/session';
import { copy } from '../../lib/share';
import { cameraStore } from '../../map/controller';
import { dropBrand, logoOf, lookOf, setBrand, useBrand } from '../report/brand';
import { Here, OnServer } from './BriefPlan';
import { keepScript, loadScript, MOST_LINES, readScript } from './script';
import { pickFiles } from './sheet-run';
import { show } from './show';
import './deck.css';

function Area({ label, value, rows, hint, onChange, placeholder }: { label: string; value: string; rows: number; hint?: string; placeholder?: string; onChange(v: string): void }) {
  const id = useId();
  return (
    <div className="deck__area">
      <label htmlFor={id}>{label}</label>
      <textarea id={id} rows={rows} value={value} placeholder={placeholder} spellCheck={false} aria-describedby={hint && `${id}h`} onChange={(e) => onChange(e.target.value)} />
      {hint && <p id={`${id}h`}>{hint}</p>}
    </div>
  );
}

export function ScriptView() {
  const w = deckDict[useLang()].script;
  const [text, setText] = useState(loadScript);
  const n = readScript(text).length;
  return (
    <section className="deck" aria-label={w.title}>
      <Area label={w.label} rows={7} value={text} placeholder={w.sample} hint={n > MOST_LINES ? w.many(MOST_LINES) : w.kept} onChange={(v) => (setText(v), keepScript(v))} />
      <Button variant="primary" icon={Play} disabled={!n || n > MOST_LINES} onClick={() => void show(w.order)}>{w.play}</Button>
    </section>
  );
}

export function BrandView() {
  const w = deckDict[useLang()].brand;
  const b = useBrand();
  const id = useId();
  const look = lookOf(b);
  const keep = (p: Parameters<typeof setBrand>[0]) => setBrand(p) || toast(w.full, { tone: 'error' });
  const pick = () => pickFiles('image/*', false, ([f]) => void logoOf(f!).then((logo) => keep({ logo }), () => toast(w.bad, { tone: 'error' })));
  return (
    <section className="deck" aria-label={w.title}>
      <div className="deck__head" role="img" aria-label={w.preview} style={{ background: look.band, color: look.on }}>
        {b.logo && <img src={b.logo} alt="" />}
        <strong>{b.name || (b.logo ? '' : 'Jafari Maps')}</strong>
        <span style={{ color: look.soft }}>{w.page}</span>
      </div>
      <TextField label={w.name} value={b.name} maxLength={80} onChange={(e) => keep({ name: e.target.value })} />
      <div className="deck__color">
        <label htmlFor={id}>{w.color}</label>
        <input id={id} type="color" value={b.color || look.band} onChange={(e) => keep({ color: e.target.value })} />
      </div>
      <div className="deck__do">
        <Button icon={ImagePlus} onClick={pick}>{w.logo}</Button>
        {b.logo && <Button icon={Trash2} onClick={() => keep({ logo: '' })}>{w.drop}</Button>}
        {(b.name || b.color || b.logo) && <Button variant="ghost" icon={X} onClick={dropBrand}>{w.reset}</Button>}
      </div>
    </section>
  );
}

const SIZES = { small: ['400', '300'], wide: ['100%', '450'], tall: ['100%', '700'] } as const;
type Size = keyof typeof SIZES;
/** What is put on a page of another site: only an address and sizes, nothing runs there. */
export function codeOf(origin: string, hash: string, size: Size, title: string) {
  const [width, height] = SIZES[size];
  const safe = (s: string) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
  return `<iframe src="${safe(`${origin}/embed${hash}`)}" title="${safe(title)}" width="${width}" height="${height}" style="border:0" loading="lazy" allowfullscreen></iframe>`;
}
const LOCAL = /^(?:localhost|127\.|10\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.|\[)/;

export function WidgetView() {
  const w = deckDict[useLang()].widget;
  const [size, setSize] = useState<Size>('wide');
  const { user, publicAccess } = useSession((s) => s);
  const admin = user?.role === 'owner' || user?.role === 'admin';
  const { dataset, layers, style } = nav.get();
  const [hash] = useState(() => serialize({ ...EMPTY, dataset, layers, style, camera: cameraStore.get() }));
  const code = codeOf(location.origin, hash, size, w.frame);
  return (
    <section className="deck" aria-label={w.title}>
      <Segmented label={w.size} value={size} options={(Object.keys(SIZES) as Size[]).map((value) => ({ value, label: w.sizes[value] }))} onChange={(v: Size) => setSize(v)} />
      <pre className="deck__code" aria-label={w.code} tabIndex={0}>{code}</pre>
      <Button variant="primary" icon={Copy} onClick={() => void copy(code, w.copied)}>{w.copy}</Button>
      {!publicAccess && <p>{w.private}</p>}
      {LOCAL.test(location.hostname) && <p>{w.local}</p>}
      {admin ? <Sites /> : <p>{w.open}</p>}
    </section>
  );
}

const siteOf = (s: string) => /^https?:\/\/[a-z\d.-]+(?::\d+)?\/?$/i.test(s);
function Sites() {
  const w = deckDict[useLang()].widget;
  const [text, setText] = useState<string | null>(null);
  const [kept, setKept] = useState(0);
  useEffect(() => {
    const ctl = new AbortController();
    api<{ sites: string[] }>('/embed', { signal: ctl.signal }).then((r) => (setText(r.sites.join('\n')), setKept(r.sites.length)), () => {});
    return () => ctl.abort();
  }, []);
  if (text === null) return null;
  const keep = async () => {
    const sites = text.split(/[\s,]+/).filter(Boolean);
    const bad = sites.find((s) => !siteOf(s));
    if (bad) return void toast(w.bad(bad), { tone: 'error' });
    try {
      const r = await api<{ sites: string[] }>('/embed', { method: 'PUT', body: { sites } });
      setText(r.sites.join('\n'));
      setKept(r.sites.length);
      toast(w.saved);
    } catch {
      toast(w.failed, { tone: 'error' });
    }
  };
  return (
    <>
      <Area label={w.sites} rows={4} value={text} hint={kept ? w.hint : `${w.none} ${w.hint}`} onChange={setText} />
      <Button icon={Save} onClick={() => void keep()}>{w.save}</Button>
    </>
  );
}

/** The same order as under a brief: a daily report is one and the same thing, wherever it was asked for. */
export function BriefOrder() {
  const user = useSession((s) => s.user);
  return <section className="brief">{user ? <OnServer /> : <Here />}</section>;
}
