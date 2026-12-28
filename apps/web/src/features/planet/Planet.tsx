import { lazy, Suspense, useEffect } from 'react';
import { useT } from '../../i18n';
import { bodyOf, can, datasets, useLoad } from '../../lib/data';
import { usePhone } from '../../lib/media';
import { go, nav, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { mapState, useMapHandlers } from '../../map/controller';
import { Boundary } from '../Boundary';
import { closePanel } from '../close';
import { PlacesOnMap } from '../places/PlacesOnMap';
import { SearchSheet } from '../search/SearchSheet';
import { BodyProvider, useBody, useWords } from './body';
import { BodyControls, BodyModes, BodyPosition, BodyScale } from './Console';
import { Credits } from './Credits';
import { LayersOnBody } from './LayersOnBody';
import { Legends } from './Legends';
import { chosen, MissionsOnBody, siteAt } from './missions';
import { RulerOnBody } from './RulerOnBody';
import { SearchHints } from './SearchHints';
import { SunOnBody } from './SunOnBody';
import { bodyInfo } from './world';
import './planet.css';

const SHEETS = {
  object: lazy(() => import('./ObjectSheet')),
  here: lazy(() => import('./HereSheet')),
  view: lazy(() => import('./ViewSheet')),
  layers: lazy(() => import('./LayersSheet')),
  places: lazy(() => import('../places/PlacesSheet')),
  weather: lazy(() => import('./WeatherSheet')),
  analytics: lazy(() => import('./AnalyticsSheet')),
  measure: lazy(() => import('./MeasureSheet')),
  about: lazy(() => import('./AboutSheet')),
};

/** Everything of a body that is not the Earth over its map: its tools and data (docs/MOON.md). */
export default function Planet({ body, still }: { body: string; still: boolean }) {
  const dataset = useStore(datasets, (s) => s.bodies).find((d) => bodyOf(d) === body);
  // The map could not be made without this answer: it is here.
  const { data } = useLoad(dataset ? `${body} ${dataset.version}` : null, () => bodyInfo(body, dataset!.version));
  return (
    data &&
    dataset && (
      <BodyProvider id={body} info={data} dataset={dataset}>
        <OnBody still={still} />
      </BodyProvider>
    )
  );
}

function OnBody({ still }: { still: boolean }) {
  const t = useT();
  const phone = usePhone();
  // The missions are a part of the layers: one sheet for both.
  const panel = useNav((n) => (n.panel === 'missions' ? 'layers' : n.panel));
  useMapHandlers({
    click(e) {
      const { map } = mapState.get();
      const landing = map && siteAt(map, e.point, (e.originalEvent as PointerEvent).pointerType === 'mouse' ? 4 : 14);
      if (landing) return chosen.set({ id: landing.id }), go({ panel: 'missions' });
      const f = e.features.find((x) => OPENS.has(x.layer) || BODY_CLASS.test(x.class));
      const p = e.lngLat;
      if (f) go({ panel: 'object', object: f.id, q: '' });
      else if (['object', 'here'].includes(nav.get().panel ?? '')) closePanel();
      else if (p.every(Number.isFinite)) go({ panel: 'here', here: p });
    },
    contextmenu(e) {
      e.originalEvent.preventDefault();
      if (e.lngLat.every(Number.isFinite)) go({ panel: 'here', here: e.lngLat });
    },
  });
  const map = useStore(mapState, (s) => s.map);
  const flat = useNav((n) => n.flat);
  useEffect(() => map?.setProjection(flat ? 'mercator' : 'globe'), [map, flat]);
  const c = useWords();
  const { dataset } = useBody();
  const named = can(dataset, 'search');
  const View = still && panel ? SHEETS[panel as keyof typeof SHEETS] : undefined;
  return (
    <>
      <BodyModes />
      <div className="credit">
        <BodyPosition />
        {!phone && <BodyScale />}
        <span className="credit__text">
          <Credits />
        </span>
      </div>
      {phone && <BodyScale />}
      <BodyControls />
      <LayersOnBody />
      <SunOnBody />
      <MissionsOnBody />
      <PlacesOnMap quiet={panel === 'measure'} />
      <RulerOnBody />
      <Legends />
      <Boundary key={panel} sheet>
        {still && panel === 'search' && (
          <SearchSheet onClose={closePanel} none={{ title: named ? t.search.none : c.search.off, text: named ? c.search.noneText : c.search.offText }}>
            <SearchHints />
          </SearchSheet>
        )}
        <Suspense>{View && <View onClose={closePanel} />}</Suspense>
      </Boundary>
    </>
  );
}
/** What opens a card: names of the nomenclature, landings, tracks. */
const OPENS = new Set(['poi', 'place']);
const BODY_CLASS = /^(crater|mare|mons|vallis|rima|rupes|lacus|sinus|palus|oceanus|planitia|dorsum|catena|promontorium|planet_feature|landing_site|rover_track)$/;
