#!/usr/bin/env python3
"""A blind set: python3 -I make_random.py FEATURES.tsv > queries_random.tsv

Objects are drawn at random (fixed seed) from the listing that the example
`dump_features` prints, so nobody chose them. Expected: every object with the
same name (or street and number) in the same city.
"""
import math
import random
import sys
from collections import defaultdict

CITY = {
    "Алматы": (43.2389, 76.8897, 20), "Астана": (51.1605, 71.4704, 18), "Шымкент": (42.3417, 69.5901, 16),
    "Караганда": (49.8047, 73.1094, 14), "Актобе": (50.2839, 57.1670, 12), "Тараз": (42.9000, 71.3667, 10),
    "Павлодар": (52.2873, 76.9674, 10), "Усть-Каменогорск": (49.9481, 82.6279, 12), "Семей": (50.4111, 80.2275, 11),
    "Костанай": (53.2144, 63.6246, 10), "Уральск": (51.2333, 51.3667, 10), "Петропавловск": (54.8753, 69.1628, 9),
}
ROAD = {"trunk", "primary", "secondary", "tertiary", "unclassified", "residential_road", "living_street", "pedestrian"}
NOT_POI = ROAD | set("""motorway service track footway cycleway path steps motorway_link trunk_link primary_link
    secondary_link tertiary_link road_construction building house_number railway railway_yard subway tram light_rail
    river stream canal ditch village hamlet neighbourhood locality town city region district country suburb peak
    mountain_pass country_border region_border district_border residential industrial forest farmland bus_stop""".split())
NAMES = ("name", "name:ru", "name:kk", "name:en")
random.seed(20261222)


def city_of(p):
    for n, (lat, lon, r) in CITY.items():
        if abs(p[0] - lat) < 0.4 and math.hypot(p[0] - lat, (p[1] - lon) * math.cos(math.radians(lat))) * 111.2 <= r:
            return n


def typo(s):
    words = s.split()
    i = max(range(len(words)), key=lambda i: len(words[i]))
    w = words[i]
    j = random.randrange(1, len(w) - 1)
    k = random.randrange(3)
    letter = random.choice("аеиоунтсрлк")
    words[i] = [w[:j] + w[j + 1:], w[:j] + letter + w[j + 1:], w[:j] + w[j + 1] + w[j] + w[j + 2:]][k]
    return " ".join(words)


houses, pois, streets, towns = (defaultdict(set) for _ in range(4))
names_of = {}
for line in open(sys.argv[1], encoding="utf-8"):
    p = line.rstrip("\n").split("\t")
    a = dict(x.split("=", 1) for x in p[4:] if "=" in x)
    names = {a[k].strip() for k in NAMES if a.get(k, "").strip()}
    if p[1] in ("village", "town", "hamlet"):
        for n in names:
            towns[n.lower()].add(p[0])
    c = city_of((float(p[3]), float(p[2])))
    if not c:
        continue
    if p[1] in ("building", "house_number") and "addr:street" in a and "addr:housenumber" in a:
        houses[c, a["addr:street"], a["addr:housenumber"]].add(p[0])
    if p[1] in ROAD:
        for n in names:
            streets[c, n].add(p[0])
        names_of[c, p[0]] = names
    elif p[1] not in NOT_POI:
        for n in names:
            pois[c, n].add(p[0])


def pick(table, n, ok=lambda k: True):
    return random.sample(sorted(k for k in table if ok(k)), n)


def whole(c, s):
    """Pieces of one street carry different sets of names: take all pieces
    that share any name with a piece called so."""
    return set().union(*(streets[c, n] for i in streets[c, s] for n in names_of[c, i]))


def row(group, q, ids):
    print(group, " ".join(q.split()), "ru", "", ",".join(sorted(ids)), sep="\t")


print("# group\tquery\tlanguage\tlatitude,longitude\texpected ids")
for c, s, n in pick(houses, 150):
    row("address", random.choice([f"{s} {n} {c}", f"{c}, {s}, {n}", f"{s}, {n}, {c}"]).lower(), houses[c, s, n])
for c, s in pick(streets, 100, lambda k: len(k[1]) >= 5):
    row("street", random.choice([f"{s} {c}", f"{c} {s}"]), whole(c, s))
for c, n in pick(pois, 150, lambda k: 4 <= len(k[1]) <= 40):
    row("organisation", random.choice([f"{n} {c}", f"{c} {n}"]).lower(), pois[c, n])
for n in pick(towns, 80, lambda k: len(k) >= 4):
    row("settlement", n, towns[n])
for c, s in pick(streets, 60, lambda k: max(map(len, k[1].split())) >= 6):
    row("street typo", f"{typo(s)} {c}", whole(c, s))
for n in pick(towns, 40, lambda k: max(map(len, k.split())) >= 6):
    row("settl. typo", typo(n), towns[n])
