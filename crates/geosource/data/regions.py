#!/usr/bin/env python3
"""Writes ../src/regions.rs and outlines.bin: the regions that make up the world.

Usage: python3 regions.py <index.json> <sizes.json> <directory of .poly> <directory of CLDR>

  index.json   https://download.geofabrik.de/index-v1-nogeom.json
  sizes.json   {id: [megabytes, ...]} from HEAD requests
  .poly        the outline next to every extract, `/` in ids written as `_`
  CLDR         main/{kk,ru,en}/territories.json of cldr-localenames-full 47.0.0
               as kk.json, ru.json, en.json (Unicode License v3)

Only the standard library. Run again when Geofabrik adds or splits extracts.
"""
import json
import struct
import sys
import zlib

index, sizes, polys, cldr = sys.argv[1:5]
DATE = sys.argv[5] if len(sys.argv) > 5 else "2026-12-24"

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
# Too large to build at once: made of parts. Megabytes from the page
# https://download.geofabrik.de/north-america/us/index.html, 2026-12-24.
PARTS = {
    "us": {"us-midwest": 2577, "us-northeast": 1825, "us-pacific": 173, "us-south": 4188, "us-west": 3436},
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
        # No open source has these in Kazakh and Russian.
        name = tuple(f"{n} ({p['name'].removeprefix('US ')})" for n in name)
    a3 = A3.get(codes[0]) if len(codes) == 1 and key not in whole and key not in ("canary-islands", "ile-de-clipperton") else None
    size = PARTS[whole[key]][key] if key in whole else MORE_MB.get(key) or mb[key]
    top = path.split("/")[0]
    (divided if key in PARTS else rows).append((key.split("/")[-1], path, top, codes + INSIDE.get(key, []), a3, name, size, key))
rows.append(("caribbean", "central-america", "central-america", CARIBBEAN, None,
             named([NAMES["caribbean"]]), 798.06, "central-america"))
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
    rid, path, top, codes, a3, name, size, _ = row
    return (
        f"    Region {{ id: {q(rid)}, names: [{', '.join(map(q, name))}], "
        f"origin: Origin::Geofabrik({q(path)}), country: {f'Some({q(a3)})' if a3 else 'None'}, "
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
    rings = outline(r[7])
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
