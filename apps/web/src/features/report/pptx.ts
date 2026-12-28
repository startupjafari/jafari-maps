import type { Language } from '@jafari/maps';
import { type Look, lookOf } from './brand';
import { jpegSize } from './pdf';
import { zipOf } from './zip';

/*
 * A presentation for PowerPoint: ECMA-376, transitional. Words, tables and bars are objects of PowerPoint itself, so all of it can be changed
 * there; only the map is a picture.
 */

export const PPTX = 'application/vnd.openxmlformats-officedocument.presentationml.presentation';
export interface Slide {
  title: string;
  sub?: string;
  text?: string;
  facts?: { label: string; value: string }[];
  rows?: { name: string; value: string }[];
  bars?: { name: string; value: number; text: string }[];
  /** A JPEG of the map. */
  picture?: Uint8Array | null;
  note?: string;
}
export interface Deck {
  lang: Language;
  title: string;
  sub: string;
  slides: Slide[];
  sources: { title: string; list: string[] };
}
/** 16:9, in points; a point is 12 700 EMU. */
const [W, H] = [960, 540];
const emu = (v: number) => Math.round(v * 12_700);
/** What XML 1.0 does not allow is left out, not escaped. */
const xml = (s: string) => s.replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\uFFFE\uFFFF]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/g, '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
const NS = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const LANGS: Record<Language, string> = { ru: 'ru-RU', kk: 'kk-KZ', en: 'en-US' };
const FONT = 'Segoe UI';
const [INK, SOFT, LINE] = ['#0b1220', '#4b5667', '#dbe2ec'];

