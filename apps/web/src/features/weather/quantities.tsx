import { useLang } from '../../i18n';
import { weatherDict } from '../../i18n/weather';
import type { CatalogLayer } from '../../lib/catalog';
import { layerIcon } from '../../lib/icons';
import { go, nav } from '../../lib/nav';
import { catalogStore, isOn, showOnly, useCatalog } from '../layers/store';
import { fieldOf, isForecast, modelsOf } from './store';
import { quantity, TIER } from './words';

/** As they are asked for most often; one we do not know comes last. */
const ORDER = ['temperature', 'precipitation', 'wind', 'gusts', 'humidity', 'pressure', 'clouds', 'snow'];
const place = (l: CatalogLayer) => (ORDER.indexOf(fieldOf(l)) + ORDER.length + 1) % (ORDER.length + 1);

/** What of a model can be put on the map. The tiers of the clouds stand behind the whole cover, if the server has it. */
export function tilesOf(layers: readonly CatalogLayer[]): CatalogLayer[] {
  const whole = layers.some((x) => fieldOf(x) === 'clouds');
  return layers.filter((x) => !whole || !TIER.test(fieldOf(x))).sort((a, b) => place(a) - place(b));
}

/** The one that was looked at last, until the page is closed. */
let last: string | null = null;

/** Puts the weather on the map or takes it away, like the other modes. With no forecast on the server the sheet tells so. */
export function toggleWeather() {
  const all = (catalogStore.get().catalog?.layers ?? []).filter(isForecast);
  const on = all.filter((l) => isOn(l, nav.get().layers));
  if (on.length) {
    last = on[0]!.id;
    showOnly(on, null);
    if (nav.get().panel === 'weather') go({ panel: null });
    return;
  }
  const first = all.find((l) => l.id === last) ?? tilesOf([...modelsOf(all).values()][0] ?? [])[0];
  if (first) showOnly([], first);
  else go({ panel: 'weather' });
}

/** All the quantities at hand: another one is one press away. */
export function Quantities({ on }: { on: readonly CatalogLayer[] }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const model = modelsOf(layers).get(on[0]?.source?.id ?? on[0]?.id ?? '') ?? [];
  const tiles = tilesOf(model);
  if (tiles.length < 2) return null;
  const shown = (x: CatalogLayer) => on.includes(x) || (fieldOf(x) === 'clouds' && on.some((y) => TIER.test(fieldOf(y))));
  return (
    <div className="quantities" role="group" aria-label={c.what}>
      {tiles.map((x) => {
        const Icon = layerIcon(x.icon);
        return (
          <button key={x.id} type="button" aria-pressed={shown(x)} onClick={() => showOnly(on, x)}>
            <Icon size={18} aria-hidden />
            <span>{c.short[fieldOf(x)] ?? quantity(x, c, lang)}</span>
          </button>
        );
      })}
    </div>
  );
}
