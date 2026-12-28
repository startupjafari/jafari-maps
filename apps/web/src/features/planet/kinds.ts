import { CircleDot, Flag, type LucideIcon, MapPin, Mountain, Route, Waves } from 'lucide-react';

const ICONS: Record<string, LucideIcon> = {
  crater: CircleDot, catena: CircleDot, mare: Waves, oceanus: Waves, sinus: Waves, lacus: Waves, palus: Waves, mons: Mountain, dorsum: Mountain,
  promontorium: Mountain, rupes: Mountain, landing_site: Flag, rover_track: Route,
};
export const kindIcon = (c: string): LucideIcon => ICONS[c] ?? MapPin;