interface Style {
  size: number;
  color?: string;
  bold?: boolean;
  align?: 'l' | 'r' | 'ctr';
  anchor?: 't' | 'ctr' | 'b';
}
class Page {
  private n = 1;
  private readonly out: string[] = [];
  readonly pictures: Uint8Array[] = [];
  constructor(private readonly lang: string) {}
  private id = (name: string) => `<p:cNvPr id="${++this.n}" name="${xml(name)}"/>`;
  private box = (x: number, y: number, w: number, h: number) => `<a:off x="${emu(x)}" y="${emu(y)}"/><a:ext cx="${emu(w)}" cy="${emu(h)}"/>`;
  private run = (s: string, o: Style) => `<a:r><a:rPr lang="${this.lang}" sz="${Math.round(o.size * 100)}"${o.bold ? ' b="1"' : ''} dirty="0"><a:solidFill><a:srgbClr val="${(o.color ?? INK).slice(1).toUpperCase()}"/></a:solidFill><a:latin typeface="${FONT}"/><a:cs typeface="${FONT}"/></a:rPr><a:t>${xml(s)}</a:t></a:r>`;
  private lines = (s: string, o: Style) => s.split('\n').map((l) => `<a:p><a:pPr algn="${o.align ?? 'l'}"/>${l ? this.run(l, o) : `<a:endParaRPr lang="${this.lang}"/>`}</a:p>`).join('');
  /** `holder`: the title of a slide is one for the outline and for a screen reader. */
  text(s: string, x: number, y: number, w: number, h: number, o: Style, holder = false) {
    this.out.push(`<p:sp><p:nvSpPr>${this.id(holder ? 'Title' : `Text ${this.n}`)}<p:cNvSpPr${holder ? '' : ' txBox="1"'}/><p:nvPr>${holder ? '<p:ph type="title"/>' : ''}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm>${this.box(x, y, w, h)}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" anchor="${o.anchor ?? 't'}"><a:normAutofit/></a:bodyPr><a:lstStyle/>${this.lines(s, o)}</p:txBody></p:sp>`);
  }
  rect(x: number, y: number, w: number, h: number, color: string, round = 0) {
    this.out.push(`<p:sp><p:nvSpPr>${this.id(`Shape ${this.n}`)}<p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>${this.box(x, y, w, h)}</a:xfrm><a:prstGeom prst="${round ? 'roundRect' : 'rect'}"><a:avLst>${round ? `<a:gd name="adj" fmla="val ${Math.round((round / Math.min(w, h)) * 100_000)}"/>` : ''}</a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="${color.slice(1).toUpperCase()}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="${this.lang}"/></a:p></p:txBody></p:sp>`);
  }
  /** Fills the frame, what is over its edges is cut; `whole`: nothing is cut. */
  picture(b: Uint8Array, x: number, y: number, w: number, h: number, alt: string, whole = false) {
    const { width, height } = jpegSize(b);
    const [frame, own] = [w / h, width / height];
    let crop = '';
    if (whole) {
      const k = Math.min(w / width, h / height);
      [w, h] = [width * k, height * k];
    } else if (own > frame) crop = `<a:srcRect l="${Math.round((1 - frame / own) * 50_000)}" r="${Math.round((1 - frame / own) * 50_000)}"/>`;
    else crop = `<a:srcRect t="${Math.round((1 - own / frame) * 50_000)}" b="${Math.round((1 - own / frame) * 50_000)}"/>`;
    this.pictures.push(b);
    this.out.push(`<p:pic><p:nvPicPr><p:cNvPr id="${++this.n}" name="Picture ${this.n}" descr="${xml(alt)}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId${this.pictures.length + 1}"/>${crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>${this.box(x, y, w, h)}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>`);
  }
  table(rows: readonly { name: string; value: string }[], x: number, y: number, w: number, tall: number, size: number) {
    const side = (n: string, on: boolean) => `<a:${n} w="${on ? 9525 : 0}">${on ? `<a:solidFill><a:srgbClr val="${LINE.slice(1).toUpperCase()}"/></a:solidFill>` : '<a:noFill/>'}</a:${n}>`;
    const cell = (s: string, o: Style) => `<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>${this.lines(s, o)}</a:txBody><a:tcPr marL="0" marR="0" marT="45720" marB="45720" anchor="ctr">${side('lnL', false)}${side('lnR', false)}${side('lnT', false)}${side('lnB', true)}<a:noFill/></a:tcPr></a:tc>`;
    const [a, b] = [emu(w * 0.52), emu(w) - emu(w * 0.52)];
    this.out.push(`<p:graphicFrame><p:nvGraphicFramePr>${this.id('Table')}<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm>${this.box(x, y, w, tall * rows.length)}</p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="${a}"/><a:gridCol w="${b}"/></a:tblGrid>${rows.map((r) => `<a:tr h="${emu(tall)}">${cell(r.name, { size })}${cell(r.value, { size, bold: true, align: 'r' })}</a:tr>`).join('')}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>`);
  }
  get xml() {
    return `${HEAD}<p:sld ${NS}><p:cSld><p:spTree>${TREE}${this.out.join('')}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>`;
  }
}
const TREE = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>';
/** PowerPoint measures its own letters; this only keeps long words within their place. */
const fitting = (s: string, w: number, size: number, least: number) => {
  while (size > least && s.length * size * 0.54 > w) size--;
  return size;
};
/** As much as fits into so many lines. */
const cut = (s: string, w: number, size: number, lines: number) => {
  const most = Math.floor((w / (size * 0.5)) * lines);
  return s.length <= most ? s : `${s.slice(0, most).replace(/\s+\S*$/, '')}…`;
};

