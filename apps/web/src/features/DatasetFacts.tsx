import type { DatasetInfo } from '@jafari/maps';
import { useLang, useT } from '../i18n';
import { can, CAPABILITIES } from '../lib/data';
import { openTerrainCredit } from './about/store';

export const datasetName = (d: DatasetInfo, lang: 'kk' | 'ru' | 'en') => d.names?.[lang] ?? d.names?.en ?? d.id;

/** The licence of the terrain asks for these exact words, whatever the language of the page. */
const TERRAIN_NOTICE =
  'produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all rights reserved';
const TERRAIN_DISCLAIMER =
  'The organisations in charge of the Copernicus programme by law or by delegation do not incur any liability for any use of the Copernicus WorldDEM-30';
const TERRAIN_SHORT = 'Copernicus DEM © DLR, Airbus';
const isTerrain = (a: { text: string }) => /copernicus/i.test(a.text);
/** Public domain: a credit is a courtesy and gives way where the line is short. */
const isFree = (a: { url: string }) => /naturalearthdata\.com/.test(a.url);
/** What the map must name in so many words, however narrow it is (docs/LICENSING.md). */
const isMain = (a: { text: string }) => /openstreetmap|overture/i.test(a.text) || isTerrain(a);
/** CLDR (Unicode-3.0) asks for its notice beside the data, Wikidata (CC0) for nothing: "About" names them. */
const isElsewhere = (a: { url: string }) => /unicode\.org|wikidata\.org/.test(a.url);
/** The other sources of a dataset, which share the end of the line with those of the layers. */
export const otherCredits = (d: DatasetInfo | null) => (d?.attribution ?? []).filter((a) => !isMain(a) && !isFree(a) && !isElsewhere(a));
const onMapText = (text: string) => text.replace(/^Overture Maps Foundation$/, 'Overture Maps');

/** Credits are links to the licence, as ODbL and the OSMF ask. On the map the terrain is
 *  credited in short, and the link leads to the full notice in "About". */
export function Credits({ dataset, onMap, terrain = true }: { dataset: DatasetInfo; onMap?: boolean; terrain?: boolean }) {
  const list = (dataset.attribution ?? []).filter((a) => !isTerrain(a) && (!onMap || isMain(a) || isFree(a)));
  if (dataset.terrain && terrain) list.push({ text: TERRAIN_SHORT, url: dataset.attribution?.find(isTerrain)?.url ?? '' });
  const gives = (a: { url: string }) => !!onMap && isFree(a);
  // Those that give way are last: the line must not begin with the comma after them.
  list.sort((a, b) => Number(gives(a)) - Number(gives(b)));
  return list.map((a, i) => (
    <span key={a.text} className={gives(a) ? 'credit__free' : undefined}>
      {i > 0 && ', '}
      {onMap && isTerrain(a) ? (
        <a href="#p=about" onClick={(e) => (e.preventDefault(), openTerrainCredit())}>
          {a.text}
        </a>
      ) : (
        <a href={/^https?:/.test(a.url) ? a.url : undefined} target="_blank" rel="noopener noreferrer">
          {onMap ? onMapText(a.text) : a.text}
        </a>
      )}
    </span>
  ));
}

/** What the height data is, whose it is and what nobody answers for. */
export function TerrainCredit({ dataset }: { dataset: DatasetInfo }) {
  const t = useT();
  const lang = useLang();
  const url = dataset.attribution?.find(isTerrain)?.url ?? '';
  return (
    <div className="section" id="terrain-credit">
      <h3>{t.data.capabilities.terrain}</h3>
      <p className="muted small">{t.data.terrain}</p>
      <p className="muted small" lang="en">
        {TERRAIN_NOTICE}. {TERRAIN_DISCLAIMER}.{' '}
        {/^https?:/.test(url) && (
          <a className="link" lang={lang} href={url} target="_blank" rel="noopener noreferrer">
            {t.data.licence}
          </a>
        )}
      </p>
    </div>
  );
}

export function DatasetFacts({ dataset: d }: { dataset: DatasetInfo }) {
  const t = useT();
  const lang = useLang();
  const names = (on: boolean) => CAPABILITIES.filter((c) => can(d, c) === on).map((c) => t.data.capabilities[c].toLowerCase());
  const [has, missing] = [names(true), names(false)];
  if (has[0]) has[0] = has[0][0]!.toUpperCase() + has[0].slice(1);
  return (
    <>
      <dl className="facts facts--flush">
        <div className="fact">
          <dt>{t.view.dataset}</dt>
          <dd>
            {datasetName(d, lang)}
            <span className="cap muted small jm-num">{t.menu.version(d.version)}</span>
          </dd>
        </div>
        <div className="fact">
          <dt>{t.data.source}</dt>
          <dd>
            {/* The terrain has its own section right below. */}
            <Credits dataset={d} terrain={false} />
          </dd>
        </div>
        <div className="fact">
          <dt>{t.data.has}</dt>
          <dd>
            {has.join(', ')}
            {missing.length > 0 && (
              <span className="cap muted small">
                {t.data.missing}: {missing.join(', ')}
              </span>
            )}
          </dd>
        </div>
      </dl>
      <p className="muted small">{t.data.odbl}</p>
    </>
  );
}
