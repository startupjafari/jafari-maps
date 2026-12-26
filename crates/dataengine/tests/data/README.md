# Образцы ответов источников

Настоящие ответы. Где не сказано иное, получены 23.12.2026 около 12:38 UTC запросами с User-Agent `jafari-maps/0.3`. Только для тестов.

| Файл | Откуда | Что изменено |
|---|---|---|
| `usgs_earthquakes.geojson` | `earthquake.usgs.gov/fdsnws/event/1/query`, рамка 46–88° в. д., 40–56° с. ш., 30 дней | ничего |
| `emsc_earthquakes.geojson` | `www.seismicportal.eu/fdsnws/event/1/query?format=json`, та же рамка, 30 дней | первые 30 событий из 83, отступы; `metadata.count` исправлен. © EMSC-CSEM, CC BY 4.0 |
| `earthquake_pairs.csv` | оба API выше, 23.11–23.12.2026, рамка 20–100° в. д., 25–56° с. ш. | только столбцы для сопоставления; все 76 событий USGS, а из 4254 ЕМСЦ — 160 не дальше 30 минут и 300 км от них. © EMSC-CSEM, CC BY 4.0; U.S. Geological Survey |
| `firms_noaa20.csv`, `firms_noaa21.csv` | `firms.modaps.eosdis.nasa.gov/data/active_fire/…/*_Russia_Asia_24h.csv` | первые 5 строк файла (вне Казахстана или у границы) и строки в рамке 46,4–87,4 / 40,5–55,5 |
| `firms_modis.csv` | то же, MODIS C6.1: другие столбцы (`brightness`, уверенность числом) | первые 5 строк; в рамке за сутки не было ничего |
| `firms_snpp_empty.csv` | то же, Suomi NPP: сервер отдал только заголовок | ничего |
| `metar.geojson` | `aviationweather.gov/api/data/metar?bbox=40,46,56,88&format=geojson` | ничего |
| `sensor_community.json` | `data.sensor.community/airrohr/v1/filter/country=KZ` | координаты огрублены до 0,01°: датчики стоят у частных домов |
| `ecmwf_2t_north.grib2`, `ecmwf_tp_north.grib2`, `ecmwf_sd_north.grib2` | `data.ecmwf.int/forecasts/20261223/12z/ifs/0p25/oper/20261223120000-24h-oper-fc.grib2`, поля `2t`, `tp`, `sd` | начало каждого сообщения: первые 16, 72 и 24 строки от северного полюса. © 2026 ECMWF, CC BY 4.0. Числа для сверки — из ecCodes 2 |
| `ecmwf_2t_00z_north.grib2`, `ecmwf_2d_north.grib2`, `ecmwf_10fg_north.grib2`, `ecmwf_10fg3_north.grib2` | `data.ecmwf.int/forecasts/20261224/00z/ifs/0p25/oper/20261224000000-<срок>h-oper-fc.grib2`, поля `2t`, `2d`, `10fg` срока 24 ч и `10fg3` срока 96 ч | начало каждого сообщения: первые 16 строк от северного полюса. © 2026 ECMWF, CC BY 4.0. Сверки с ecCodes для них нет: проверяются заголовки и границы величин |
| `stat_doctors.xlsx` | `stat.gov.kz/api/iblock/element/3690/file/ru/`, 24.12.2026 | ничего |
| `stat_tables.txt` | `stat.gov.kz/api/iblock/element/<N>/file/ru/`, N = 474232, 102790, 472667, 5923, 474251, 509310, 24.12.2026 | ячейки листов XLSX текстом: строка — строка, `\|` — граница столбца; оставлены все области и несколько районов, часть столбцов. Противоречия кодов и названий в «schools» и «milk» — как у Бюро. Данные Бюро национальной статистики АСПиР РК |
| `wb_population.zip`, `wb_inflation.zip` | `api.worldbank.org/v2/en/indicator/SP.POP.TOTL?downloadformat=csv` и `FP.CPI.TOTL.ZG`, 25.12.2026 | все строки, годы 2019–2025; примечания к странам и описание показателя убраны. World Bank, World Development Indicators, CC BY 4.0 |

Получено 24.12.2026 (UTC 23.12 вечером); вырезаны отдельные записи, сами значения не менялись.

