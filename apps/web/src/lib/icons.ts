import type { LucideIcon } from 'lucide-react';
import {
  Banknote, Beer, BookOpen, Building, Building2, Bus, Camera, PlugZap, Toilet, Church, Clapperboard, Coffee, Cross, Crosshair,
  Drama, Dumbbell, Flame, Fuel, GraduationCap, Hospital, House, Hotel, Landmark, Mail, MapPin, Mountain, Plane, Route, School,
  Shield, ShoppingBag, ShoppingCart, SquareParking, Store, Tent, TrainFront, Trees, Utensils, Waves, Wrench, Droplet, MoonStar, Pill,
} from 'lucide-react';

const BY_CLASS: Record<string, LucideIcon> = {
  coordinate: Crosshair, postcode: Mail,
  food: Utensils, cafe: Coffee, bar: Beer, shop: Store, supermarket: ShoppingCart, mall: ShoppingBag, market: ShoppingBag, pharmacy: Pill,
  hospital: Hospital, clinic: Cross, school: School, kindergarten: School, university: GraduationCap, library: BookOpen, bank: Landmark,
  atm: Banknote, post: Mail, government: Landmark, police: Shield, fire_station: Flame, embassy: Landmark, office: Building2, hotel: Hotel,
  attraction: Camera, museum: Landmark, monument: Landmark, viewpoint: Camera, theatre: Drama, cinema: Clapperboard, stadium: Dumbbell,
  sport: Dumbbell, park_poi: Trees, park: Trees, forest: Trees, garden: Trees, nature_reserve: Trees, mosque: MoonStar, church: Church,
  worship: Church, fuel: Fuel, charging: PlugZap, Toilet, parking: SquareParking, car_service: Wrench, bus_stop: Bus, bus_station: Bus,
  train_station: TrainFront, subway_station: TrainFront, railway: TrainFront, airport: Plane, aerodrome: Plane, toilets: Toilet,
  drinking_water: Droplet, camp: Tent, peak: Mountain, mountain_pass: Mountain, building: Building, building_part: Building, house_number: House,
  country: Building2, region: Building2, district: Building2, city: Building2, town: Building2, village: House, hamlet: House, suburb: Building2,
  neighbourhood: Building2, lake: Waves, river: Waves, river_area: Waves, reservoir: Waves, canal: Waves, stream: Waves, ocean: Waves,
};
const ROADS =
  /^(motorway|trunk|primary|secondary|tertiary|unclassified|residential_road|living_street|service|track|pedestrian|footway|cycleway|path|steps)/;

export const classIcon = (c: string): LucideIcon => BY_CLASS[c] ?? (ROADS.test(c) ? Route : MapPin);
