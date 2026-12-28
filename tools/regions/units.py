"""Chooses the regions of every country and ties them to the open tables.

    python3 -I units.py <units> <oecd names>... <dose.csv> <countries.tsv> <iso3166.csv> <to>

`units` comes from `cargo run -p geobuild --example world_units`, the names
from the OECD with `format=csvfilewithlabels`. Nothing is guessed: a region of
a table whose name is not that of one region of the map stays without a match,
because a value of several provinces together is no value of any of them.
"""

import collections, csv, difflib, re, sys, unicodedata

units, *names, dose, countries, iso, to = sys.argv[1:]

# Where the regions people know are not of the level 4 of OpenStreetMap.
LEVELS = {
    "AD": "7", "AG": "6", "AL": "6", "AZ": "6", "BB": "6", "BS": "8", "CV": "6", "CY": "5", "DM": "4", "EE": "6",
    "GD": "6", "GR": "5", "HU": "6", "IE": "6", "IS": "5", "JM": "6", "KN": "6", "LI": "8", "LS": "5", "LU": "6",
    "LV": "5", "ME": "6", "MG": "4", "MH": "8", "MK": "7", "MT": "8", "NR": "6", "PS": "5", "PT": "46", "RS": "46",
    "SC": "6", "SI": "8", "SM": "8", "SO": "45", "ST": "46", "TV": "8", "VC": "6",
}
# Regions that have no code in OpenStreetMap or are of another level than the
# others: without them the country would not be whole.
ADDED = {
    2415335: "AZ-BA", 21201637: "AO-r21201637", 16827893: "ET-r16827893", 21039457: "KR-r21039457", 12903506: "LB-r12903506",
    147488: "PH-00", 21710245: "PH-r21710245", 1613659: "PS-WBK",
    3501793: "UG-r3501793", 14693932: "UG-r14693932", 14695999: "UG-r14695999", 14698374: "UG-r14698374", 14723415: "UG-r14723415",
    14723588: "UG-r14723588", 14723820: "UG-r14723820", 18488950: "UG-r18488950", 18489006: "UG-r18489006",
    # Cities that are of no province.
    **{r: f"PH-r{r}" for r in (2387482, 3499101, 3617877, 3818838, 3821368, 3936841, 5154028, 9386775, 9481097, 11124741, 11349321,
                               12163916, 12165003, 12455830, 13946201, 14128978, 14141553, 14144757)},
}
# Parts of others: a district of Baku, Vojvodina of seven districts.
DROPPED = {11825937, 1279074}
# Regions without a code of their own; the extract they are in is the country.
CODELESS = {"madagascar": "MG"}

NOISE = re.compile(
    r"\b(the|of|and|de|del|la|province|provincia|region|regione|state|estado|oblast|krai|kray|republic|respublika|republica|county|prefecture|"
    r"district|department|departamento|governorate|governorates|canton|voivodeship|autonomous|city|municipality|municipio|metropolitan|special|"
    r"administrative|federal|territory|d i|dki|okrug|area|capital|distrito|raion|rayon|vilayat|velayat|division|emirate|parish|community|zone|kraj|"
    r"principality|commune|council|island|islands|aimag|land)\b"
)
SAME = {
    "saint petersburg": "st petersburg", "sankt petersburg": "st petersburg", "kiev": "kyiv",
    "bogota": "bogota", "valle daosta": "aosta valley", "trentino alto adige": "trentino south tyrol",
}

