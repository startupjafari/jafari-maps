import { useLang, useT } from '../../i18n';
import { useNav } from '../../lib/nav';
import { Looks } from '../view/Looks';
import { type BodyLayer, say, tileUrl } from './api';
import { useBody, useWords } from './body';
import { type Look, lookNow, looksOf, putLook, roomFor } from './looks';

/** A tile in the middle of the near side of the Moon, with mountains and a plain on it: zoom, column, row. */
const SEEN = [2, 1, 1] as const;
/** The small picture is a tile of the layer itself. */
function preview(l: BodyLayer, body: string, version: string): string | undefined {
  const main = l.frames.main;
  if (!main) return undefined;
  const z = Math.min(main.max_zoom, Math.max(main.min_zoom, SEEN[0]));
  const at = (v: number) => (z >= SEEN[0] ? v * 2 ** (z - SEEN[0]) : v >> (SEEN[0] - z));
  return tileUrl(body, version, l.id, 'main', z, at(SEEN[1]), at(SEEN[2]));
}

/** The looks the set of a body has, in the same column as those of the Earth. */
export function BodyLooks() {
  const t = useT();
  const c = useWords();
  const lang = useLang();
  const { id: body, dataset, layers } = useBody();
  const chosen = useNav((n) => n.bodyLayers);
  const looks = looksOf(layers);
  const pictures = looks.filter((l) => l.kind === 'picture').length;
  const full = (l: Look) => l.kind === 'relief' && !roomFor(l.id, layers, chosen);
  return (
    <>
      <Looks
        label={t.view.theme}
        value={lookNow(looks, chosen)?.id ?? null}
        onChange={(id) => putLook(looks.find((l) => l.id === id)!, layers)}
        // Its own name only where two of a kind have to be told apart.
        items={looks.map((l) => ({ id: l.id, label: l.kind === 'picture' && pictures > 1 ? say(l.layer.names, lang, l.id) : c.looks[l.kind], picture: preview(l.layer, body, dataset.version), closed: full(l) ? 'looks-full' : undefined }))}
      />
      {looks.some(full) && (
        <p className="muted small" id="looks-full">
          {c.layers.most}
        </p>
      )}
    </>
  );
}
