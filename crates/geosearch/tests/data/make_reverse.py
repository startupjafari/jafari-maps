#!/usr/bin/env python3
"""A brute-force answer for reverse search: python3 -I make_reverse.py LINES.tsv > reverse.tsv

Random points in cities, villages and open country, each with the distance and
id of the nearest named road, the nearest middle of a house and the nearest
settlement label, found without the index. LINES.tsv is printed by
`dump_features FEATURES lines`.
"""
import collections
import math
import random
import sys

METRES = 111195.0  # in a degree
CELL = 0.02
CITIES = [(43.2389, 76.8897), (51.1605, 71.4704), (42.3417, 69.5901), (49.8047, 73.1094), (51.2333, 51.3667),
          (52.2873, 76.9674)]
ROAD = set("""motorway trunk primary secondary tertiary unclassified residential_road living_street service track
    pedestrian footway cycleway path steps motorway_link trunk_link primary_link secondary_link tertiary_link
    road_construction ferry""".split())
random.seed(7)

rows = []
for line in open(sys.argv[1], encoding="utf-8"):
    p = line.rstrip("\n").split("\t")
    a = dict(x.split("=", 1) for x in p[4:] if "=" in x)
    place = p[1] in ("city", "town", "village", "hamlet")
    house = p[1] in ("building", "house_number") and "addr:housenumber" in a and ("addr:street" in a or "addr:place" in a)
    road = p[1] in ROAD and any(a.get(k) for k in ("name", "name:ru", "name:kk", "name:en"))
    if place or house or road:
        rows.append((p[0], p[1], float(p[3]), float(p[2]), "place" if place else "house" if house else "street",
                     a.get("line", "") if road else ""))

points = []
for _ in range(150):
    lat, lon = random.choice(CITIES)
    points.append(("city", lat + random.gauss(0, 0.025), lon + random.gauss(0, 0.035)))
villages = [r for r in rows if r[1] == "village"]
for _ in range(150):
    v = random.choice(villages)
    points.append(("village", v[2] + random.uniform(-0.006, 0.006), v[3] + random.uniform(-0.008, 0.008)))
for _ in range(150):
    points.append(("steppe", random.uniform(43.5, 53), random.uniform(52, 82)))

near = collections.defaultdict(list)
for i, (_, lat, lon) in enumerate(points):
    for x in (-1, 0, 1):
        for y in (-1, 0, 1):
            near[int(lat // CELL) + x, int(lon // CELL) + y].append(i)


def offset(i, lat, lon):
    _, y, x = points[i]
    return (lat - y) * METRES, (lon - x) * METRES * math.cos(math.radians(y))


def to_segment(a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    length = dx * dx + dy * dy
    t = max(0, min(1, -(a[0] * dx + a[1] * dy) / length)) if length else 0
    return math.hypot(a[0] + t * dx, a[1] + t * dy)


best = [{} for _ in points]


def offer(i, kind, distance, name):
    if distance < best[i].get(kind, (1e9,))[0]:
        best[i][kind] = distance, name


for name, _, lat, lon, kind, line in rows:
    if kind == "place":
        for i in range(len(points)):
            if abs(points[i][1] - lat) < 1:
                offer(i, kind, math.hypot(*offset(i, lat, lon)), name)
    elif kind == "house":
        for i in near.get((int(lat // CELL), int(lon // CELL)), ()):
            offer(i, kind, math.hypot(*offset(i, lat, lon)), name)
    else:
        line = [tuple(int(v) / 1e7 for v in c.split(",")) for c in line.split()]
        # Long segments of highways pass by without a vertex near.
        cells = set()
        for (x0, y0), (x1, y1) in zip(line, line[1:]):
            n = int(max(abs(x1 - x0), abs(y1 - y0)) / CELL * 2) + 1
            cells |= {(int((y0 + (y1 - y0) * t / n) // CELL), int((x0 + (x1 - x0) * t / n) // CELL)) for t in range(n + 1)}
        for i in {i for c in cells for i in near.get(c, ())}:
            at = [offset(i, y, x) for x, y in line]
            offer(i, kind, min(map(to_segment, at, at[1:]), default=1e9), name)

print("# group\tlatitude\tlongitude\tstreet metres\tid\thouse metres\tid\tsettlement metres\tid")
for (group, lat, lon), b in zip(points, best):
    cells = [f"{b[k][0]:.1f}\t{b[k][1]}" if k in b else "-\t-" for k in ("street", "house", "place")]
    print(group, f"{lat:.6f}", f"{lon:.6f}", *cells, sep="\t")
