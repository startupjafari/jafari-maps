import { useEffect } from 'react';
import { noPicture, STYLE_FACTS, useStyle, useWantedStyle } from '../../lib/settings';
import { PictureOnMap } from '../layers/PictureOnMap';
import { followCatalog, useCatalog } from '../layers/store';
import { groundPicture } from './ground';

/** What a style needs besides its colours: the picture under the map. */
export default function StyleOnMap() {
  const wanted = useWantedStyle();
  const asks = wanted !== 'system' && STYLE_FACTS[wanted].picture;
  const shows = STYLE_FACTS[useStyle()].picture;
  const catalog = useCatalog((s) => s.catalog);
  const picture = asks && catalog ? groundPicture(catalog.layers) : null;
  useEffect(() => (asks ? followCatalog() : undefined), [asks]);
  // The list is whole and there is none. While it is not known, the colours of the style are shown.
  const none = asks && !!catalog && !catalog.preparing && !picture;
  useEffect(() => noPicture.set({ yes: none }), [none]);
  // Below every picture that the user has switched on.
  return shows && picture ? <PictureOnMap layer={picture} opacity={1} id="style/ground" order={-100} /> : null;
}