# Other names in the tables: name there -> name on the map.
ALIASES = {
    "AR": {"Tierra del Fuego, Antártida e Islas del Atlántico Sur": "Tierra del Fuego"},
    "BG": {"Grad Sofiya": "Sofia-City"},
    "CH": {"Graubünden": "Grisons", "Valais": "Valais/Wallis"},
    "CL": {"Aysen": "Aysen del General Carlos Ibanez del Campo Region", "Magallanes": "Magallanes and Chilean Antarctica Region"},
    "CN": {"Tibet": "Xizang"},
    "CO": {"San Andres": "Archipelago of San Andrés, Providencia and Santa Catalina", "Cauca Valley": "Valle del Cauca"},
    "CZ": {"The Usti Region": "Ústí nad Labem Region"},
    "DE": {"Freistaat Sachsen": "Saxony"},
    "EG": {
        "Ad Daqahliyah": "Dakahlia Governorate", "Al Fayyum": "Faiyum", "Al Gharbiyah": "Gharbiyya Governorate", "Al Minufiyah": "Monufia Governorate",
        "Al Jizah": "Aj Jiza", "Al Buhayrah": "Lake", "Ash Sharqiyah": "Al Sharqia Governorate", "Dumyat": "Damietta", "Bur Sa`id": "Port Said", "As Suways": "Suez", "Al Uqsur": "Luxor", "Bani Suwayf": "Bani Sweif", "Kafr ash Shaykh": "Kafr El Sheikh", "Qina": "Qena",
        "Al Bahr al Ahmar": "Red Sea", "Al Iskandariyah": "Alexandria",
        "Al Qahirah": "Cairo", "Al Wadi al Jadid": "New Valley", "Janub Sina'": "South Sinai", "Shamal Sina'": "North Sinai",
    },
    "GE": {"Kvemo Kartli": "Lower Kartli"},
    "HR": {"Slavonskibrod-Posavina": "Brod-Posavina County", "Zagreb City": "City of Zagreb", "Vukovar-Sirmium": "Vukovar-Srijem County", "Zagreb": "Zagreb County"},
    "HU": {"Csongrád": "Csongrád-Csanád"},
    "ID": {
        "Middle Kalimantan Province": "Central Kalimantan", "Eastern Lesser Sundas Province": "East Nusa Tenggara",
        "Western Lesser Sundas Province": "West Nusa Tenggara", "Middle Sulawesi Province": "Central Sulawesi",
    },
    "IN": {"Uttaranchal": "Uttarakhand", "Orissa": "Odisha", "National Capital Territory of Delhi": "Delhi"},
    "IR": {"East Azarbaijan": "East Azerbaijan Province", "Khorasan Razavi": "Razavi Khorasan", "West Azarbayejan": "West Azerbaijan Province"},
    "IT": {"Sardegna": "Sardinia"},
    "KG": {"Osh сity": "Osh City", "Osh": "Osh Region", "Chui": "Chuy Region"},
    "KR": {
        "Chungcheongbuk-do": "North Chungcheong", "Chungcheongnam-do": "South Chungcheong", "Gangwond-do": "Gangwon State", "Jeju-do": "Jeju",
        "Gyeonggi-do": "Gyeonggi", "Gyeongsangbuk-do": "North Gyeongsang", "Gyeongsangnam-do": "South Gyeongsang", "Jeollabuk-do": "Jeonbuk-do",
        "Jeollanam-do": "South Jeolla",
    },
    "LT": {"Kauno": "Kaunas County", "Panevezio": "Panevėžys County", "Utenos": "Utena County"},
    "MN": {"Khuvsgul": "Hovsgel", "Tuv": "Töv"},
    "MX": {"México D.C.": "Mexico City", "Mexico": "State of Mexico"},
    "PY": {"Asunción": "Distrito Capital"},
    "RU": {"Kemerovo oblast": "Kemerovo Oblast–Kuzbass", "Tyva Republic": "Tuva Republic", "Ulianov Oblast": "Ulyanovsk Oblast"},
    "TH": {"Bangkok Metropolis": "Bangkok"},
    "TR": {"Afyon": "Afyonkarahisar", "I?d?r": "Iğdır", "K. Maras": "Kahramanmaraş"},
    "UA": {"Transcarpathia": "Zakarpattia Oblast"},
    "UZ": {"Kashkadarya": "Qashqadaryo Region", "Khorezm": "Xorazm Region", "Surkhandarya": "Surxondaryo Region"},
}
# The name is the same, the territory is not: a part went to another region
# since, or the table has it without its capital.
OTHERS = {"PL": ["Mazovia Region"], "ID": ["Papua", "West Papua", "Papua Province", "West Papua Province"], "IN": ["Jammu and Kashmir", "Jammu & Kashmir"]}
# Has tables of its own.
APART = {"KZ"}


def whole(s):
    s = s.replace("ł", "l").replace("Ł", "L").replace("ø", "o").replace("Ø", "O").replace("đ", "d").replace("ß", "ss").replace("ı", "i")
    s = "".join(c for c in unicodedata.normalize("NFKD", s) if not unicodedata.combining(c)).lower()
    s = re.sub(r"\(.*?\)", " ", s)
    s = re.sub(r"['’`ʻ]", "", s)
    return re.sub(r"[^a-z0-9\u0400-\u04ff]+", " ", s).strip()


def plain(s):
    s = whole(s)
    s = SAME.get(s, s)
    short = " ".join(NOISE.sub(" ", s).split())
    return short or s


kk = {}
for l in open(countries, encoding="utf8"):
    if not l.startswith("#"):
        code, _, *n = l.rstrip("\n").split("\t")
        kk[code] = n
two = {}
for r in csv.DictReader(open(iso, encoding="utf8")):
    two[r["alpha-2"]] = r["alpha-3"]

