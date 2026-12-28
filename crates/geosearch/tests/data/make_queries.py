#!/usr/bin/env python3
"""Builds queries.tsv: python3 -I make_queries.py FEATURES.tsv > queries.tsv

FEATURES.tsv is printed by `cargo run --release -p geosearch --example
dump_features`. The expected objects are chosen here by attributes and
position only; the search engine is not involved. A query whose object is not
in the data is reported to stderr and left out.
"""
import math
import re
import sys

LAYERS = {
    "road": {"motorway", "trunk", "primary", "secondary", "tertiary", "unclassified", "residential_road",
             "living_street", "service", "track", "pedestrian", "footway", "cycleway", "path", "steps",
             "motorway_link", "trunk_link", "primary_link", "secondary_link", "tertiary_link", "road_construction"},
    "house": {"building", "house_number"},
}
CITY = {  # latitude, longitude, radius in km
    "almaty": (43.2389, 76.8897, 22), "astana": (51.1605, 71.4704, 20), "shymkent": (42.3417, 69.5901, 18),
    "karaganda": (49.8047, 73.1094, 18), "aktobe": (50.2839, 57.1670, 16), "taraz": (42.9000, 71.3667, 12),
    "pavlodar": (52.2873, 76.9674, 12), "oskemen": (49.9481, 82.6279, 14), "semey": (50.4111, 80.2275, 13),
    "atyrau": (47.1167, 51.8833, 14), "kostanay": (53.2144, 63.6246, 12), "kyzylorda": (44.8488, 65.4823, 12),
    "oral": (51.2333, 51.3667, 12), "petropavl": (54.8753, 69.1628, 11), "aktau": (43.6411, 51.1985, 12),
    "turkistan": (43.2973, 68.2518, 10), "kokshetau": (53.2833, 69.3833, 10), "taldykorgan": (45.0156, 78.3739, 10),
    "kz": (48.0, 67.0, 5000),
}


def km(a, b):
    k = math.cos(math.radians((a[0] + b[0]) / 2))
    return math.hypot(a[0] - b[0], (a[1] - b[1]) * k) * 111.195


def norm(s):
    return s.lower().replace("ё", "е")


# kind, query, language, point or None, class set or layer, name pattern, city[, house number]
# Patterns are matched against any name attribute, whole.
Q = []


def add(group, q, lang, cls, names, city, house=None, at=None, nearest=None):
    Q.append((group, q, lang, cls, names, city, house, at, nearest))


SETTLE = "city town village hamlet"
AREA = "region region_border district district_border country country_border city"

