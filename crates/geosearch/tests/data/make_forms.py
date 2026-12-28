#!/usr/bin/env python3
"""How people write: python3 -I make_forms.py LINES.tsv SEED > queries_forms.tsv

Objects are drawn at random from the listing of `dump_features FEATURES lines`
and written with abbreviations, mistakes, other alphabets and keyboards. The
search has no part in it. Two seeds make two sets: `queries_forms.tsv` (1) is
for work on the search, `queries_forms_check.tsv` (2) only for the final count.
"""
import collections
import math
import random
import re
import sys

CITY = {
    "Алматы": (43.2389, 76.8897, 20), "Астана": (51.1605, 71.4704, 18), "Шымкент": (42.3417, 69.5901, 16),
    "Караганда": (49.8047, 73.1094, 14), "Актобе": (50.2839, 57.1670, 12), "Тараз": (42.9000, 71.3667, 10),
    "Павлодар": (52.2873, 76.9674, 10), "Усть-Каменогорск": (49.9481, 82.6279, 12), "Семей": (50.4111, 80.2275, 11),
    "Костанай": (53.2144, 63.6246, 10), "Уральск": (51.2333, 51.3667, 10), "Петропавловск": (54.8753, 69.1628, 9),
}
EN = {"Алматы": "Almaty", "Астана": "Astana", "Шымкент": "Shymkent", "Караганда": "Karaganda", "Актобе": "Aktobe",
      "Тараз": "Taraz", "Павлодар": "Pavlodar", "Усть-Каменогорск": "Oskemen", "Семей": "Semey",
      "Костанай": "Kostanay", "Уральск": "Oral", "Петропавловск": "Petropavl"}
KK = {"Алматы": "Алматы", "Астана": "Астана", "Шымкент": "Шымкент", "Караганда": "Қарағанды", "Актобе": "Ақтөбе",
      "Тараз": "Тараз", "Павлодар": "Павлодар", "Усть-Каменогорск": "Өскемен", "Семей": "Семей",
      "Костанай": "Қостанай", "Уральск": "Орал", "Петропавловск": "Петропавл"}
ROAD = {"trunk", "primary", "secondary", "tertiary", "unclassified", "residential_road", "living_street", "pedestrian"}
PLACES = ("city", "town", "village", "hamlet")
OWN = ("name", "name:ru", "name:kk", "name:en")
TYPES = {
    "улица": ["ул.", "ул", "улица", "у."], "проспект": ["пр.", "пр-т", "просп.", "проспект"],
    "переулок": ["пер.", "пер", "переулок"], "микрорайон": ["мкр", "мкр.", "м-н", "микрорайон"],
    "көшесі": ["көш.", "к-сі", "көшесі", "көш"], "даңғылы": ["даңғ.", "даңғылы", "д-лы"],
}
random.seed(int(sys.argv[2]))
choice = random.choice


def km(a, b):
    return math.hypot(a[0] - b[0], (a[1] - b[1]) * math.cos(math.radians(a[0]))) * 111.2


def city_of(p):
    for n, (lat, lon, r) in CITY.items():
        if abs(p[0] - lat) < 0.4 and km((lat, lon), p) <= r:
            return n


def cased(s, table):
    return "".join(table.get(c, table.get(c.lower(), c).capitalize() if c.lower() in table else c) for c in s)


EN_LETTERS = dict(zip("абвгдежзийклмнопрстуфхцчшщъыьэюя",
                      "a b v g d e zh z i y k l m n o p r s t u f kh ts ch sh shch _ y _ e yu ya".split()))
KK_LATIN = EN_LETTERS | dict(zip("әғіқңөұүһжйуыхшщчцэюя",
                                 "ä ğ i q ñ ö ū ü h j i u y h ş şş ch ts e iu ia".split()))
KK_PLAIN = KK_LATIN | dict(zip("әғіқңөұүшщ", "a g i q n o u u sh sh".split()))
KK_OLD = KK_PLAIN | dict(zip("қжхй", "k zh kh y".split()))
latin = lambda s, t: cased(s, t).replace("_", "")
# The Kazakh keyboard: its letters are on the digit row.
KEYS = dict(zip("ёйцукенгшщзхъфывапролджэячсмитьбю", "`qwertyuiop[]asdfghjkl;'zxcvbnm,."))
DIGITS = dict(zip("әіңғүұқөһ", "234589" "0-="))


