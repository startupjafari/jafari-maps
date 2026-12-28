# Области стран мира

Как получены `crates/jmaps/src/regions.tsv` и слой `region-statistics`. Скачанное держите в отдельном каталоге, Python запускайте с `-I`.

1. Административные единицы из файлов OpenStreetMap стран (читаются только отношения в конце файла):
   `cargo run --release -p geobuild --example world_units -- <PBF>... > units.tsv`
2. Таблицы. ОЭСР, `sdmx.oecd.org`, набор «Regions and Cities»: ВВП на душу по ППС, продолжительность жизни, безработица, врачи и койки, `format=csv`; для названий —
   `format=csvfilewithlabels`. Не больше 60 загрузок в час. DOSE V2.18 — `zenodo.org`, doi 10.5281/zenodo.24525752.
3. Выбор уровня границ по странам и сопоставление:
   `python3 -I tools/regions/units.py units.tsv names.csv names2.csv dose.csv crates/dataengine/src/statistics/countries.tsv tools/regions/iso.csv crates/jmaps/src/regions.tsv`
   Область таблицы, у которой нет ровно одной области на карте, остаётся без показателя: значение нескольких областей вместе не подходит ни одной из них.
4. Границы областей на стыке двух карт (карты стран обрезаны, и целиком такой области нет ни в одной). `jmaps world regions` пишет, скольких не хватило:
   `cargo run --release -p geobuild --example whole_borders -- <каталог PBF> units.tsv <номера отношений через запятую> > borders.jsonl`
5. Слой на сервере, где уже стоят карты стран (таблицы: `gdp.csv`, `life.csv`, `une.csv`, `care.csv`, `dose.csv`):
   `jmaps world regions regions.geojson --tables <каталог> --borders borders.jsonl --state-dir <состояние>`, потом то же с `--install`

`iso.csv` — двух- и трёхбуквенные коды стран. Область относится к той стране, чей у неё код ISO 3166-2 в OpenStreetMap: это не позиция Jafari Maps.
