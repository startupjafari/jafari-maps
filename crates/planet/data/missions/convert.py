"""One-off: the public shapefiles of missions to the small tables beside this
file. Run by hand when LROC publishes a new list, then look at the difference:

    python3 -I convert.py <sources of the Moon> <this directory>

Only the standard library. Projections are those of the .PRJ files, on the
sphere of 1737.4 km: equidistant cylindrical (Apollo 11, 12, 14) and transverse
Mercator (Apollo 17).
"""
import json, math, struct, sys, zipfile
from pathlib import Path

R = 1737400.0
sources, out = Path(sys.argv[1]), Path(sys.argv[2])


def dbf(b):
    n, head, size = struct.unpack("<IHH", b[4:12])
    fields, at, rows = [], 32, []
    while b[at] != 13:
        fields.append((b[at:at + 11].split(b"\0")[0].decode(), b[at + 16]))
        at += 32
    for i in range(n):
        p, row = head + i * size + 1, {}
        for name, length in fields:
            row[name] = b[p:p + length].decode("utf8").strip()
            p += length
        rows.append(row)
    return rows


def lines(b):
    at, found = 100, []
    while at < len(b):
        size = struct.unpack(">i", b[at + 4:at + 8])[0] * 2
        c = b[at + 8:at + 8 + size]
        parts, points = struct.unpack("<2i", c[36:44])
        ends = [*struct.unpack(f"<{parts}i", c[44:44 + 4 * parts]), points]
        xy = [struct.unpack("<2d", c[44 + 4 * parts + 16 * k:][:16]) for k in range(points)]
        found += [xy[ends[k]:ends[k + 1]] for k in range(parts)]
        at += 8 + size
    return found


def cylinder(parallel):
    def back(x, y):
        lon = 180 + math.degrees(x / (R * math.cos(math.radians(parallel))))
        return (lon + 180) % 360 - 180, math.degrees(y / R)
    return back


def mercator(x, y, middle=30.7):
    a, d = (x - 500000.0) / R, y / R
    return (middle + math.degrees(math.atan2(math.sinh(a), math.cos(d))),
            math.degrees(math.asin(math.sin(d) / math.cosh(a))))


def joined(parts, near=0.02):
    """Pieces that go on where the last one ended become one line."""
    whole = []
    for p in parts:
        if whole and math.dist(whole[-1][-1], p[0]) < near:
            whole[-1] += p[1:]
        else:
            whole.append(list(p))
    return whole


def thin(line, step):
    """Without points that lie on the way within `step` metres."""
    if len(line) < 3:
        return line
    (ax, ay), (bx, by) = line[0], line[-1]
    n = math.hypot(bx - ax, by - ay)
    far = [abs((bx - ax) * (ay - y) - (ax - x) * (by - ay)) / n if n else math.hypot(x - ax, y - ay)
           for x, y in line[1:-1]]
    most = max(far)
    if most <= step:
        return [line[0], line[-1]]
    i = far.index(most) + 1
    return thin(line[:i + 1], step)[:-1] + thin(line[i:], step)


def file(archive, end):
    with zipfile.ZipFile(archive) as z:
        return z.read(next(n for n in z.namelist() if n.upper().endswith(end)))


vectors = sources / "lroc-vectors"
columns = ["OBJECT_ID", "MISSION", "SHORT_NAME", "LONGITUDE", "LATITUDE", "RADIUS", "UNCERTAIN", "COORD_SRC", "REFERENCES"]
with open(out / "lroc.tsv", "w") as f:
    f.write("# Anthropogenic features on the Moon, LROC, PDS LROLRC_2001/EXTRAS/SHAPEFILE, edition of 2026-08-14.\n")
    f.write("# Wagner et al. (2017), Icarus 283, 92-103, doi:10.1016/j.icarus.2016.05.011. Public domain.\n")
    f.write("# id\tmission\tname\tlon\tlat\tradius m\t± m\tcoordinates by\treferences\n")
    for row in dbf(file(vectors / "ANTHROPOGENIC_OBJECTS_180.ZIP", ".DBF")):
        number = lambda v, d: f"{float(v):.{d}f}".rstrip("0").rstrip(".")
        cells = [row[c] for c in columns]
        cells[3:7] = [number(cells[3], 7), number(cells[4], 7), number(cells[5], 1), number(cells[6], 1)]
        f.write("\t".join(cells) + "\n")

tracks = {}
for name, parallel in [("11-1", 1), ("12-1", -3), ("12-2", -3), ("14-1", -3), ("14-2", -3)]:
    parts = joined(lines(file(vectors / f"APOLLO_{name}_CDR_PATHS.ZIP", ".SHP")))
    tracks[f"apollo-{name}"] = [[cylinder(parallel)(*p) for p in thin(l, 0.2)] for l in parts]
parts = lines((sources / "usgs-apollo17-haase/APOLLO17_TRAVERSE_2018.SHP").read_bytes())
tracks["apollo-17"] = [[mercator(*p) for p in thin(l, 0.5)] for l in parts]
with open(out / "tracks.json", "w") as f:
    rounded = {k: [[[round(x, 6), round(y, 6)] for x, y in l] for l in v] for k, v in tracks.items()}
    f.write("{\n" + ",\n".join(f'"{k}": {json.dumps(v, separators=(",", ":"))}' for k, v in rounded.items()) + "\n}\n")
