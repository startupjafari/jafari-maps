#!/usr/bin/env python3
"""Writes ../src/regions.rs and outlines.bin: the regions that make up the world.

Usage: python3 regions.py <index.json> <sizes.json> <directory of .poly> <directory of CLDR> <countries.zip>

  index.json   https://download.geofabrik.de/index-v1-nogeom.json
  sizes.json   {id: [megabytes, ...]} from HEAD requests
  .poly        the outline next to every extract, `/` in ids written as `_`
  CLDR         main/{kk,ru,en}/territories.json of cldr-localenames-full 47.0.0
               as kk.json, ru.json, en.json (Unicode License v3)
  countries    ne_10m_admin_0_countries.zip of Natural Earth 5.1.1 (public
               domain): where the islands are that Geofabrik has nowhere

Only the standard library. Run again when Geofabrik adds or splits extracts.
"""
import json
import struct
import math
import sys
import zipfile
import zlib

index, sizes, polys, cldr, countries = sys.argv[1:6]
DATE = sys.argv[6] if len(sys.argv) > 6 else "2026-12-24"

# Extracts that repeat others: groups of countries and parts of countries.
REPEATS = {
    "dach", "sea", "britain-and-ireland", "alps", "great-britain",
    "south-africa-and-lesotho",
    "azores",  # is in the extract of Portugal
}
# Not in the outline of their countries, so extracts of their own. The rest of
# the Caribbean exists only inside the extract of Central America.
MORE = {
    "guadeloupe": "GP", "martinique": "MQ", "guyane": "GF", "reunion": "RE",
    "mayotte": "YT", "bermuda": "BM", "falklands": "FK", "us/puerto-rico": "PR",
}
MORE_MB = {
    "guadeloupe": 24.92, "martinique": 20.39, "guyane": 14.49, "reunion": 34.72,
    "mayotte": 10.99, "bermuda": 2.05, "falklands": 5.59, "us/puerto-rico": 74.64,
}
CARIBBEAN = "TT BB LC AG KN DM GD VC KY TC VG VI AI MS SX MF BL AW CW BQ".split()
# In no extract. Region, code of ISO 3166-1, code in Natural Earth and the
# parts to take there, continent of UN M49. The outline is a box around each
# island; what others have already is left out. Nobody tells their size.
ISLANDS = [
    ("bouvet-island", "BV", "NOR", lambda box: box[3] < 0, "south-america"),
    ("south-georgia", "GS", "SGS", lambda box: True, "south-america"),
    ("french-southern-territories", "TF", "ATF", lambda box: True, "africa"),
    ("british-indian-ocean-territory", "IO", "IOT", lambda box: True, "africa"),
    ("us-outlying-islands", "UM", "UMI", lambda box: True, "australia-oceania"),
]
AROUND = 0.35  # degrees of latitude, more than the 12 miles of a coastal sea
# Too large to build at once: made of parts. Megabytes from the page
# https://download.geofabrik.de/north-america/us/index.html, 2026-12-24.
PARTS = {
    "us": {"us-midwest": 2577, "us-northeast": 1825, "us-pacific": 173, "us-south": 4188, "us-west": 3436},
}
# Extracts whose roads do not fit into 5 GB of memory: cut by straight lines, a
# little over them on both sides. Ways are cut whole, so roads go on in the
# next part. [west, south, east, north] in degrees and megabytes: sums over the
# extracts of their regions on the pages of Geofabrik, 2026-12-24, those on the
# line by eye. `jmaps world split` counts the real sizes.
OVER = 0.02
CUTS = {
    "germany": {"south": ([-180, -90, 180, 50.86], 2340), "north": ([-180, 50.86, 180, 90], 2560)},
    "france": {"south": ([-180, -90, 180, 46.87], 2570), "north": ([-180, 46.87, 180, 90], 2520)},
    # The end of Chukotka is beyond the 180th meridian.
    "russia": {"west": ([-100, -90, 54.7, 90], 2530), "east": ([54.7, -90, 260, 90], 1660)},
    "canada": {
        "west": ([-180, -90, -95.15, 60], 1950), "east": ([-95.15, -90, 180, 60], 2600),
        "north": ([-180, 60, 180, 90], 1950),
    },
    "us-south": {"west": ([-180, -90, -83, 90], 2100), "east": ([-83, -90, 180, 90], 2090)},
    "us-west": {"south": ([-180, -90, 180, 42], 2450), "north": ([-180, 42, 180, 90], 990)},
}
# Words for parts, ours: no open source has names of these parts.
SIDES = {
    "north": ("солтүстік", "север", "north"), "south": ("оңтүстік", "юг", "south"),
    "west": ("батыс", "запад", "west"), "east": ("шығыс", "восток", "east"),
    "northeast": ("солтүстік-шығыс", "северо-восток", "northeast"),
    "midwest": ("Орта Батыс", "Средний Запад", "Midwest"),
    "pacific": ("Тынық мұхит", "Тихий океан", "Pacific"),
}
# Codes that the index lacks, first those that give the name.
CODES = {
    "comores": ["KM"], "kosovo": ["XK"], "canary-islands": ["ES"],
    "guernsey-jersey": ["GG", "JE"], "isle-of-man": ["IM"],
    "american-oceania": ["AS", "GU", "MP"],
    "ile-de-clipperton": ["FR"],
    "gcc-states": ["SA", "AE", "OM", "QA", "KW", "BH"],
    "israel-and-palestine": ["IL", "PS"],
}
# Smaller territories inside of an extract; not in its name.
INSIDE = {
    "italy": ["SM", "VA"], "spain": ["GI"], "morocco": ["EH"], "norway": ["SJ"],
    "finland": ["AX"], "china": ["HK", "MO"], "australia": ["NF", "CX", "CC", "HM"],
    "canada": ["PM"],
}
NAMES = {"canary-islands": "IC", "ile-de-clipperton": "CP", "caribbean": "029"}
# In use since 0.1.0; CLDR has another accepted form.
KEEP = {"kyrgyzstan": ("Қырғызстан", "Кыргызстан", "Kyrgyzstan"),
        "moldova": ("Молдова", "Молдова", "Moldova")}