# ------------------------------------------------------------- settlements --
S = "settlement"
add(S, "Алматы", "ru", "city", "Алматы", "almaty")
add(S, "алматы қаласы", "kk", "city", "Алматы", "almaty")
add(S, "Almaty", "en", "city", "Алматы", "almaty")
add(S, "Астана", "ru", "city", "Астана", "astana")
add(S, "г. Астана", "ru", "city", "Астана", "astana")
add(S, "Нур-Султан", "ru", "city", "Астана", "astana")
add(S, "Алма-Ата", "ru", "city", "Алматы", "almaty")
add(S, "Шымкент", "kk", "city", "Шымкент", "shymkent")
add(S, "Chimkent", "en", "city", "Шымкент", "shymkent")
add(S, "Караганда", "ru", "city", "Караганда|Қарағанды", "karaganda")
add(S, "Қарағанды", "kk", "city", "Караганда|Қарағанды", "karaganda")
add(S, "Karaganda", "en", "city", "Караганда|Қарағанды", "karaganda")
add(S, "Усть-Каменогорск", "ru", "city", "Усть-Каменогорск|Өскемен", "oskemen")
add(S, "Өскемен", "kk", "city", "Усть-Каменогорск|Өскемен", "oskemen")
add(S, "Oskemen", "en", "city", "Усть-Каменогорск|Өскемен", "oskemen")
add(S, "Семипалатинск", "ru", "city", "Семей", "semey")
add(S, "Уральск", "ru", "city", "Уральск|Орал", "oral")
add(S, "Павлодар", "ru", "city", "Павлодар", "pavlodar")
add(S, "Қызылорда", "kk", "city", "Кызылорда|Қызылорда", "kyzylorda")
add(S, "Kyzylorda", "en", "city", "Кызылорда|Қызылорда", "kyzylorda")
add(S, "Щучинск", "ru", "city town", "Щучинск", "kz")
add(S, "Бурабай", "kk", SETTLE, "Бурабай|Бурабайский|Боровое", "kz")
add(S, "Байконур", "ru", "city town", "Байконур|Байқоңыр", "kz")
add(S, "Baikonur", "en", "city town", "Байконур|Байқоңыр", "kz")
add(S, "Жезказган", "ru", "city town", "Жезказган|Жезқазған", "kz")
add(S, "Zhezkazgan", "en", "city town", "Жезказган|Жезқазған", "kz")
add(S, "Экибастуз", "ru", "city town", "Экибастуз|Екібастұз", "kz")
add(S, "Талдықорған", "kk", "city", "Талдыкорган|Талдықорған", "taldykorgan")
add(S, "Каскелен", "ru", "city town", "Каскелен|Қаскелең", "kz")
add(S, "Қаскелең", "kk", "city town", "Каскелен|Қаскелең", "kz")
add(S, "Конаев", "ru", "city town", "Конаев|Қонаев", "kz")
add(S, "Капчагай", "ru", "city town", "Конаев|Қонаев", "kz")
add(S, "Жаркент", "ru", "city town", "Жаркент", "kz")
add(S, "Хоргос", "ru", SETTLE, "Хоргос|Қорғас|Коргас", "kz")
add(S, "село Шелек", "ru", SETTLE, "Шелек", "kz")
add(S, "Türkistan", "en", "city", "Туркестан|Түркістан", "turkistan")

# ----------------------------------------------------------------- regions --
R = "region"
add(R, "Алматинская область", "ru", AREA, "Алматинская область|Алматы облысы", "kz")
add(R, "Алматы облысы", "kk", AREA, "Алматинская область|Алматы облысы", "kz")
add(R, "Карагандинская обл", "ru", AREA, "Карагандинская область|Қарағанды облысы", "kz")
add(R, "Туркестанская область", "ru", AREA, "Туркестанская область|Түркістан облысы", "kz")
add(R, "Мангистауская область", "ru", AREA, "Мангистауская область|Маңғыстау облысы", "kz")
add(R, "Бостандыкский район", "ru", AREA, "Бостандыкский район", "almaty")
add(R, "Медеуский район Алматы", "ru", AREA, "Медеуский район", "almaty")
add(R, "Есіл ауданы Астана", "kk", AREA, "Есильский район|район Есиль|Есіл ауданы", "astana")
add(R, "Казахстан", "ru", AREA, "Казахстан|Қазақстан", "kz")
add(R, "Kazakhstan", "en", AREA, "Казахстан|Қазақстан", "kz")