| Файл | Откуда | Что оставлено |
|---|---|---|
| `ourairports_*.csv` | `davidmegginson.github.io/ourairports-data/` | часть строк Казахстана |
| `wri_power_plants.csv` | `raw.githubusercontent.com/wri/global-power-plant-database` | все 33 строки `KAZ`. CC BY 4.0 |
| `climate_trace.json` | `api.climatetrace.org/v7/sources?gadmId=KAZ` | первые 8. © Climate TRACE, CC BY 4.0 |
| `gem_faults.geojson` | `GEMScienceTools/gem-global-active-faults` | 10 разломов у Алматы. © GEM Foundation, CC BY-SA 4.0 |
| `pb2002_steps.json` | `fraxen/tectonicplates` | первые 6. ODC-By 1.0, P. Bird, H. Ahlenius |
| `gcat_lp.tsv` | `planet4589.org/space/gcat/tsv/tables/lp.tsv` | шапка и строки `GIK-5` (LC1, LC31), `A51`. J. McDowell, CC BY 4.0 |
| `unesco_whc.json`, `unesco_mab.json` | `data.unesco.org`, наборы `whc001` и `mab001` | объекты Казахстана. © UNESCO, CC BY-SA 4.0 |
| `ncei_*.json` | `www.ngdc.noaa.gov/hazel/hazard-service/api/v1` | землетрясения Казахстана; первые 5 вулканов и цунами |
| `gdw_barriers.zip` | Global Dam Watch 1.0, figshare 25988293 | 6 плотин Казахстана, слой упакован заново. CC BY 4.0 |
| `rgi_altai.zip` | RGI 7.0, область 10 | 32 ледника у Белухи, слой упакован заново. CC BY 4.0 |
| `mining_polygons.gpkg` | PANGAEA 942325 | 12 участков Казахстана; индекс и триггеры убраны. Maus et al., CC BY-SA 4.0 |
| `kontur_population.gpkg` | Kontur Population, H3 r4, 01.12.2026 | 8 самых населённых шестиугольников; индекс и триггеры убраны. CC BY 4.0 |
| `kontur_cells.gpkg.gz` | Kontur Population, H3 r8, 01.12.2026 | 4988 ячеек без контуров: Фиджи по обе стороны 180°, центр Алматы, окрестность пятиугольника `830800fffffffff`, 40 самых северных и 40 самых южных. CC BY 4.0 |
| `metar_world.xml` | `aviationweather.gov/data/cache/metars.cache.xml.gz` | 10 станций `UA…` |
| `sondehub.json` | `ws-reader.v2.sondehub.org`, `api.v2.sondehub.org/sondes?last=3600` | 11 зондов 25.12.2026, половина уже замолчала; кто их принимал, убрано. SondeHub, CC BY-SA 2.0 |

Условия использования — [docs/SOURCES.md](../../../../docs/SOURCES.md).

Получено 25.12.2026 около 20:10 UTC (`jafari-maps/1.0`). Ответы нескольких адресов склеены, как их склеивает программа: перед каждым — байт `0x1e`.

| Файл | Откуда | Что изменено |
|---|---|---|
| `cyclones.txt` | `tgftp.nws.noaa.gov/data/raw/wt/`: `wtps31`, `wtpn31`, `wtio31` (JTWC), `wtnt23`, `wtpa22` (NHC) — последние бюллетени закончившихся штормов; EONET `events?category=severeStorms`; конус `nhc.noaa.gov/gis/forecast/archive/ep152026_5day_057.zip` | бюллетени — ничего; EONET: 7 событий, у Nolo и Kaani убраны точки позже бюллетеня; конус переписан из Shapefile в GeoJSON, как его отдаёт служба карт NHC |
| `volcanic_ash.txt` | `tgftp.nws.noaa.gov/data/raw/fv/` (8 бюллетеней), `aviationweather.gov/api/data/isigmet?format=json`, `volcanoes.usgs.gov/vsc/api/volcanoApi/geojson` | бюллетени — ничего; из SIGMET оставлены все о пепле и несколько других, из USGS — 4 вулкана |

Получено 26.12.2026 (UTC 25.12 вечером), `jafari-maps/1.0`.

| Файл | Откуда | Что оставлено |
|---|---|---|
| `launches.json` | `ll.thespacedevs.com/2.3.0/launches/?mode=normal&ordering=net` | 6 запусков и только поля, которые читает описание. The Space Devs, Launch Library 2 |
| `storms.json` | `services.swpc.noaa.gov/products/noaa-planetary-k-index-forecast.json` | с 24.12 03:00 до конца прогноза. NOAA SWPC, общественное достояние |
| `cameras.txt` | `tie.digitraffic.fi/api/weathercam/v1/stations`, `api.tfl.gov.uk/Place/Type/JamCam`, `static.data.gov.hk/td/traffic-snapshot-images/code/Traffic_Camera_Locations_En.csv`, `api.data.gov.sg/v1/transport/traffic-images`, `api.waterdata.usgs.gov/nims/v0/cameras` | по 3 камеры каждой службы и по одной выключенной, скрытой и давно молчащей. Fintraffic CC BY 4.0; Powered by TfL Open Data; Transport Department HKSAR, DATA.GOV.HK; LTA, Singapore Open Data Licence 1.0; USGS |