function opening(deck: Deck, look: Look, made: string, lang: string): Page {
  const p = new Page(lang);
  const first = deck.slides.find((s) => s.picture)?.picture;
  p.rect(0, 0, W, H, look.band);
  if (first) p.picture(first, W * 0.52, 0, W * 0.48, H, deck.title);
  const wide = first ? W * 0.52 - 96 : W - 96;
  if (look.logo) {
    p.rect(48, 44, 150, 58, '#ffffff', 6);
    p.picture(look.logo, 56, 50, 134, 46, look.name || 'Logo', true);
  }
  p.text(look.name || 'Jafari Maps', 48, look.logo ? 116 : 48, wide, 24, { size: 16, bold: true, color: look.on });
  p.text(cut(deck.title, wide, 38, 4), 48, 180, wide, 190, { size: fitting(deck.title, wide * 3, 38, 24), bold: true, color: look.on, anchor: 'ctr' }, true);
  p.text(cut(deck.sub, wide, 16, 3), 48, 384, wide, 66, { size: 16, color: look.soft });
  p.text(made, 48, H - 56, wide, 20, { size: 12, color: look.soft });
  return p;
}
function page(s: Slide, look: Look, foot: string, n: number, all: number, lang: string): Page {
  const p = new Page(lang);
  p.rect(0, 0, 10, H, look.band);
  const half = !!s.picture;
  const wide = half ? 400 : W - 96;
  if (s.picture) p.picture(s.picture, W * 0.5, 0, W * 0.5, H, s.title);
  let y = 40;
  if (s.sub) {
    p.text(cut(s.sub, wide, 13, 1), 48, y, wide, 18, { size: 13, color: look.accent, bold: true });
    y += 24;
  }
  const size = fitting(s.title, wide * 2, 30, 20);
  const two = s.title.length * size * 0.54 > wide;
  p.text(cut(s.title, wide, size, 2), 48, y, wide, two ? size * 2.5 : size * 1.35, { size, bold: true }, true);
  y += (two ? size * 2.5 : size * 1.35) + 12;
  if (s.text) {
    const lines = Math.min(half ? 7 : 4, Math.ceil((s.text.length * 8) / wide) + 1);
    p.text(cut(s.text, wide, 16, lines), 48, y, wide, lines * 21, { size: 16, color: SOFT });
    y += lines * 21 + 10;
  }
  const facts = s.facts?.slice(0, half ? 4 : 6) ?? [];
  if (facts.length) {
    const columns = Math.min(half ? 2 : 3, facts.length);
    const w = (wide - (columns - 1) * 12) / columns;
    facts.forEach((f, i) => {
      const [x, top] = [48 + (i % columns) * (w + 12), y + Math.floor(i / columns) * 82];
      if (top + 72 > H - 46) return;
      p.rect(x, top, w, 70, '#f2f6fc', 8);
      p.text(f.value, x + 14, top + 10, w - 28, 30, { size: fitting(f.value, w - 28, 22, 12), bold: true, anchor: 'ctr' });
      p.text(cut(f.label, w - 28, 11, 1), x + 14, top + 44, w - 28, 16, { size: 11, color: SOFT });
    });
    y += Math.ceil(facts.length / columns) * 82 + 6;
  }
  if (s.bars?.length) {
    const list = s.bars.slice(0, Math.max(1, Math.floor((H - 50 - y) / 30)));
    const most = Math.max(...list.map((b) => Math.abs(b.value))) || 1;
    const [names, values] = [wide * 0.3, wide * 0.2];
    list.forEach((b, i) => {
      const top = y + i * 30;
      p.text(cut(b.name, names, 13, 1), 48, top, names - 10, 20, { size: 13, anchor: 'ctr' });
      p.rect(48 + names, top + 4, Math.max(2, ((wide - names - values) * Math.abs(b.value)) / most), 12, b.value < 0 ? '#c42b2b' : look.accent, 3);
      p.text(b.text, 48 + wide - values + 8, top, values - 8, 20, { size: 13, bold: true, align: 'r', anchor: 'ctr' });
    });
    y += list.length * 30 + 8;
  }
  if (s.rows?.length) {
    const list = s.rows.slice(0, Math.max(0, Math.floor((H - 50 - y) / 28)));
    if (list.length) p.table(list.map((r) => ({ name: cut(r.name, wide * 0.5, 13, 1), value: cut(r.value, wide * 0.46, 13, 1) })), 48, y, wide, 27, 13);
  }
  if (s.note) p.text(cut(s.note, wide, 9, 1), 48, H - 40, wide - 60, 12, { size: 9, color: SOFT });
  p.text(foot, 48, H - 24, wide - 60, 12, { size: 9, color: SOFT });
  p.text(`${n} / ${all}`, 48 + wide - 60, H - 24, 60, 12, { size: 9, color: SOFT, align: 'r' });
  return p;
}