# ----------------------------------------------------------------- streets --
T = "street"
ABAY_ALA = r"проспект Абая|Абай даңғылы|Абая проспект"
add(T, "проспект Абая Алматы", "ru", "road", ABAY_ALA, "almaty")
add(T, "Абай даңғылы Алматы", "kk", "road", ABAY_ALA, "almaty")
add(T, "Abay avenue Almaty", "en", "road", ABAY_ALA, "almaty")
add(T, "Алматы пр. Аль-Фараби", "ru", "road", r"проспект Аль-Фараби|Әл-Фараби даңғылы", "almaty")
add(T, "Әл-Фараби даңғ. Алматы", "kk", "road", r"проспект Аль-Фараби|Әл-Фараби даңғылы", "almaty")
add(T, "al farabi ave almaty", "en", "road", r"проспект Аль-Фараби|Әл-Фараби даңғылы", "almaty")
KAZ = r"(улица )?(Казыбек|Қазыбек) би( көшесі| улица)?"
add(T, "Казыбек би Алматы", "ru", "road", KAZ, "almaty")
add(T, "Қазыбек би Алматы", "kk", "road", KAZ, "almaty")
add(T, "Kazybek bi Almaty", "en", "road", KAZ, "almaty")
TOLE = r"(улица )?(Толе|Төле) би( көшесі| улица)?"
add(T, "Толе би", "ru", "road", TOLE, "almaty", at="almaty")
add(T, "толеби алматы", "ru", "road", TOLE, "almaty")
add(T, "Tole bi street Almaty", "en", "road", TOLE, "almaty")
add(T, "улица Достык Алматы", "ru", "road", r"(проспект|улица) Достык|Достық (даңғылы|көшесі)", "almaty")
add(T, "Сатпаева Алматы", "ru", "road", r"улица (Каныша )?Сатпаева|(Қаныш )?Сәтбаев көшесі", "almaty")
add(T, "ул. Сатпаева", "ru", "road", r"улица (Каныша )?Сатпаева|(Қаныш )?Сәтбаев көшесі", "almaty", at="almaty")
add(T, "Розыбакиева", "ru", "road", r"улица Розыбакиева|Розыбакиев көшесі", "almaty", at="almaty")
add(T, "райымбека алматы", "ru", "road", r"проспект Р[ай]+ымбека|Райымбек даңғылы", "almaty")
add(T, "Назарбаева Алматы", "ru", "road", r"проспект (Нурсултана )?Назарбаева|Нұрсұлтан Назарбаев даңғылы", "almaty")
add(T, "фурманова алматы", "ru", "road", r"(проспект|улица) (Фурманова|(Нурсултана )?Назарбаева)|Нұрсұлтан Назарбаев даңғылы", "almaty")
add(T, "Мәңгілік Ел даңғылы", "kk", "road", r"проспект Мангилик [ЕеЭ]л|Мәңгілік [Ее]л даңғылы", "astana")
add(T, "Мангилик Ел Астана", "ru", "road", r"проспект Мангилик [ЕеЭ]л|Мәңгілік [Ее]л даңғылы", "astana")
add(T, "Mangilik El avenue", "en", "road", r"проспект Мангилик [ЕеЭ]л|Мәңгілік [Ее]л даңғылы", "astana")
add(T, "Кабанбай батыра Астана", "ru", "road", r"проспект Кабанбай [Бб]атыра|Қабанбай [Бб]атыр даңғылы", "astana")
add(T, "Туран проспект Астана", "ru", "road", r"проспект Туран|Тұран даңғылы", "astana")
add(T, "Сығанақ көшесі Астана", "kk", "road", r"улица Сыганак|Сығанақ көшесі", "astana")
add(T, "syganak astana", "en", "road", r"улица Сыганак|Сығанақ көшесі", "astana")
add(T, "Республика даңғылы Астана", "kk", "road", r"проспект Республики?|Республика даңғылы", "astana")
add(T, "улица Кунаева Астана", "ru", "road", r"улица (Динмухамеда )?Кунаева|улица Динмухамед Конаев|(Дінмұхамед )?Қонаев көшесі|улица Д[^ ]* ?(Кунаев|Конаев)а?", "astana")
add(T, "проспект Бухар-Жырау Караганда", "ru", "road", r"проспект Бухар[- ][Жж]ырау|Бұқар [Жж]ырау даңғылы", "karaganda")
add(T, "Ерубаева Караганда", "ru", "road", r"улица (Шакира |Ш\. ?)?Ерубаева|Ерубаев көшесі", "karaganda")
add(T, "Тауке хана Шымкент", "ru", "road", r"проспект Тауке[ -][Хх]ана?|Тәуке [Хх]ан даңғылы", "shymkent")
add(T, "Кунаева бульвар шымкент", "ru", "road", r"бульвар (Динмухамеда )?(Кунаева|Конаева)|(Дінмұхамед )?Қонаев бульвары", "shymkent")
add(T, "Торайгырова Павлодар", "ru", "road", r"улица (Академика )?(Султанмахмута )?Торайгырова|Торайғыров көшесі", "pavlodar")
add(T, "Астана даңғылы Павлодар", "kk", "road", r"(улица|проспект) Астана|Астана (көшесі|даңғылы)", "pavlodar")
add(T, "Шакарима Семей", "ru", "road", r"проспект Ш[аә]к[аә]рима?|Шәкәрім даңғылы|проспект Шакарим", "semey")
add(T, "Абылхаир хана Актобе", "ru", "road", r"проспект Абилкайыр [Хх]ана?|проспект Аб[ыиу]лхаир[ -][Хх]ана|Әбілқайыр [Хх]ан даңғылы", "aktobe")
add(T, "Azattyq Atyrau", "en", "road", r"проспект Азаттык|Азаттық даңғылы", "atyrau")
add(T, "Жамбыла Тараз", "ru", "road", r"(проспект|улица) Жамбыла|Жамбыл (даңғылы|көшесі)", "taraz")
add(T, "Кюйши Дины", "ru", "road", r"улица (Кюйши|Күйші) Дин[аы]|Күйші Дина көшесі", "astana")
add(T, "Жибек жолы Алматы", "ru", "road", r"(проспект|улица) Ж[иі]бек [Жж]олы|Жібек [Жж]олы (даңғылы|көшесі)", "almaty")

