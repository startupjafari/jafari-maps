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
| `stat_doctors.xlsx` | `stat.gov.kz/api/iblock/element/3690/file/ru/`, 24.12.2026 | ничего |
| `stat_tables.txt` | `stat.gov.kz/api/iblock/element/<N>/file/ru/`, N = 474232, 102790, 472667, 5923, 474251, 509310, 24.12.2026 | ячейки листов XLSX текстом: строка — строка, `\|` — граница столбца; оставлены все области и несколько районов, часть столбцов. Противоречия кодов и названий в «schools» и «milk» — как у Бюро. Данные Бюро национальной статистики АСПиР РК |

Условия использования — [docs/SOURCES.md](../../../../docs/SOURCES.md).
