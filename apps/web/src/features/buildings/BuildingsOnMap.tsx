import { useEffect } from 'react';
import { useTheme } from '../../lib/settings';
import { useMap } from '../../map/controller';
import { heightColors } from './facts';

/** Colours of buildings by height. */
export default function BuildingsOnMap() {
  const map = useMap();
  const theme = useTheme();
  useEffect(() => map?.setBuildingColors(heightColors(theme)), [map, theme]);
  return null;
}