# --------------------------------------------------------------- addresses --
A = "address"


def house(q, lang, street, city, number, at=None):
    add(A, q, lang, "house", street, city, house=number, at=at)


house("абая 10 алматы", "ru", ABAY_ALA, "almaty", "10")
house("Алматы, Абая 10", "ru", ABAY_ALA, "almaty", "10")
house("Абай даңғылы 52, Алматы", "kk", ABAY_ALA, "almaty", "52")
house("Алматы проспект Абая 150/230", "ru", ABAY_ALA, "almaty", "150/230")
house("Алматы Аль-Фараби 77/8", "ru", r"проспект Аль-Фараби|Әл-Фараби даңғылы", "almaty", "77/8")
house("al-farabi 17 almaty", "en", r"проспект Аль-Фараби|Әл-Фараби даңғылы", "almaty", "17")
house("толе би 59 алматы", "ru", TOLE, "almaty", "59")
house("Төле би көшесі 187, Алматы", "kk", TOLE, "almaty", "187")
house("казыбек би 50 алматы", "ru", KAZ, "almaty", "50")
house("Kazybek bi 65 Almaty", "en", KAZ, "almaty", "65")
house("Розыбакиева 247а алматы", "ru", r"улица Розыбакиева|Розыбакиев көшесі", "almaty", "247А")
house("розыбакиева 289 к1", "ru", r"улица Розыбакиева|Розыбакиев көшесі", "almaty", "289 к1|289к1|289/1", at="almaty")
house("достык 85 алматы", "ru", r"проспект Достык|Достық даңғылы", "almaty", "85")
house("сатпаева 22 алматы", "ru", r"улица (Каныша )?Сатпаева|(Қаныш )?Сәтбаев көшесі", "almaty", "22")
house("Тимирязева 42", "ru", r"улица Тимирязева|Тимирязев көшесі", "almaty", "42", at="almaty")
house("Панфилова 98 алматы", "ru", r"улица Панфилова|Панфилов көшесі", "almaty", "98")
house("гоголя 40 алматы", "ru", r"улица Гоголя|Гоголь көшесі", "almaty", "40")
house("жандосова 55 алматы", "ru", r"улица Жандосова|Жандосов көшесі", "almaty", "55")
house("Мангилик Ел 10 Астана", "ru", r"проспект Мангилик [ЕеЭ]л|Мәңгілік [Ее]л даңғылы", "astana", "10")
house("Мәңгілік Ел 55 Астана", "kk", r"проспект Мангилик [ЕеЭ]л|Мәңгілік [Ее]л даңғылы", "astana", "55")
house("кабанбай батыра 53 астана", "ru", r"проспект Кабанбай [Бб]атыра|Қабанбай [Бб]атыр даңғылы", "astana", "53")
house("Туран 37 Астана", "ru", r"проспект Туран|Тұран даңғылы", "astana", "37")
house("кунаева 12 астана", "ru", r"улица (Динмухамеда )?Кунаева|(Дінмұхамед )?Қонаев көшесі|улица Д[^ ]* ?(Кунаев|Конаев)а?", "astana", "12")
house("Астана Республика 13", "ru", r"проспект Республики?|Республика даңғылы", "astana", "13")
house("Караганда Бухар-Жырау 53", "ru", r"проспект Бухар[- ][Жж]ырау|Бұқар [Жж]ырау даңғылы", "karaganda", "53")
house("караганда ерубаева 44", "ru", r"улица (Шакира |Ш\. ?)?Ерубаева|Ерубаев көшесі", "karaganda", "44")
house("Торайгырова 64 павлодар", "ru", r"улица (Академика )?(Султанмахмута )?Торайгырова|Торайғыров көшесі", "pavlodar", "64")
house("шымкент тауке хана 5", "ru", r"проспект Тауке[ -][Хх]ана?|Тәуке [Хх]ан даңғылы", "shymkent", "5")
house("костанай баймагамбетова 162", "ru", r"улица Баймагамбетова|Баймағамбетов көшесі", "kostanay", "162")
house("Петропавловск Конституции Казахстана 11", "ru", r"улица Конституции Казахстана|Қазақстан Конституциясы көшесі", "petropavl", "11")
house("уральск евразия 101", "ru", r"проспект (Евразия|Нурсултана? Назарбаева?)|Еуразия даңғылы", "oral", "101")
house("атырау сатпаева 15", "ru", r"(улица|проспект) (Каныша )?Сатпаева|Сәтбаев (көшесі|даңғылы)", "atyrau", "15")
house("Алматы, 8 мкр 45", "ru", r"8-?й? микрорайон|Микрорайон №? ?8", "almaty", "45")
house("Алматы Самал-2 58", "ru", r"микрорайон Самал-2|Самал-2( микрорайон| ықшам ауданы| шағын ауданы)?|мкр\.? ?Самал-2", "almaty", "58")
house("аксай-4 17 алматы", "ru", r"(микрорайон )?Аксай[ -]4(-й)?( микрорайон)?|Ақсай-4( ықшам ауданы| шағын ауданы| ықшамауданы)?|Микрорайон Аксай-4", "almaty", "17")
house("орбита-3 15 алматы", "ru", r"(микрорайон |Микрорайон )?Орбита[ -]3(-й)?( микрорайон| ықшам ауданы| шағын ауданы)?", "almaty", "15")
house("актау 14 мкр 20", "ru", r"14-?й? микрорайон|14[- ]?(ші)? (ықшам|шағын) ?аудан[ы]?|микрорайон 14|14", "aktau", "20")

