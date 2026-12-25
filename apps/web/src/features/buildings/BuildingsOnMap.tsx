import { useEffect } from 'react';
import { useSettings, useTheme } from '../../lib/settings';
import { useMap } from '../../map/controller';
import { heightColors } from './facts';

/** Colours of buildings by height, when they are asked for. */
export default function BuildingsOnMap() {
  const map = useMap();
  const on = useSettings((s) => s.heights);
  const theme = useTheme();
  useEffect(() => map?.setBuildingColors(on ? heightColors(theme) : null), [map, on, theme]);
  return null;
}
