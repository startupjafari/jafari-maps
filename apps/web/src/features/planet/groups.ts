import { Aperture, Atom, Flag, FlaskConical, Layers, type LucideIcon, Magnet, Mountain, Shapes, Snowflake, Sun, Thermometer } from 'lucide-react';

const ICONS: Record<string, LucideIcon> = {
  imagery: Aperture, relief: Mountain, geology: Shapes, minerals: FlaskConical, ice: Snowflake, hydrogen: Atom, temperature: Thermometer, gravity: Magnet, light: Sun, places: Flag,
};
export const groupIcon = (g: string): LucideIcon => ICONS[g] ?? Layers;