# ---------------------------------------------------------- organisations --
O = "organisation"
POI = "poi"
add(O, "Медеу", "ru", POI, r"(Каток |Спорткомплекс |Высокогорный (спортивный комплекс|каток) )?[«\"]?Меде[уо][»\"]?|Медеу .*", "almaty")
add(O, "MEGA Alma-Ata", "en", "mall", r".*(MEGA|Mega|Мега|МЕГА).*", "almaty")
add(O, "мега алматы", "ru", "mall", r".*(MEGA|Mega|Мега|МЕГА).*", "almaty")
add(O, "Dostyk Plaza", "en", "mall shop", r".*(Dostyk|Достык) (Plaza|Плаза).*", "almaty")
add(O, "достык плаза", "ru", "mall shop", r".*(Dostyk|Достык) (Plaza|Плаза).*", "almaty")
add(O, "Хан Шатыр", "ru", POI, r".*(Хан Шатыр|Khan Shatyr).*", "astana")
add(O, "Khan Shatyr", "en", POI, r".*(Хан Шатыр|Khan Shatyr).*", "astana")
add(O, "Байтерек Астана", "ru", POI, r".*(Байтерек|Бәйтерек).*", "astana")
add(O, "Бәйтерек", "kk", POI, r".*(Байтерек|Бәйтерек).*", "astana", at="astana")
add(O, "Керуен", "ru", "mall", r".*(Керуен|Keruen).*", "astana", at="astana")
add(O, "Назарбаев Университет", "ru", POI, r".*(Назарбаев [Уу]ниверситет|Nazarbayev University).*", "astana")
add(O, "Nazarbayev University", "en", POI, r".*(Назарбаев [Уу]ниверситет|Nazarbayev University).*", "astana")
add(O, "КазНУ", "ru", POI, r".*(КазНУ|ҚазҰУ|[Уу]ниверситет им.*[Фф]араби|Казахский [Нн]ациональный [Уу]ниверситет).*", "almaty")
add(O, "аэропорт Алматы", "ru", "airport", r".*(Алматы|Almaty).*", "almaty")
add(O, "Almaty airport", "en", "airport", r".*(Алматы|Almaty).*", "almaty")
add(O, "аэропорт Астана", "ru", "airport", r".*(Назарбаев|Астана).*", "astana")
add(O, "вокзал Алматы-2", "ru", "train_station", r".*Алматы[- ]?(2|II).*", "almaty")
add(O, "Алматы 1", "ru", "train_station", r".*Алматы[- ]?(1|I).*", "almaty")
add(O, "Нурлы Жол вокзал", "ru", "train_station", r".*(Нурлы [Жж]ол|Нұрлы [Жж]ол|Нур-Султан.*|Астана.*).*", "astana")
add(O, "метро Байконур", "ru", "subway_station", r".*(Байконур|Байқоңыр).*", "almaty")
add(O, "станция метро Абай", "ru", "subway_station", r".*(Абай|Абая).*", "almaty")
add(O, "Центральный стадион Алматы", "ru", "stadium pitch", r".*(Центральный стадион|Орталық стадион).*", "almaty")
add(O, "Зеленый базар", "ru", POI, r".*(Зел[её]ный [Бб]азар|Көк [Бб]азар).*", "almaty", at="almaty")
add(O, "көк базар алматы", "kk", POI, r".*(Зел[её]ный [Бб]азар|Көк [Бб]азар).*", "almaty")
add(O, "Кок-Тобе", "ru", "park park_poi attraction viewpoint peak poi", r".*(Кок[- ]?[Тт][оө]бе|Көк[- ]?[Тт]өбе|Kok[- ]?[Tt]obe).*", "almaty")
add(O, "Вознесенский собор алматы", "ru", POI, r".*(Вознесенский|Зенков).*", "almaty")
add(O, "театр оперы и балета имени Абая", "ru", "theatre", r".*([Тт]еатр [Оо]перы и [Бб]алета.*Абая|[Оо]пера және [Бб]алет.*).*", "almaty")
add(O, "Хазрет Султан мечеть", "ru", POI, r".*(Хазрет[- ]?[Сс]ултан|Әзірет [Сс]ұлтан).*", "astana")
add(O, "мавзолей Ходжи Ахмеда Ясави", "ru", POI, r".*(Яс+ави|Ясауи).*", "turkistan")
add(O, "Технопарк Astana Hub", "en", POI, r".*Astana Hub.*", "astana")
add(O, "Magnum Розыбакиева", "ru", "supermarket shop", r".*(Magnum|Магнум).*", "almaty", house="street:Розыбакиев")
add(O, "Коктем гранд отель алматы", "ru", "hotel", r".*(Коктем|Koktem).*", "almaty")
add(O, "Rixos Almaty", "en", "hotel", r".*(Rixos|Риксос).*", "almaty")
add(O, "риксос астана", "ru", "hotel", r".*(Rixos|Риксос|St\. Regis).*", "astana")
add(O, "Парк 28 гвардейцев-панфиловцев", "ru", "park park_poi", r".*28.*[Пп]анфиловцев.*", "almaty")
add(O, "ботанический сад алматы", "ru", "park park_poi garden attraction", r".*([Бб]отанический сад|[Бб]отаникалық бақ).*", "almaty")