def mistake(w):
    """One of four usual mistakes inside a word."""
    j = random.randrange(1, len(w) - 1)
    letter = choice("аеиоунтсрлк" if re.search("[а-я]", w.lower()) else "aeiountsrlk")
    return choice([
        w[:j] + w[j + 1:], w[:j] + letter + w[j + 1:], w[:j] + w[j + 1] + w[j] + w[j + 2:], w[:j] + letter + w[j:],
    ])


def wrong(s):
    words = s.split()
    i = max(range(len(words)), key=lambda i: len(words[i]))
    for _ in range(20):
        w = mistake(words[i])
        if w != words[i]:
            break
    return " ".join(words[:i] + [w] + words[i + 1:])


def rename(s):
    """The street with another form of its type, sometimes on the other side."""
    words = s.split()
    for i, w in enumerate(words):
        if w.lower() in TYPES:
            t = choice(TYPES[w.lower()])
            rest = " ".join(words[:i] + words[i + 1:])
            return choice([f"{t} {rest}", f"{rest} {t}", rest]) if w.lower() in ("улица", "проспект") else f"{rest} {t}"
    return s


houses, streets, pois, towns, post = (collections.defaultdict(set) for _ in range(5))
names_of, kk_of, other, nodes, ends = {}, {}, [], collections.defaultdict(set), []
spots = collections.defaultdict(list)
for line in open(sys.argv[1], encoding="utf-8"):
    p = line.rstrip("\n").split("\t")
    a = dict(x.split("=", 1) for x in p[4:] if "=" in x)
    at = float(p[3]), float(p[2])
    names = {a[k].strip() for k in OWN if a.get(k, "").strip()}
    if p[1] in PLACES:
        for n in names:
            towns[n.lower()].add(p[0])
        if a.get("name:kk"):
            kk_of[p[0]] = a["name:kk"]
    foreign = [(k[5:], v) for k, v in a.items() if re.fullmatch("name:[a-z]{2}", k) and k not in OWN]
    if p[1] in PLACES + ("river", "lake", "train_station", "peak", "region", "museum"):
        other += [(p[0], p[1], names, l, v) for l, v in foreign if v not in names]
    if re.fullmatch(r"\d{6}|[A-Z]\d\d[A-Z]\d[A-Z]\d", a.get("addr:postcode", "")):
        spots[a["addr:postcode"]].append(at)
    c = city_of(at)
    if not c:
        continue
    if p[1] in ("building", "house_number") and "addr:street" in a and "addr:housenumber" in a:
        houses[c, a["addr:street"], a["addr:housenumber"]].add(p[0])
    if p[1] in ROAD and names:
        for n in names:
            streets[c, n].add(p[0])
        names_of[c, p[0]] = names
        if a.get("name:kk") and a.get("name:ru"):
            kk_of[c, a["name:ru"]] = a["name:kk"]
        for v in a.get("line", "").split():
            nodes[c, v].add((p[0], a.get("name:ru") or a.get("name") or min(names)))


def pick(table, n, ok=lambda k: True):
    return random.sample(sorted(k for k in table if ok(k)), n)


def spellings(c, s):
    """All names of one street: its pieces and houses carry different ones."""
    known = {s}
    for _ in range(3):
        known |= {n for s in known for i in streets.get((c, s), ()) for n in names_of[c, i]}
    return known


def whole(c, s):
    return set().union(*(streets.get((c, n), set()) for n in spellings(c, s)))


def house(c, s, n):
    return set().union(*(houses.get((c, x, n), set()) for x in spellings(c, s)))


def same_town(n):
    """Every settlement that shares a name with one called so."""
    return {i for t, ids in towns.items() if ids & towns[n] for i in ids} if n in towns else set()


def row(group, q, ids, lang="ru", near=""):
    print(group, " ".join(q.split()), lang, near, ids if isinstance(ids, str) else ",".join(sorted(ids)), sep="\t")


def words(s):
    return [w for w in re.findall(r"\w+", s.lower()) if w not in TYPES]


longest = lambda s: max(map(len, words(s)), default=0)
cyrillic = lambda s: re.fullmatch(r"[а-яёәғқңөұүһі0-9 .-]+", s.lower()) is not None
near = lambda c: "%s,%s" % CITY[c][:2]