# ADM0_A3 of Natural Earth where it is not ISO 3166-1 alpha-3.
A3 = dict(p.split(":") for p in """
KZ:KAZ KG:KGZ UZ:UZB TJ:TJK TM:TKM RU:RUS BY:BLR AM:ARM AZ:AZE MD:MDA MN:MNG MC:MCO ID:IDN MY:MYS CL:CHL BO:BOL PE:PER
AR:ARG CY:CYP IN:IND CN:CHN LB:LBN ET:ETH SS:SDS SO:SOM KE:KEN MW:MWI TZ:TZA SY:SYR FR:FRA SR:SUR GY:GUY KR:KOR KP:PRK
MA:MAR CR:CRI NI:NIC CG:COG CD:COD BT:BTN UA:UKR NA:NAM ZA:ZAF LT:LTU BR:BRA UY:URY CZ:CZE DE:DEU EE:EST LV:LVA
NO:NOR SE:SWE FI:FIN VN:VNM KH:KHM LU:LUX BE:BEL GE:GEO MK:MKD AL:ALB XK:KOS TR:TUR LA:LAO DK:DNK LY:LBY TN:TUN RO:ROU
HU:HUN SK:SVK PL:POL IE:IRL GB:GBR GR:GRC ZM:ZMB SL:SLE GN:GIN LR:LBR CF:CAF SD:SDN DJ:DJI ER:ERI AT:AUT IQ:IRQ IT:ITA
CH:CHE IR:IRN NL:NLD LI:LIE CI:CIV RS:SRB ML:MLI NG:NGA BJ:BEN AO:AGO HR:HRV SI:SVN BW:BWA ZW:ZWE PK:PAK BG:BGR TH:THA
TD:TCD SV:SLV GT:GTM TL:TLS DZ:DZA MZ:MOZ SZ:SWZ BI:BDI RW:RWA MM:MMR BD:BGD AD:AND AF:AFG ME:MNE BA:BIH UG:UGA CU:CUB
HN:HND EC:ECU CO:COL PY:PRY PT:PRT JO:JOR NP:NPL LS:LSO CM:CMR GA:GAB NE:NER BF:BFA TG:TGO GH:GHA GW:GNB US:USA CA:CAN
MX:MEX BZ:BLZ PA:PAN VE:VEN PG:PNG EG:EGY YE:YEM MR:MRT GQ:GNQ AQ:ATA AU:AUS GL:GRL FJ:FJI NZ:NZL NC:NCL MG:MDG PH:PHL
LK:LKA BS:BHS TW:TWN JP:JPN IS:ISL PN:PCN PF:PYF SC:SYC KI:KIR MH:MHL PR:PRI JM:JAM BM:BMU SH:SHN MU:MUS KM:COM ST:STP
CV:CPV MT:MLT IM:IMN FO:FRO CK:COK TO:TON WF:WLF WS:WSM SB:SLB TV:TUV MV:MDV NR:NRU FM:FSM FK:FLK VU:VUT NU:NIU PW:PLW
ES:ESP
""".split())