# ------------------------------------------------------------------ nature --
N = "nature"
add(N, "озеро Балхаш", "ru", "lake", r"(озеро )?(Балхаш|Балқаш( көлі)?)", "kz")
add(N, "Каспийское море", "ru", "lake locality ocean", r"Каспийское море|Каспий теңізі", "kz")
add(N, "Капчагайское водохранилище", "ru", "lake reservoir", r".*(Капчагай|Қапшағай|Капшагай).*", "kz")
add(N, "Большое Алматинское озеро", "ru", "lake reservoir", r".*(Большое Алматинское|Үлкен Алматы).*", "kz")
add(N, "река Иртыш", "ru", "river", r"(река )?(Иртыш|Ертіс|Кара Ертис|Қара Ертіс|额尔齐斯河)( өзені)?", "kz")
add(N, "пик Талгар", "ru", "peak", r"(пик )?Талгар|Талғар( шыңы)?", "kz")
add(N, "озеро Каинды", "ru", "lake", r".*(Каинды|Қайыңды).*", "kz")
add(N, "Хан-Тенгри", "ru", "peak", r".*(Хан[- ]?Т[еә][нң]г?[рі][иі]?).*", "kz")

# ------------------------------------------------------ typing and mistakes --
Y = "typo"
add(Y, "Алмта", "ru", "city", "Алматы", "almaty")
add(Y, "шымкнет", "ru", "city", "Шымкент", "shymkent")
add(Y, "караганна", "ru", "city", "Караганда|Қарағанды", "karaganda")
add(Y, "павлодра", "ru", "city", "Павлодар", "pavlodar")
add(Y, "талдыкурган", "ru", "city", "Талдыкорган|Талдықорған", "taldykorgan")
add(Y, "Усть каменагорск", "ru", "city", "Усть-Каменогорск|Өскемен", "oskemen")
add(Y, "розыбакеева алматы", "ru", "road", r"улица Розыбакиева|Розыбакиев көшесі", "almaty")
add(Y, "тимирязьева алматы", "ru", "road", r"улица Тимирязева|Тимирязев көшесі", "almaty")
house("казбек би 50 алматы", "ru", KAZ, "almaty", "50")
house("сатпаевва 22 алматы", "ru", r"улица (Каныша )?Сатпаева|(Қаныш )?Сәтбаев көшесі", "almaty", "22")
add(Y, "ханшатыр", "ru", POI, r".*(Хан Шатыр|Khan Shatyr).*", "astana")
add(Y, "fcnfyf", "ru", "city", "Астана", "astana")
add(Y, "gfdkjlfh", "ru", "city", "Павлодар", "pavlodar")
add(Y, "фдьфен", "en", "city", "Алматы", "almaty")
B = "prefix"
add(B, "алма", "ru", "city", "Алматы", "almaty")
add(B, "аст", "ru", "city", "Астана", "astana")
add(B, "шым", "kk", "city", "Шымкент", "shymkent")
add(B, "karag", "en", "city", "Караганда|Қарағанды", "karaganda")
add(B, "усть-кам", "ru", "city", "Усть-Каменогорск|Өскемен", "oskemen")
add(B, "қызыл", "kk", "city", "Кызылорда|Қызылорда", "kyzylorda")
add(B, "розыба", "ru", "road", r"улица Розыбакиева|Розыбакиев көшесі", "almaty", at="almaty")
add(B, "тимир", "ru", "road", r"улица Тимирязева|Тимирязев көшесі", "almaty", at="almaty")
add(B, "мангил", "ru", "road", r"проспект Мангилик [ЕеЭ]л|Мәңгілік [Ее]л даңғылы", "astana", at="astana")
add(B, "байтер", "ru", POI, r".*(Байтерек|Бәйтерек).*", "astana", at="astana")