print("# group\tquery\tlanguage\tlatitude,longitude\texpected ids or places")
# Addresses with abbreviations, flats and countries, in several orders.
simple = lambda k: re.fullmatch(r"\d+([/-]\d+|[а-я])?", k[2]) and cyrillic(k[1]) and len(k[1]) > 4
for c, s, n in pick(houses, 80, simple):
    t, flat = rename(s), random.randrange(1, 90)
    row("address ru", choice([
        f"{t} {n} {c}", f"г. {c}, {t}, д. {n}", f"г.{c} {t} д.{n} кв.{flat}", f"{c} {t} дом {n}, кв {flat}",
        f"Казахстан, {c}, {t}, {n}", f"{t}, {n}, офис {flat}, {c}", f"РК, г {c}, {t} {n}", f"{n} {t} {c}",
        f"{c}, {t} {n}, {flat} подъезд"]), house(c, s, n))
for c, s, n in pick(houses, 60, lambda k: simple(k) and (k[0], k[1]) in kk_of):
    t = rename(kk_of[c, s])
    row("address kk", choice([
        f"{KK[c]} қ., {t}, {n}", f"{t} {n}, {KK[c]}", f"{KK[c]} қаласы, {t}, {n}-үй", f"{KK[c]}, {t} {n} үй, 5 пәтер",
        f"Қазақстан, {KK[c]}, {t} {n}"]), house(c, s, n), "kk")
for c, s, n in pick(houses, 60, lambda k: simple(k) and k[1].split()[0] in ("улица", "проспект") and k[2].isdigit()):
    kind, rest = s.split(maxsplit=1)
    t = latin(rest, EN_LETTERS)
    st = choice(["street", "st", "St."]) if kind == "улица" else choice(["ave", "avenue", "Ave."])
    row("address en", choice([
        f"{n} {t} {st}, {EN[c]}", f"{t} {st} {n}, {EN[c]}", f"{EN[c]}, {t} {n}", f"{n} {t} {st} {EN[c]} Kazakhstan",
        f"{t} {st} {n} apt 12 {EN[c]}"]), house(c, s, n), "en")
# The Kazakh Latin alphabets and the keyboard.
named = [i for i in sorted(kk_of, key=str) if isinstance(i, str) and cyrillic(kk_of[i])]
for i in random.sample(named, 50):
    n = kk_of[i]
    row("kk latin", latin(n, choice([KK_LATIN, KK_PLAIN, KK_OLD])), same_town(n.lower()), "kk")
for c, s in random.sample(sorted(k for k in kk_of if isinstance(k, tuple) and cyrillic(kk_of[k])), 50):
    row("kk latin", latin(f"{kk_of[c, s]} {KK[c]}", choice([KK_LATIN, KK_PLAIN, KK_OLD])), whole(c, s), "kk")
special = [i for i in named if set(kk_of[i].lower()) & set(DIGITS)]
for i in random.sample(special, 50):
    n = kk_of[i].lower()
    q = "".join(DIGITS.get(ch, ch) for ch in n)
    row("kk keys", choice([q, "".join(KEYS.get(ch, ch) for ch in q)]), same_town(n), "kk")
# Mistakes in short and long words.
for n in pick(towns, 50, lambda k: k.isalpha() and 4 <= len(k) <= 5):
    row("typo short", wrong(n), same_town(n))
for n in pick(towns, 70, lambda k: longest(k) >= 7):
    row("typo long", wrong(n), same_town(n))
for c, s in pick(streets, 70, lambda k: longest(k[1]) >= 7 and cyrillic(k[1])):
    row("typo long", f"{wrong(' '.join(words(s)))} {c}", whole(c, s))
for c, s, n in pick(houses, 50, lambda k: simple(k) and longest(k[1]) >= 5):
    row("typo address", choice([f"{wrong(' '.join(words(s)))} {n} {c}", f"{' '.join(words(s))} {n} {wrong(c)}"]),
        house(c, s, n))
