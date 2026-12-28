import { isObject, load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { jpegSize, type Pdf } from './pdf';

/** How the reports of a company look. Kept in this browser. */
export interface Brand {
  name: string;
  /** `#rrggbb`, or empty: the colours of the map. */
  color: string;
  /** A JPEG on white as a data address: PDF and PowerPoint both take it as it is. */
  logo: string;
}
const NONE: Brand = { name: '', color: '', logo: '' };
const isColor = (s: string) => /^#[\da-f]{6}$/i.test(s);
const isBrand = (v: unknown): v is Brand => isObject(v) && typeof v.name === 'string' && typeof v.color === 'string' && (!v.color || isColor(v.color)) && typeof v.logo === 'string' && (!v.logo || v.logo.startsWith('data:image/jpeg;base64,'));
export const brand = createStore<Brand>(load('report-brand', isBrand, NONE));
export const useBrand = () => useStore(brand, (s) => s);
/** `false`: there is no room for it, and nothing has changed. */
export function setBrand(p: Partial<Brand>): boolean {
  const next = { ...brand.get(), ...p };
  if (!isBrand(next) || !save('report-brand', next)) return false;
  brand.set(next);
  return true;
}
export const dropBrand = () => (save('report-brand', null), brand.set(NONE));

const parts = (c: string) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16) / 255);
/** Relative luminance, WCAG 2. */
export const light = (c: string) => parts(c).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i]!, 0);
export const mixed = (a: string, b: string, k: number) => `#${parts(a).map((v, i) => Math.round((v + (parts(b)[i]! - v) * k) * 255).toString(16).padStart(2, '0')).join('')}`;

export interface Look {
  /** The band at the head and what is written on it. */
  band: string;
  on: string;
  soft: string;
  /** For lines and small marks on white: never too pale to be seen. */
  accent: string;
  name: string;
  logo: Uint8Array | null;
}
export function lookOf(b: Brand = brand.get()): Look {
  const logo = b.logo ? Uint8Array.from(atob(b.logo.slice(b.logo.indexOf(',') + 1)), (c) => c.charCodeAt(0)) : null;
  if (!b.color) return { band: '#0b1424', on: '#ffffff', soft: '#9fb0c8', accent: '#2563eb', name: b.name, logo };
  const on = light(b.color) > 0.19 ? '#0b1220' : '#ffffff';
  let accent = b.color;
  while (light(accent) > 0.25) accent = mixed(accent, '#000000', 0.15);
  return { band: b.color, on, soft: mixed(on, b.color, 0.28), accent, name: b.name, logo };
}

/** The name or the sign of the company at the head of a page, where that of the map stands otherwise. `y`: the line of the words. */
export function signOf(pdf: Pdf, look: Look, x: number, y: number, size = 11) {
  let left = x;
  if (look.logo) {
    const { width, height } = jpegSize(look.logo);
    const h = 26;
    const w = Math.min(150, (h * width) / height);
    pdf.rect(x, y - 19, w + 8, h + 4, '#ffffff', 5);
    pdf.picture(look.logo, x + 4, y - 17, w, h, 2);
    left += w + 18;
  }
  const name = look.name || (look.logo ? '' : 'Jafari Maps');
  if (name) pdf.text(pdf.wrap(name, 300, size, 'bold')[0] ?? '', left, y, { size, font: 'bold', color: look.on });
}
/** At the foot: the map is always named, its data are its own. */
export const footOf = (look: Look) => (look.name ? `${look.name} · Jafari Maps` : 'Jafari Maps');

/** Any picture the browser can show, as a small JPEG on white. */
export async function logoOf(file: Blob): Promise<string> {
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    // An SVG may have no size of its own.
    const [w, h] = [img.naturalWidth || 300, img.naturalHeight || 150];
    const k = Math.min(1, 480 / w, 240 / h);
    const c = Object.assign(document.createElement('canvas'), { width: Math.max(1, Math.round(w * k)), height: Math.max(1, Math.round(h * k)) });
    const g = c.getContext('2d')!;
    g.fillStyle = '#ffffff';
    g.fillRect(0, 0, c.width, c.height);
    g.drawImage(img, 0, 0, c.width, c.height);
    return c.toDataURL('image/jpeg', 0.92);
  } finally {
    URL.revokeObjectURL(url);
  }
}