props = {f["properties"]["id"]: f["properties"] for f in json.load(open(index))["features"]}
mb = {k: v[0] for k, v in json.load(open(sizes)).items()}
names = [json.load(open(f"{cldr}/{l}.json"))["main"][l]["localeDisplayNames"]["territories"]
         for l in ("kk", "ru", "en")]


def named(codes):
    return tuple(", ".join(n[c] for c in codes) for n in names)


def outline(key):
    rings, cur = [], None
    for line in open(f"{polys}/{key.replace('/', '_')}.poly").read().split("\n")[1:]:
        t = line.split()
        if not t:
            continue
        if cur is None:
            if t[0] == "END":
                break
            cur = (t[0].startswith("!"), [])
        elif t[0] == "END":
            rings.append(cur)
            cur = None
        else:
            p = tuple(round(float(v) * 1e7) for v in t)
            assert len(p) == 2 and abs(p[0]) <= 1_800_000_000 and abs(p[1]) <= 900_000_000
            cur[1].append(p)
    return rings


def clipped(rings, box):
    """Sutherland and Hodgman; rings of several pieces keep edges along the
    line, which do not matter to a test of points."""
    far = [box[0] - OVER, box[1] - OVER, box[2] + OVER, box[3] + OVER]
    out = []
    for hole, ring in rings:
        turn = 3_600_000_000 if box[2] > 180 and max(p[0] for p in ring) < 0 else 0
        ring = [(x + turn, y) for x, y in ring]
        for side, limit in enumerate(far):
            limit, axis, sign = round(limit * 1e7), side % 2, 1 if side < 2 else -1
            within = lambda p: (p[axis] - limit) * sign >= 0
            new = []
            for a, b in zip(ring[-1:] + ring[:-1], ring):
                if within(a) != within(b):
                    t = (limit - a[axis]) / (b[axis] - a[axis])
                    p = [round(a[k] + t * (b[k] - a[k])) for k in (0, 1)]
                    p[axis] = limit
                    new.append(tuple(p))
                if within(b):
                    new.append(b)
            ring = new
            if not ring:
                break
        if len(ring) >= 3:
            out.append((hole, [(x - turn, y) for x, y in ring]))
    assert out
    return out


rows, divided = [], []
whole = {part: key for key, parts in PARTS.items() for part in parts}
for key in list(mb) + list(MORE) + list(whole):
    if key in REPEATS:
        continue
    p = props[key]
    if key in whole:
        p["iso3166-1:alpha2"] = props[whole[key]]["iso3166-1:alpha2"]
    url = p["urls"]["pbf"].removeprefix("https://download.geofabrik.de/")
    path = url.removesuffix("-latest.osm.pbf")
    head, _, last = path.rpartition("/")
    if head.split("/")[-1] == last:
        path = head  # as Region::latest_url() writes it
    codes = [MORE[key]] if key in MORE else CODES.get(key) or p["iso3166-1:alpha2"]
    name = KEEP.get(key) or named([NAMES[key]] if key in NAMES else codes)
    if key in whole:
        side = SIDES[key.removeprefix("us-")]
        name = tuple(f"{n} ({s})" for n, s in zip(name, side))
    a3 = A3.get(codes[0]) if len(codes) == 1 and key not in whole and key not in ("canary-islands", "ile-de-clipperton") else None
    size = PARTS[whole[key]][key] if key in whole else MORE_MB.get(key) or mb[key]
    top = path.split("/")[0]
    if key in CUTS:
        for part, (box, size_there) in CUTS[key].items():
            shown = tuple(f"{n[:-1]}, {s})" if n.endswith(")") else f"{n} ({s})" for n, s in zip(name, SIDES[part]))
            rows.append((f"{key}-{part}", None, top, codes + INSIDE.get(key, []), None, shown, size_there, key, box))
    (divided if key in PARTS or key in CUTS else rows).append((key.split("/")[-1], path, top, codes + INSIDE.get(key, []), a3, name, size, key))
rows.append(("caribbean", "central-america", "central-america", CARIBBEAN, None,
             named([NAMES["caribbean"]]), 798.06, "central-america"))