# --------------------------------------------------- categories: the nearest --
C = "category"
for q, lang, cls, city in [
    ("аптека рядом", "ru", "pharmacy", "almaty"), ("дәріхана", "kk", "pharmacy", "astana"),
    ("pharmacy near me", "en", "pharmacy", "shymkent"), ("кофе", "ru", "cafe", "almaty"),
    ("кафе", "kk", "cafe", "karaganda"), ("банкомат", "ru", "atm", "astana"),
    ("заправка рядом", "ru", "fuel", "aktobe"), ("жанармай", "kk", "fuel", "taraz"),
    ("gas station", "en", "fuel", "pavlodar"), ("супермаркет", "ru", "supermarket", "astana"),
    ("мектеп", "kk", "school", "shymkent"), ("школа", "ru", "school", "kostanay"),
    ("балабақша", "kk", "kindergarten", "almaty"), ("детский сад", "ru", "kindergarten", "semey"),
    ("больница", "ru", "hospital", "karaganda"), ("гостиница", "ru", "hotel", "atyrau"),
    ("hotel", "en", "hotel", "astana"), ("қонақүй", "kk", "hotel", "almaty"),
    ("мечеть", "ru", "mosque", "aktobe"), ("library", "en", "library", "almaty"),
    ("банк", "ru", "bank", "oskemen"), ("кинотеатр", "ru", "cinema", "almaty"),
    ("музей", "ru", "museum", "almaty"), ("пошта", "kk", "post", "karaganda"),
    ("полиция", "ru", "police", "pavlodar"),
]:
    add(C, q, lang, cls, None, city, at=city, nearest=3)


