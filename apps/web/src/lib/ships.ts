import type { LngLat, ShipFix } from '@jafari/maps';
import { api } from './api';
import { type LayerSource, readSource } from './catalog';
import { around, list, number, text } from './flyers';
import { isObject } from './storage';

/** Ships as receivers have heard them: `/api/v1/live/ships`, docs/API.md. */
export interface Ship {
  mmsi: number;
  /** Seconds since 1970. */
  time: number;
  position: LngLat;
  speed: number | null;
  course: number | null;
  heading: number | null;
  /** Codes of ITU-R M.1371. */
  status: number | null;
  kind: number | null;
  name: string | null;
  callsign: string | null;
  imo: number | null;
  length: number | null;
  width: number | null;
  draught: number | null;
  destination: string | null;
  /** `10-27 09:00`, UTC. */
  eta: string | null;
}
export const MISSING = ['needs_key', 'key_refused', 'disabled', 'air_gapped', 'silent', 'blocked'] as const;
export type Missing = (typeof MISSING)[number];
export interface Sea {
  ships: readonly Ship[];
  /** In the area; from afar only a part of them comes. */
  total: number;
  /** Seconds until asking again may bring something. */
  next: number;
  waiting: boolean;
  /** Those that have given something. */
  sources: readonly LayerSource[];
  /** Why the source of the whole world gives nothing. */
  world: Missing | null;
}
/** The other one hears only the Baltic Sea. */
const WORLD = 'aishub-ships';

export function readSea(v: unknown): Sea {
  const o = isObject(v) ? v : {};
  const ships = list(o.ships).flatMap((s): Ship[] => {
    if (!isObject(s)) return [];
    const [mmsi, time, lon, lat] = [number(s.mmsi), number(s.time), number(s.lon), number(s.lat)];
    if (mmsi === null || time === null || lon === null || lat === null) return [];
    return [{
      mmsi, time, position: [lon, lat], speed: number(s.speed), course: number(s.course), heading: number(s.heading), status: number(s.status), kind: number(s.kind), name: text(s.name), callsign: text(s.callsign),
      imo: number(s.imo), length: number(s.length), width: number(s.width), draught: number(s.draught), destination: text(s.destination), eta: text(s.eta),
    }];
  });
  const sources = list(o.sources).filter(isObject);
  const world = sources.find((s) => s.id === WORLD);
  return {
    ships, total: Math.max(ships.length, number(o.total) ?? 0), next: Math.max(4, number(o.next) ?? 60), waiting: o.waiting === true,
    sources: sources.flatMap((s) => (s.missing ? [] : (readSource(s) ?? []))),
    world: !world ? 'disabled' : world.missing ? (MISSING.find((m) => m === world.missing) ?? 'blocked') : null,
  };
}
export const getShips = (where: { at: LngLat; radius: number } | null, signal?: AbortSignal) => api<unknown>(`/live/ships${around(where)}`, { signal }).then(readSea);

/** m/s: half a knot, less is the swing at an anchor and the error of the place. */
export const moves = (s: Ship) => (s.speed ?? 0) > 0.25;
export const shipFix = (s: Ship, color: string): ShipFix => ({ key: s.mmsi, time: s.time, position: s.position, speed: moves(s) ? s.speed! : 0, course: moves(s) ? s.course : null, heading: s.heading, color });

export const SHIP_KINDS = ['fishing', 'tug', 'dredger', 'diving', 'military', 'sailing', 'pleasure', 'fast', 'pilot', 'rescue', 'tender', 'cleaner', 'police', 'medical', 'passenger', 'cargo', 'tanker', 'ship'] as const;
export type ShipKind = (typeof SHIP_KINDS)[number];
const EXACT: Record<number, ShipKind> = { 30: 'fishing', 31: 'tug', 32: 'tug', 33: 'dredger', 34: 'diving', 35: 'military', 36: 'sailing', 37: 'pleasure', 50: 'pilot', 51: 'rescue', 52: 'tug', 53: 'tender', 54: 'cleaner', 55: 'police', 58: 'medical' };
const TENS: Record<number, ShipKind> = { 4: 'fast', 6: 'passenger', 7: 'cargo', 8: 'tanker' };
export const kindOfShip = (code: number | null): ShipKind => (code === null ? 'ship' : (EXACT[code] ?? TENS[Math.floor(code / 10)] ?? 'ship'));