# Unfinished words, seen from the city.
for c, s in pick(streets, 70, lambda k: longest(k[1]) >= 6 and cyrillic(k[1]) and len(streets[k]) > 2):
    w = " ".join(words(s))
    row("unfinished", w[:max(4, len(w) * random.randrange(50, 90) // 100)].strip(), whole(c, s), "ru", near(c))
# Crossings of two streets with a common vertex.
corners = sorted((c, *sorted({n for _, n in r})) for (c, v), r in nodes.items() if len({n for _, n in r}) == 2)
where = collections.defaultdict(set)
for (c, v), r in nodes.items():
    ns = sorted({n for _, n in r})
    if len(ns) == 2:
        lon, lat = map(int, v.split(","))
        where[(c, *ns)].add("@%.6f,%.6f~150" % (lat / 1e7, lon / 1e7))
for c, a, b in random.sample(sorted(set(corners)), 60):
    x, y = random.sample([a, b], 2)
    short = lambda s: choice([rename(s), " ".join(w for w in s.split() if w.lower() not in TYPES)])
    row("crossing", choice([
        f"{short(x)} {short(y)} {c}", f"{c} угол {short(x)} и {short(y)}", f"{short(x)} / {short(y)}, {c}",
        f"{short(x)} - {short(y)} {c}", f"пересечение {short(x)} и {short(y)}, {c}", f"{c}, {short(x)} уг. {short(y)}"]),
        ";".join(sorted(set().union(*(where.get((c, *sorted([i, j])), set())
                                      for i in spellings(c, a) for j in spellings(c, b))))))
# Postcodes: the middle of the places that carry them, where they agree.
for code in pick(spots, 40, lambda k: len(spots[k]) >= 3):
    m = [sorted(v)[len(spots[code]) // 2] for v in zip(*spots[code])]
    if sum(km(m, x) < 15 for x in spots[code]) > 0.8 * len(spots[code]):
        row("postcode", choice([code, code.lower(), f"индекс {code}"]), "@%.6f,%.6f~15000" % tuple(m))
for c, s, n in pick(houses, 20, simple):
    row("postcode", f"{random.randrange(10000, 170000):06}, {c}, {s}, {n}", house(c, s, n))


# Coordinates as programs, phones and people write them.
def dms(v, d="°", m="'", s='"', digits=1):
    v = abs(v)
    whole_minutes = int(v * 60)
    return f"{int(v)}{d}{whole_minutes % 60:02}{m}{(v * 60 - whole_minutes) * 60:.{digits}f}{s}"


for _ in range(60):
    la, lo = round(random.uniform(41, 55), 5), round(random.uniform(47, 87), 5)
    dm = lambda v: f"{int(v)}°{(v - int(v)) * 60:.4f}'"
    ru = lambda v: str(v).replace(".", ",")
    q = choice([
        f"{la}, {lo}", f"{la} {lo}", f"{la};{lo}", f"{la}/{lo}", f"{ru(la)}; {ru(lo)}", f"{ru(la)}, {ru(lo)}",
        f"({la}, {lo})", f"[{la}, {lo}]", f"{la}N {lo}E", f"{la}° N, {lo}° E", f"N {la} E {lo}", f"{lo}E {la}N",
        f"{la} с.ш. {lo} в.д.", f"{la}° С {lo}° В", f"С{la} В{lo}", f"СШ {la} ВД {lo}", f"{dms(la)}N {dms(lo)}E",
        f"{dms(la)} N, {dms(lo)} E", f"N{dms(la)} E{dms(lo)}", f"{dms(la, '° ', '′ ', '″')} с. ш. {dms(lo, '° ', '′ ', '″')} в. д.",
        f"{dms(la, ' ', ' ', '')} {dms(lo, ' ', ' ', '')}", f"{dms(la, 'd', 'm', 's')} {dms(lo, 'd', 'm', 's')}",
        f"{dms(la, '°', '’', '’’')}N {dms(lo, '°', '’', '’’')}E", f"{dm(la)}N {dm(lo)}E", f"{dm(la)} {dm(lo)}",
        f"lat {la} lon {lo}", f"lat: {la}, lng: {lo}", f"широта {la} долгота {lo}", f"geo:{la},{lo}",
        f"geo:{la},{lo}?z=15", f"{la},{lo},15z", f"@{la},{lo}", f"+{la} +{lo}"])
    row("coordinates", q, f"@{la},{lo}~60")
# Names in languages beside Kazakh, Russian and English.
fresh = [o for o in other if not any(latin(o[4].lower(), EN_LETTERS) == latin(n.lower(), EN_LETTERS) for n in o[2])]
by = collections.defaultdict(set)
for i, _, _, _, v in other:
    by[v].add(i)
for i, k, names, lang, v in random.sample(sorted(fresh, key=str), 80):
    ids = set(by[v])
    if k in PLACES:
        ids |= set().union(*(same_town(n.lower()) for n in names))
    row("other lang", v, ids, "en")
