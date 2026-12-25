import type { LucideIcon } from 'lucide-react';
import {
  Banknote, Beer, BookOpen, Building, Building2, Bus, Camera, PlugZap, Toilet, Church, Clapperboard, Coffee, Cross, Crosshair,
  Drama, Dumbbell, Flame, Fuel, GraduationCap, Hospital, House, Hotel, Landmark, Mail, MapPin, Mountain, Plane, Route, School,
  Shield, ShoppingBag, ShoppingCart, SquareParking, Store, Tent, TrainFront, Trees, Utensils, Waves, Wrench, Droplet, MoonStar, Pill,
  Activity, Cloud, CloudRain, CloudSun, Construction, Gauge, Info, Radio, Snowflake, Sun, Thermometer, TriangleAlert, Truck, Video, Wind, Satellite, Database, ChartColumn, Map as MapIcon, createLucideIcon, Rocket, Sparkles,
} from 'lucide-react';

/** The same drawings as the signs on the map: the set has none of these. */
export const Cyclone = createLucideIcon('cyclone', [
  ['circle', { cx: 12, cy: 12, r: 4.5, key: 'eye' }],
  ['path', { d: 'M7.5 12C7.5 6 11 3 17 2.5', key: 'north' }],
  ['path', { d: 'M16.5 12c0 6-3.5 9-9.5 9.5', key: 'south' }],
]);
export const Volcano = createLucideIcon('volcano', [
  ['path', { d: 'M2 21 9 11h1.5l1.5 2 1.5-2H15l7 10Z', key: 'cone' }],
  ['path', { d: 'M12 7V3', key: 'middle' }],
  ['path', { d: 'M8 7 6 4', key: 'left' }],
  ['path', { d: 'm16 7 2-3', key: 'right' }],
]);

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

/** An icon of a layer: the lucide name from the catalogue → the picture here and the sign on the map (`OVERLAY_ICONS` of the SDK). */
const BY_NAME: Record<string, readonly [LucideIcon, string]> = {
  'graduation-cap': [GraduationCap, 'cap'], school: [School, 'school'], hospital: [Hospital, 'hospital'], landmark: [Landmark, 'columns'],
  banknote: [Banknote, 'bank'], pill: [Pill, 'pill'], 'shopping-cart': [ShoppingCart, 'cart'], 'shopping-bag': [ShoppingBag, 'bag'],
  utensils: [Utensils, 'food'], coffee: [Coffee, 'cup'], 'building-2': [Building2, 'building'], building: [Building, 'building'], fuel: [Fuel, 'fuel'],
  'plug-zap': [PlugZap, 'plug'], 'square-parking': [SquareParking, 'parking'], 'bus-front': [Bus, 'bus'], bus: [Bus, 'bus'],
  'train-front': [TrainFront, 'train'], plane: [Plane, 'plane'], construction: [Construction, 'cone'], 'bed-double': [Hotel, 'bed'], hotel: [Hotel, 'bed'],
  dumbbell: [Dumbbell, 'ball'], camera: [Camera, 'camera'], video: [Video, 'camera'], trees: [Trees, 'tree'], 'tree-pine': [Trees, 'tree'],
  waves: [Waves, 'wave'], droplet: [Droplet, 'water'], activity: [Activity, 'quake'], flame: [Flame, 'fire'], wind: [Wind, 'wind'], sun: [Sun, 'sun'],
  cloud: [Cloud, 'cloud'], 'cloud-sun': [CloudSun, 'cloud'], 'cloud-rain': [CloudRain, 'rain'], snowflake: [Snowflake, 'snow'],
  thermometer: [Thermometer, 'thermometer'], gauge: [Gauge, 'sensor'], radio: [Radio, 'sensor'], truck: [Truck, 'truck'], wrench: [Wrench, 'wrench'],
  'triangle-alert': [TriangleAlert, 'warning'], info: [Info, 'info'], shield: [Shield, 'shield'], mountain: [Mountain, 'mountain'], tent: [Tent, 'tent'],
  store: [Store, 'cart'], 'map-pin': [MapPin, 'dot'], satellite: [Satellite, 'dot'], database: [Database, 'dot'], 'chart-column': [ChartColumn, 'dot'], map: [MapIcon, 'dot'],
  route: [Route, 'dot'], cyclone: [Cyclone, 'cyclone'], volcano: [Volcano, 'volcano'],
  rocket: [Rocket, 'rocket'], sparkles: [Sparkles, 'star'],
};
/** Names of signs and of classes of the map are understood as well. */
export const layerIcon = (name: string): LucideIcon => (Object.hasOwn(BY_NAME, name) ? BY_NAME[name]![0] : (Object.values(BY_NAME).find((x) => x[1] === name)?.[0] ?? classIcon(name)));
export const layerSign = (name: string): string => (Object.hasOwn(BY_NAME, name) ? BY_NAME[name]![1] : Object.values(BY_NAME).some((x) => x[1] === name) ? name : 'dot');