/** Maritime identification digits and ISO 3166-1, https://www.itu.int/gladapp/Allocation/MIDs of 2026-12-26. 306 is of three islands at once and says nothing. */
const FLAGS = new Map<number, string>();
for (const row of (
  'AL:201|AD:202|AT:203|PT:204,255,263|BE:205|BY:206|BG:207|VA:208|CY:209-210,212|DE:211,218|GE:213|MD:214|MT:215,229,248-249,256|AM:216|DK:219-220|' +
  'ES:224-225|FR:226-228|GF:745|FI:230|FO:231|GB:232-235|GI:236|GR:237,239-241|HR:238|MA:242|HU:243|NL:244-246|IT:247|IE:250|IS:251|LI:252|LU:253|MC:254|' +
  'NO:257-259|PL:261|ME:262|RO:264|SE:265-266|SK:267|SM:268|CH:269|CZ:270|TR:271|UA:272|RU:273|MK:274|LV:275|EE:276|LT:277|SI:278|RS:279|AI:301|' +
  'US:303,338,366-369|AG:304-305|AW:307|BS:308-309,311|BM:310|BZ:312|BB:314|CA:316|KY:319|CR:321|CU:323|DM:325|DO:327|GP:329|GD:330|GL:331|GT:332|HN:334|' +
  'HT:336|JM:339|KN:341|LC:343|MX:345|MQ:347|MS:348|NI:350|PA:351-357,370-374|PR:358|SV:359|PM:361|TT:362|TC:364|VC:375-377|VG:378|VI:379|AF:401|SA:403|' +
  'BD:405|BH:408|BT:410|CN:412-414|TW:416|LK:417|IN:419|IR:422|AZ:423|IQ:425|IL:428|JP:431-432|TM:434|KZ:436|UZ:437|JO:438|KR:440-441|PS:443|KP:445|' +
  'KW:447|LB:450|KG:451|MO:453|MV:455|MN:457|NP:459|OM:461|PK:463|QA:466|SY:468|AE:470-471|TJ:472|YE:473,475|HK:477|BA:478|TF:501,607,618,635|AU:503|' +
  'MM:506|BN:508|FM:510|PW:511|NZ:512|KH:514-515|CX:516|CK:518|FJ:520|CC:523|ID:525|KI:529|LA:531|MY:533|MP:536|MH:538|NC:540|NU:542|NR:544|PF:546|PH:548|' +
  'TL:550|PG:553|PN:555|SB:557|AS:559|WS:561|SG:563-566|TH:567|TO:570|TV:572|VN:574|VU:576-577|WF:578|ZA:601|AO:603|DZ:605|SH:608,665|BI:609|BJ:610|' +
  'BW:611|CF:612|CM:613|CG:615|KM:616,620|CV:617|CI:619|DJ:621|EG:622|ET:624|ER:625|GA:626|GH:627|GM:629|GW:630|GQ:631|GN:632|BF:633|KE:634|LR:636-637|' +
  'SS:638|LY:642|LS:644|MU:645|MG:647|ML:649|MZ:650|MR:654|MW:655|NE:656|NG:657|NA:659|RE:660|RW:661|SD:662|SN:663|SC:664|SO:666|SL:667|ST:668|SZ:669|' +
  'TD:670|TG:671|TN:672|TZ:674,677|UG:675|CD:676|ZM:678|ZW:679|AR:701|BR:710|BO:720|CL:725|CO:730|EC:735|FK:740|GY:750|PY:755|PE:760|SR:765|UY:770|VE:775'
).split('|')) {
  const [country, numbers] = row.split(':') as [string, string];
  for (const part of numbers.split(',')) {
    const [from, to] = part.split('-').map(Number) as [number, number?];
    for (let n = from; n <= (to ?? from); n++) FLAGS.set(n, country);
  }
}
/** The country, ISO 3166-1. A boat of a ship has its digits after 98. */
export function flagOf(mmsi: number): string | null {
  const s = String(mmsi).padStart(9, '0');
  return FLAGS.get(Number(s.startsWith('98') ? s.slice(2, 5) : s.slice(0, 3))) ?? null;
}

/** The year is not sent: the one that brings it closest to when it was heard. */
export function arrival(eta: string | null, heard: number): number | null {
  const [, month, day, hour, minute] = /^(\d\d)-(\d\d) (\d\d):(\d\d)$/.exec(eta ?? '')?.map(Number) ?? [];
  if (!month) return null;
  const year = new Date(heard * 1000).getUTCFullYear();
  const all = [year - 1, year, year + 1].map((y) => Date.UTC(y, month - 1, day, hour, minute));
  return all.reduce((a, b) => (Math.abs(b - heard * 1000) < Math.abs(a - heard * 1000) ? b : a));
}
export const shipName = (s: Ship) => s.name ?? String(s.mmsi);