def shapes():
    """Boxes of the parts of every country, by ADM0_A3."""
    with zipfile.ZipFile(countries) as z:
        shp, dbf = (z.read(f"ne_10m_admin_0_countries.{e}") for e in ("shp", "dbf"))
    n, head, size = struct.unpack("<IHH", dbf[4:12])
    at, field = 1, None
    for i in range(32, head - 1, 32):
        if dbf[i:i + 11].rstrip(b"\0") == b"ADM0_A3":
            field = (at, dbf[i + 16])
        at += dbf[i + 16]
    out, p = {}, 100
    for k in range(n):
        length = struct.unpack(">I", shp[p + 4:p + 8])[0] * 2
        rec = shp[p + 8:p + 8 + length]
        p += 8 + length
        start = head + k * size + field[0]
        key = dbf[start:start + field[1]].decode().strip()
        count, total = struct.unpack("<II", rec[36:44])
        parts = struct.unpack(f"<{count}I", rec[44:44 + 4 * count]) + (total,)
        points = struct.unpack(f"<{2 * total}d", rec[44 + 4 * count:44 + 4 * count + 16 * total])
        for a, b in zip(parts, parts[1:]):
            x, y = points[2 * a:2 * b:2], points[2 * a + 1:2 * b:2]
            out.setdefault(key, []).append([min(x), min(y), max(x), max(y)])
    return out


def inside(rings, p):
    """Even-odd over all rings: holes count too."""
    odd = False
    for _, ring in rings:
        for a, b in zip(ring[-1:] + ring[:-1], ring):
            if (a[1] > p[1]) != (b[1] > p[1]):
                odd ^= p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    return odd


known = [clipped(outline(r[7]), r[8]) if len(r) > 8 else outline(r[7]) for r in rows]
parts = shapes()
own = {}
for rid, code, a3, wanted, top in ISLANDS:
    boxes = []
    for b in filter(wanted, parts[a3]):
        centre = [(b[0] + b[2]) / 2 * 1e7, (b[1] + b[3]) / 2 * 1e7]
        if any(inside(o, centre) for o in known):
            continue
        dx = AROUND / math.cos(math.radians(max(abs(b[1]), abs(b[3]))))
        new = [b[0] - dx, b[1] - AROUND, b[2] + dx, b[3] + AROUND]
        meets = lambda o: o[0] <= new[2] and new[0] <= o[2] and o[1] <= new[3] and new[1] <= o[3]
        while hit := [o for o in boxes if meets(o)]:
            boxes = [o for o in boxes if o not in hit]
            new = [f(o[i] for o in hit + [new]) for i, f in enumerate((min, min, max, max))]
        boxes.append(new)
    corners = lambda b: [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])]
    own[rid] = [(False, [tuple(round(v * 1e7) for v in c) for c in corners(b)]) for b in sorted(boxes)]
    rows.append((rid, None, top, [code], a3 if a3 not in ("NOR", "UMI") else None, named([code]), 1, rid))
rows.sort()
assert len({r[0] for r in rows}) == len(rows)

out = [f"""//! The regions that make up the world. Written by `data/regions.py`, do not edit.
//!
//! Extracts and codes: the index of the Geofabrik server, {DATE}. Names: CLDR 47
//! (Unicode License v3). Codes of outlines: Natural Earth 5.1.1.

use super::{{Origin, Region}};

#[rustfmt::skip]
pub(super) const COUNTRIES: &[Region] = &["""]
q = lambda s: json.dumps(s, ensure_ascii=False)
def line(row):
    rid, path, top, codes, a3, name, size = row[:7]
    origin = f"Origin::Geofabrik({q(path)})" if path else "Origin::Cut"
    return (
        f"    Region {{ id: {q(rid)}, names: [{', '.join(map(q, name))}], "
        f"origin: {origin}, country: {f'Some({q(a3)})' if a3 else 'None'}, "
        f"iso: &[{', '.join(map(q, codes))}], continent: {q(top)}, kilobytes: {round(max(size, 0.01) * 1000)} }},")


out += map(line, rows)
out.append("""];

/// Countries that stand above as several regions.
#[rustfmt::skip]
pub(super) const DIVIDED: &[Region] = &[""")
out += map(line, divided)
out.append("];\n")
open(sys.path[0] + "/../src/regions.rs", "w").write("\n".join(out))


def varint(v):
    b = bytearray()
    while v >= 128:
        b.append(v & 127 | 128)
        v >>= 7
    b.append(v)
    return bytes(b)


zig = lambda v: varint(v << 1 if v >= 0 else (-v << 1) - 1)
blob = bytearray(varint(len(rows)))
for r in rows:
    body = bytearray()
    rings = own.get(r[0]) or outline(r[7])
    if len(r) > 8:
        rings = clipped(rings, r[8])
    body += varint(len(rings))
    for hole, ring in rings:
        body += varint(int(hole)) + varint(len(ring))
        last = (0, 0)
        for p in ring:
            body += zig(p[0] - last[0]) + zig(p[1] - last[1])
            last = p
    blob += varint(len(r[0])) + r[0].encode() + varint(len(body)) + body
open(sys.path[0] + "/outlines.bin", "wb").write(zlib.compress(bytes(blob), 9))
print(len(rows), "regions,", round(sum(r[6] for r in rows) / 1000, 2), "GB")