/** More rows than one slide takes go on to the next ones. */
const MOST = 14;
const spread = (slides: readonly Slide[]) =>
  slides.flatMap((s): Slide[] => {
    if (!s.rows || s.rows.length <= MOST || s.picture) return [s];
    return Array.from({ length: Math.min(12, Math.ceil(s.rows.length / MOST)) }, (_, i) => ({ ...s, ...(i && { text: undefined, facts: undefined, bars: undefined }), rows: s.rows!.slice(i * MOST, (i + 1) * MOST) }));
  });

export function makePptx(deck: Deck, made: { date: Date; text: string }, look: Look = lookOf()): Uint8Array {
  const lang = LANGS[deck.lang];
  const foot = look.name ? `${look.name} · Jafari Maps` : 'Jafari Maps';
  const slides = spread(deck.slides);
  const last: Slide = { title: deck.sources.title, text: deck.sources.list.join('\n') };
  const all = slides.length + 2;
  const pages = [opening(deck, look, made.text, lang), ...slides.map((s, i) => page(s, look, foot, i + 2, all, lang))];
  const end = new Page(lang);
  end.rect(0, 0, 10, H, look.band);
  end.text(last.title, 48, 40, W - 96, 40, { size: 28, bold: true }, true);
  end.text(last.text!, 48, 100, W - 96, H - 160, { size: deck.sources.list.length > 14 ? 10 : 13, color: SOFT });
  end.text(foot, 48, H - 24, 400, 12, { size: 9, color: SOFT });
  pages.push(end);

  const files: { name: string; data: string | Uint8Array }[] = [];
  const add = (name: string, data: string | Uint8Array) => files.push({ name, data });
  const rels = (list: readonly [string, string][]) => `${HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${list.map(([type, target], i) => `<Relationship Id="rId${i + 1}" Type="${type}" Target="${target}"/>`).join('')}</Relationships>`;
  const type = (part: string, kind: string) => `<Override PartName="${part}" ContentType="application/vnd.openxmlformats-officedocument.${kind}+xml"/>`;
  add('[Content_Types].xml', `${HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="jpeg" ContentType="image/jpeg"/>${type('/ppt/presentation.xml', 'presentationml.presentation.main')}${type('/ppt/slideMasters/slideMaster1.xml', 'presentationml.slideMaster')}${type('/ppt/slideLayouts/slideLayout1.xml', 'presentationml.slideLayout')}${type('/ppt/theme/theme1.xml', 'theme')}${type('/docProps/app.xml', 'extended-properties')}<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>${pages.map((_, i) => type(`/ppt/slides/slide${i + 1}.xml`, 'presentationml.slide')).join('')}</Types>`);
  add('_rels/.rels', rels([[`${REL}/officeDocument`, 'ppt/presentation.xml'], ['http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties', 'docProps/core.xml'], [`${REL}/extended-properties`, 'docProps/app.xml']]));
  const when = made.date.toISOString().replace(/\.\d+Z$/, 'Z');
  add('docProps/core.xml', `${HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>${xml(deck.title)}</dc:title><dc:creator>${xml(look.name || 'Jafari Maps')}</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">${when}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">${when}</dcterms:modified></cp:coreProperties>`);
  add('docProps/app.xml', `${HEAD}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Jafari Maps</Application><Slides>${pages.length}</Slides></Properties>`);
  add('ppt/presentation.xml', `${HEAD}<p:presentation ${NS} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>${pages.map((_, i) => `<p:sldId id="${256 + i}" r:id="rId${i + 3}"/>`).join('')}</p:sldIdLst><p:sldSz cx="${emu(W)}" cy="${emu(H)}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>`);
  add('ppt/_rels/presentation.xml.rels', rels([[`${REL}/slideMaster`, 'slideMasters/slideMaster1.xml'], [`${REL}/theme`, 'theme/theme1.xml'], ...pages.map((_, i): [string, string] => [`${REL}/slide`, `slides/slide${i + 1}.xml`])]));
  const holder = `<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="${emu(48)}" y="${emu(40)}"/><a:ext cx="${emu(W - 96)}" cy="${emu(60)}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="${lang}"/></a:p></p:txBody></p:sp>`;
  add('ppt/slideMasters/slideMaster1.xml', `${HEAD}<p:sldMaster ${NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>${TREE}${holder}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:defRPr sz="2800" b="1"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr sz="1600"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>`);
  add('ppt/slideMasters/_rels/slideMaster1.xml.rels', rels([[`${REL}/slideLayout`, '../slideLayouts/slideLayout1.xml'], [`${REL}/theme`, '../theme/theme1.xml']]));
  add('ppt/slideLayouts/slideLayout1.xml', `${HEAD}<p:sldLayout ${NS} type="titleOnly" preserve="1"><p:cSld name="Title Only"><p:spTree>${TREE}${holder}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>`);
  add('ppt/slideLayouts/_rels/slideLayout1.xml.rels', rels([[`${REL}/slideMaster`, '../slideMasters/slideMaster1.xml']]));
  add('ppt/theme/theme1.xml', themeOf(look));
  let media = 0;
  /** One picture on several slides is one file. */
  const kept = new Map<Uint8Array, string>();
  pages.forEach((p, i) => {
    add(`ppt/slides/slide${i + 1}.xml`, p.xml);
    add(`ppt/slides/_rels/slide${i + 1}.xml.rels`, rels([[`${REL}/slideLayout`, '../slideLayouts/slideLayout1.xml'], ...p.pictures.map((b): [string, string] => {
      if (!kept.has(b)) {
        kept.set(b, `../media/image${++media}.jpeg`);
        add(`ppt/media/image${media}.jpeg`, b);
      }
      return [`${REL}/image`, kept.get(b)!];
    })]));
  });
  return zipOf(files);
}
function themeOf(look: Look): string {
  const color = (name: string, c: string) => `<a:${name}><a:srgbClr val="${c.slice(1).toUpperCase()}"/></a:${name}>`;
  const fill = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>';
  const line = `<a:ln w="9525">${fill}</a:ln>`;
  const font = `<a:latin typeface="${FONT}"/><a:ea typeface=""/><a:cs typeface=""/>`;
  return `${HEAD}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Jafari Maps"><a:themeElements><a:clrScheme name="Jafari Maps">${color('dk1', INK)}${color('lt1', '#ffffff')}${color('dk2', '#0b1424')}${color('lt2', '#f2f6fc')}${color('accent1', look.accent)}${color('accent2', '#f47230')}${color('accent3', '#00b894')}${color('accent4', '#f2a600')}${color('accent5', '#ee7fac')}${color('accent6', '#6a4ce2')}${color('hlink', look.accent)}${color('folHlink', '#4b5667')}</a:clrScheme><a:fontScheme name="Jafari Maps"><a:majorFont>${font}</a:majorFont><a:minorFont>${font}</a:minorFont></a:fontScheme><a:fmtScheme name="Jafari Maps"><a:fillStyleLst>${fill.repeat(3)}</a:fillStyleLst><a:lnStyleLst>${line.repeat(3)}</a:lnStyleLst><a:effectStyleLst>${'<a:effectStyle><a:effectLst/></a:effectStyle>'.repeat(3)}</a:effectStyleLst><a:bgFillStyleLst>${fill.repeat(3)}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`;
}