chosen = collections.defaultdict(dict)
for l in open(units, encoding="utf8"):
    extract, rel, level, code, _, wikidata, name, nkk, nru, nen, nint, *nuts = l.rstrip("\n").split("\t")
    if int(rel) in DROPPED:
        continue
    code = ADDED.get(int(rel), code)
    country = code[:2] if re.fullmatch(r"[A-Z]{2}-[A-Z0-9]{1,3}", code) else CODELESS.get(extract, "")
    if int(rel) in ADDED:
        country = code[:2]
    elif not country or level not in LEVELS.get(country, "4"):
        continue
    one = {"id": code or f"{country}-r{rel}", "rel": int(rel), "level": level, "wd": wikidata, "name": name, "kk": nkk, "ru": nru, "en": nen or nint or name}
    one["nuts"] = {x for v in nuts for x in re.split(r"[;, ]+", v) if x}
    chosen[country][int(rel)] = one

oecd = collections.defaultdict(dict)
for f in names:
    for r in csv.DictReader(open(f, encoding="utf-8-sig")):
        oecd[r["COUNTRY"]][r["REF_AREA"]] = r["Reference area"]
paid = collections.defaultdict(dict)
for r in csv.DictReader(open(dose, encoding="utf-8-sig")):
    if r["grp_pc_usd"]:
        paid[r["GID_0"]][r["GID_1"]] = r["region"]


def tie(country, table, key, by_code):
    own = chosen[country]
    named = ALIASES.get(country, {})
    table = {c: named.get(n, n) for c, n in table.items() if n not in OTHERS.get(country, [])}
    left = dict(table)

    def take(names_of, code_of):
        index = collections.defaultdict(set)
        for u in own.values():
            if key not in u:
                for n in names_of(u):
                    index[n].add(u["rel"])
        wanted = collections.Counter(code_of(c, n) for c, n in left.items())
        for code, name in list(left.items()):
            k = code_of(code, name)
            hit = index.get(k, set())
            if len(hit) == 1 and wanted[k] == 1:
                u = own[next(iter(hit))]
                if key not in u:
                    u[key] = code
                    del left[code]

    if by_code:
        take(lambda u: u["nuts"], lambda c, n: c)
    both = lambda u: (u["en"], u["name"])
    take(lambda u: {whole(n) for n in both(u)}, lambda c, n: whole(n))
    take(lambda u: {plain(n) for n in both(u)}, lambda c, n: plain(n))
    # Another spelling: nearer to each other than to anything else.
    free = [u for u in own.values() if key not in u]
    near = lambda n, u: max(difflib.SequenceMatcher(None, plain(n), plain(x)).ratio() for x in both(u))
    for code, name in list(left.items()):
        best = sorted(((near(name, u), u["rel"]) for u in free if key not in u), reverse=True)[:2]
        if best and best[0][0] >= 0.8 and (len(best) == 1 or best[1][0] < best[0][0] - 0.1):
            u = own[best[0][1]]
            if all(near(n, u) < best[0][0] for c, n in left.items() if c != code):
                print(f"{country} {key}: {name} is {u['en']}")
                u[key] = code
                del left[code]
    # The tables divide this country in another way: the same name may be of
    # another territory.
    if len(left) > 0.3 * len(table):
        for u in own.values():
            u.pop(key, None)
        return table
    return left


out = []
for country in sorted(chosen):
    three = two.get(country)
    own = chosen[country]
    if not three or three not in kk:
        print("no name:", country, len(own))
        continue
    codes = collections.Counter(u["id"] for u in own.values())
    twice = [c for c, n in codes.items() if n > 1]
    for c in twice:
        same = sorted((u for u in own.values() if u["id"] == c), key=lambda u: (u["level"], not u["wd"], u["rel"]))
        print("twice:", c, [(u["rel"], u["name"]) for u in same])
        for u in same[1:]:
            del own[u["rel"]]
    if len(own) < 2:
        continue
    for table, key, by_code in ((oecd, "oecd", True), (paid, "dose", False)):
        if table.get(three) and country not in APART:
            left = tie(country, table[three], key, by_code)
            if left:
                free = [u["en"] for u in own.values() if key not in u]
                print(f"{country} {key}: {len(table[three]) - len(left)} of {len(table[three])}, left {list(left.values())[:12]}; free {free[:14]}")
    out.append([country, three, "", *kk[three], "", ""])
    for u in sorted(own.values(), key=lambda u: u["id"]):
        out.append([country, u["id"], str(u["rel"]), u["kk"], u["ru"], u["en"], u.get("oecd", ""), u.get("dose", "")])
with open(to, "w", encoding="utf8") as f:
    f.write("# Made by tools/regions/units.py from OpenStreetMap (ODbL): regions of the\n# countries, their relations and their codes in the tables of the OECD and in\n# DOSE. A line without a relation is a country.\n#\n# country\tcode\tosm\tkk\tru\ten\toecd\tdose\n")
    for r in out:
        f.write("\t".join(c.replace("\t", " ").strip() for c in r) + "\n")
print(len(out), "lines", len({r[0] for r in out}), "countries")