def main():
    rows = []
    by_class = {}
    for line in open(sys.argv[1], encoding="utf-8"):
        p = line.rstrip("\n").split("\t")
        attrs = dict(a.split("=", 1) for a in p[4:] if "=" in a)
        r = (p[0], p[1], (float(p[3]), float(p[2])), attrs)
        by_class.setdefault(p[1], []).append(r)
    not_poi = LAYERS["road"] | LAYERS["house"] | set("""railway railway_yard subway tram light_rail stream river canal
        ditch village hamlet neighbourhood locality town city region district country suburb peak
        mountain_pass country_border region_border district_border residential industrial""".split())
    print("# group\tquery\tlanguage\tlatitude,longitude\texpected ids")
    skipped = 0
    for group, q, lang, cls, names, city, house, at, nearest in Q:
        c = CITY[city]
        classes = set()
        for k in cls.split():
            classes |= LAYERS.get(k, {k} if k != "poi" else set(by_class) - not_poi)
        pool = [r for k in classes for r in by_class.get(k, []) if km(r[2], c) <= c[2]]
        by_street = house and house.startswith("street:")
        if house and not by_street:
            nums = {norm(h).replace(" ", "") for h in house.split("|")}
            pat = re.compile(names, re.I)
            found = [r for r in pool
                     if any(norm(h).replace(" ", "") in nums for h in re.split("[;,]", r[3].get("addr:housenumber", "")))
                     and any(pat.fullmatch(r[3].get(k, "").strip()) for k in ("addr:street", "addr:place"))]
        elif nearest:
            found = sorted(pool, key=lambda r: km(r[2], c))[:nearest]
        else:
            pat = re.compile(names, re.I)
            found = [r for r in pool
                     if any(pat.fullmatch(v.strip()) for k, v in r[3].items()
                            if k in ("name", "name:kk", "name:ru", "name:en", "brand", "alt_name"))]
            if by_street:
                s = house.split(":")[1]
                found = [r for r in found if s in r[3].get("addr:street", "")]
        ids = sorted({r[0] for r in found})
        if not ids:
            skipped += 1
            print("not in the data:", q, file=sys.stderr)
            continue
        point = f"{CITY[at][0]},{CITY[at][1]}" if at else ""
        print(group, q, lang, point, ",".join(ids), sep="\t")
    print("left out:", skipped, "kept:", len(Q) - skipped, file=sys.stderr)


main()
