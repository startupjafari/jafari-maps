# Открытые данные Луны

Каталог — `crates/planet/src/catalog/moon.rs`, лицензии — `crates/geosource/src/moon.rs`. Адреса, размеры
и условия проверены 28.12.2026. Грузится по умолчанию только `small`; для `standard` и `full` нужно
согласие владельца. Прочерк в датах — источник их не называет.

## Размер

| Слой | small | standard | full |
|---|---:|---:|---:|
| Снимки | 243.3 МБ | 11.35 ГБ | 4.02 ГБ |
| Высоты | 91.3 МБ | 9.46 ГБ | 27.96 ГБ |
| Геология | 37.0 МБ | 233.2 МБ | — |
| Минералы | 1.1 МБ | 1.79 ГБ | — |
| Водяной лёд (признаки) | 8.5 МБ | 1.21 ГБ | — |
| Водород | 0.5 МБ | 26.8 МБ | — |
| Температура | 24.9 МБ | 2.90 ГБ | — |
| Гравитация | 4.2 МБ | 132.7 МБ | — |
| Освещённость и вечная тень | 102.3 МБ | 329.7 МБ | — |
| Имена МАС | 23.8 МБ | — | — |
| Места посадок | 1.6 МБ | — | — |
| Пути | 0.7 МБ | — | — |
| Эфемериды | 45.8 МБ | — | — |
| **Всего** | **585.1 МБ** | **27.44 ГБ** | **31.98 ГБ** |

Каждая ступень добавляется к предыдущей.

## Снимки

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`lroc-color-8k`](https://svs.gsfc.nasa.gov/vis/a000000/a004700/a004720/lroc_color_16bit_srgb_8k.tif) | small | 243.3 МБ | 1,3 км | 2010-01-21 – 2013-05-01 | 2025-12 | `nasa-moon-kit` |
| [`lroc-wac-100m`](https://planetarymaps.usgs.gov/mosaic/Lunar_LRO_LROC-WAC_Mosaic_global_100m_June2013.tif) | standard | 5.96 ГБ | 100 м | 2009-12-10 – 2011-01-31 | 2013-06 | `usgs-lro-mosaics` |
| [`lroc-wac-pole-n-100m`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/DATA/BDR/WAC_GLOBAL/WAC_GLOBAL_P900N0000_100M.IMG) | standard | 1.39 ГБ | 100 м | 2009-12-10 – 2011-01-31 | 2013-06 | `lroc` |
| [`lroc-wac-pole-s-100m`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/DATA/BDR/WAC_GLOBAL/WAC_GLOBAL_P900S0000_100M.IMG) | standard | 1.39 ГБ | 100 м | 2009-12-10 – 2011-01-31 | 2013-06 | `lroc` |
| [`lroc-color-full`](https://svs.gsfc.nasa.gov/vis/a000000/a004700/a004720/lroc_color_16bit_srgb.tif) | standard | 2.62 ГБ | 400 м | 2010-01-21 – 2013-05-01 | 2025-12 | `nasa-moon-kit` |
| [`lroc-nac-apollo17`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/DATA/SDP/NAC_DTM/APOLLO17/NAC_DTM_APOLLO17_MOSAIC_120CM.IMG) | full | 4.02 ГБ | 1,2 м | — | 2017 | `lroc` |

Цветная картинка `lroc-color-*` — изображение, а не измерение: цвета подогнаны под зрение, за 70° широты пробелы закрыты серой мозаикой. У файла нет привязки: 8192×4096, слева 180° з. д., сверху север. Мозаика 100 м снята при низком Солнце, её яркость — не яркость грунта.

Цитаты:

- NASA's Scientific Visualization Studio, CGI Moon Kit, https://svs.gsfc.nasa.gov/4720; Sato, H., et al. (2014), J. Geophys. Res. Planets 119, 1775-1805, doi:10.1002/2013JE004580
- Speyerer, E. J., et al. (2011), Lunar Reconnaissance Orbiter Camera global morphological map of the Moon, LPSC 42, abstract 2387; LRO-L-LROC-5-RDR-V1.0, NASA PDS
- Henriksen, M. R., et al. (2017), Extracting accurate and precise topography from LROC narrow angle camera stereo observations, Icarus 283, 122-137, doi:10.1016/j.icarus.2016.05.012; LRO-L-LROC-5-RDR-V1.0, NASA PDS

## Высоты

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`lola-ldem-16`](https://imbrium.mit.edu/DATA/LOLA_GDR/CYLINDRICAL/IMG/LDEM_16.IMG) | small | 33.2 МБ (2 файла) | 1,9 км | 2009-07-13 – 2016-11-29 | 2019-03-15 | `lola` |
| [`lola-ldem-75n-240m`](https://imbrium.mit.edu/DATA/LOLA_GDR/POLAR/IMG/LDEM_75N_240M.IMG) | small | 29.1 МБ (2 файла) | 240 м | 2009-07-13 – 2016-04-21 | 2016-09-15 | `lola` |
| [`lola-ldem-75s-240m`](https://imbrium.mit.edu/DATA/LOLA_GDR/POLAR/IMG/LDEM_75S_240M.IMG) | small | 29.1 МБ (2 файла) | 240 м | 2009-07-13 – 2017-02-02 | 2017-06-15 | `lola` |
| [`lola-ldem-118m`](https://planetarymaps.usgs.gov/mosaic/Lunar_LRO_LOLA_Global_LDEM_118m_Mar2014.tif) | standard | 8.49 ГБ | 118,45 м | 2009-07-13 – … | 2014-03-11 | `usgs-lro-mosaics` |
| [`lola-ldem-60n-120m`](https://imbrium.mit.edu/DATA/LOLA_GDR/POLAR/IMG/LDEM_60N_120M.IMG) | standard | 481.7 МБ (2 файла) | 120 м | 2009-07-13 – 2016-04-21 | 2016-09-15 | `lola` |
| [`lola-ldem-60s-120m`](https://imbrium.mit.edu/DATA/LOLA_GDR/POLAR/IMG/LDEM_60S_120M.IMG) | standard | 481.7 МБ (2 файла) | 120 м | 2009-07-13 – 2017-02-02 | 2017-06-15 | `lola` |
| [`sldem2015-59m`](https://planetarymaps.usgs.gov/mosaic/LolaKaguya_Topo/Lunar_LRO_LOLAKaguya_DEMmerge_60N60S_512ppd.tif) | full | 22.65 ГБ | 59,23 м | — | 2015-02-04 | `sldem2015` |
| [`lola-ldem-80n-20m`](https://imbrium.mit.edu/DATA/LOLA_GDR/POLAR/IMG/LDEM_80N_20M.IMG) | full | 1.85 ГБ (2 файла) | 20 м | 2009-07-13 – 2016-04-21 | 2016-09-15 | `lola` |
| [`lola-ldem-80s-20m`](https://imbrium.mit.edu/DATA/LOLA_GDR/POLAR/IMG/LDEM_80S_20M.IMG) | full | 1.85 ГБ (2 файла) | 20 м | 2009-07-13 – 2017-02-02 | 2017-06-15 | `lola` |
| [`lroc-nac-dtm-apollo`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/DATA/SDP/NAC_DTM/APOLLO11/NAC_DTM_APOLLO11.TIF) | full | 1.62 ГБ (6 файлов) | 2 м | — | 2017 | `lroc` |

Число × 0,5 м от сферы 1737,4 км. Поле `OFFSET` в метке — радиус сферы, его не прибавлять. Между следами лазера высоты интерполированы, у экватора пробелы шире. У LROC DTM своя проекция в каждом файле.

Цитаты:

- Smith, D. E., et al. (2010), Initial observations from the Lunar Orbiter Laser Altimeter (LOLA), Geophys. Res. Lett. 37, L18204, doi:10.1029/2010GL043751; LRO-L-LOLA-4-GDR-V1.0, NASA PDS
- Barker, M. K., et al. (2016), A new lunar digital elevation model from the Lunar Orbiter Laser Altimeter and SELENE Terrain Camera, Icarus 273, 346-355, doi:10.1016/j.icarus.2015.07.039
- Henriksen, M. R., et al. (2017), Extracting accurate and precise topography from LROC narrow angle camera stereo observations, Icarus 283, 122-137, doi:10.1016/j.icarus.2016.05.012; LRO-L-LROC-5-RDR-V1.0, NASA PDS

## Геология

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`usgs-geology-raster`](https://asc-astropedia.s3.us-west-2.amazonaws.com/Moon/Geology/Ancillary/unified_geologic_map_of_the_moon_raster.zip) | small | 37.0 МБ | 473,8 м | — | 2020-03-03 | `usgs-moon-geology` |
| [`usgs-geology-vector`](https://asc-astropedia.s3.us-west-2.amazonaws.com/Moon/Geology/Unified_Geologic_Map_of_the_Moon_GIS_v2.zip) | standard | 224.4 МБ | — | — | 2020-03-03 | `usgs-moon-geology` |
| [`lroc-mare`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/EXTRAS/SHAPEFILE/LROC_GLOBAL_MARE/LROC_GLOBAL_MARE_180.ZIP) | standard | 8.8 МБ (2 файла) | — | — | 2017 | `lroc` |

Карта составлена для масштаба 1:5 000 000: при сильном приближении границы условны. В растре — номера единиц, имена и цвета в `Dn_GeologicUnit_RGBcolor.csv` внутри архива.

Цитаты:

- Fortezzo, C. M., Spudis, P. D., Harrel, S. L. (2020), Release of the digital Unified Global Geologic Map of the Moon at 1:5,000,000-scale, LPSC 51, abstract 2760
- Nelson, D. M., et al. (2014), Mapping lunar maria extents and lobate scarps using LROC image products, LPSC 45, abstract 2861; LRO-L-LROC-5-RDR-V1.0, NASA PDS

## Минералы

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`lp-grs-oxides-2`](https://pds-geosciences.wustl.edu/lunar/lp-l-grs-5-elem-abundance-v1/lp_9001/data/lpgrs_high1_elem_abundance_2deg.tab) | standard | 10.0 МБ (3 файла) | 60,0 км | 1998-01-16 – … | 2012-06-15 | `lunar-prospector` |
| [`lp-iron-half`](https://pds-geosciences.wustl.edu/missions/lunarp/reduced/ironhd.dat) | small | 0.5 МБ | 15,2 км | 1998-01-16 – 1999-07-31 | 2001-12 | `lunar-prospector` |
| [`lp-titanium-2`](https://pds-geosciences.wustl.edu/missions/lunarp/reduced/titanium2d.txt) | small | 0.6 МБ | 60,0 км | 1998-01-16 – 1999-07-31 | 2002-06 | `lunar-prospector` |
| [`lroc-tio2-400m`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/DATA/SDP/WAC_TIO2/WAC_TIO2_E350N0450.IMG) | standard | 1.16 ГБ (8 файлов) | 400 м | 2010-01-21 – 2013-05-01 | 2017 | `lroc` |
| [`lucey-minerals`](https://zenodo.org/api/records/4558194/files/diviner_MI_plagioclase.tiff/content) | standard | 619.4 МБ (3 файла) | 947,6 м | — | 2021-02-23 | `lucey-2021` |

В ступени small только железо (FeO) и титан (элемент Ti, а не TiO₂: TiO₂ = Ti × 1,668) с шириной зрения прибора 45 и 150 км. Плагиоклаз, оливин и пироксен — только в standard, до 70° широты и как расчёт модели; часть долей больше 1. Пироксены там одной картой, без деления на орто- и клинопироксен. TiO₂ по WAC: меньше 2 % записано как 1, больше 15 % верить нельзя.

Цитаты:

- Prettyman, T. H., et al. (2006), Elemental composition of the lunar surface: Analysis of gamma ray spectroscopy data from Lunar Prospector, J. Geophys. Res. 111, E12007, doi:10.1029/2005JE002656; LP-L-GRS-5-ELEM-ABUNDANCE-V1.0, NASA PDS
- Lawrence, D. J., et al. (2002), Iron abundances on the lunar surface as measured by the Lunar Prospector gamma-ray and neutron spectrometers, J. Geophys. Res. 107(E12), 5130, doi:10.1029/2001JE001530
- Prettyman, T. H., et al. (2002), LPSC 33, abstract 2012; Lunar Prospector reduced data, PDS Geosciences Node
- Sato, H., et al. (2017), Lunar mare TiO2 abundances estimated from UV/Vis reflectance, Icarus 296, 216-238, doi:10.1016/j.icarus.2017.06.013; LRO-L-LROC-5-RDR-V1.0, NASA PDS
- Lucey, P. G., et al. (2021), Christiansen feature map from the Lunar Reconnaissance Orbiter Diviner Lunar Radiometer Experiment: Improved corrections and derived mineralogy, J. Geophys. Res. Planets 126, e2020JE006777, doi:10.1029/2020JE006777; doi:10.5281/zenodo.4558194

## Водяной лёд (признаки)

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`ice-favorability-n`](https://planetarymaps.usgs.gov/mosaic/Lunar_Research/IceFavorabilityIndex/Moon_IceFavorabilityIndex_90N000E_591mp.tif) | small | 4.0 МБ | 590,961 м | — | 2020 | `ice-favorability` |
| [`ice-favorability-s`](https://planetarymaps.usgs.gov/mosaic/Lunar_Research/IceFavorabilityIndex/Moon_IceFavorabilityIndex_90S000E_591mp.tif) | small | 4.0 МБ | 590,961 м | — | 2020 | `ice-favorability` |
| [`ice-shadows-south`](https://zenodo.org/api/records/4646092/files/Lemelin_et_al_2021_PSJ_south_pole_volatiles_ROIs_supp.zip/content) | small | 0.5 МБ | 280 м | — | 2021-03-29 | `lemelin-2021` |
| [`diviner-ice-depth`](https://pds-geosciences.wustl.edu/lro/urn-nasa-pds-lro_diviner_derived1/data_derived_prp/dlre_prp_north.tab) | standard | 1.21 ГБ (4 файла) | 500 м | 2009-07-05 – … | 2018-02-21 | `diviner` |

Ни один файл не показывает «здесь лёд». `ice-favorability-*` — индекс модели, где лёд мог бы сохраниться. `ice-shadows-south` — затенённые места, где M3 видел признаки льда на поверхности (Li et al. 2018), только южный полюс. `diviner-ice-depth` — расчётная глубина устойчивости льда.

Цитаты:

- Cannon, K. M., Britt, D. T. (2020), A geologic model for lunar ice deposits at mining scales, Icarus 347, 113778, doi:10.1016/j.icarus.2020.113778
- Lemelin, M., et al. (2021), Framework for coordinated efforts in the exploration of volatiles in the south polar region of the Moon, Planet. Sci. J. 2, 103, doi:10.3847/PSJ/abf3c5; doi:10.5281/zenodo.4646092
- Paige, D. A., et al. (2010), Diviner Lunar Radiometer observations of cold traps in the Moon's south polar region, Science 330, 479-482, doi:10.1126/science.1187726; LRO-L-DLRE-5-PRP-V2.0, NASA PDS

## Водород

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`lp-hydrogen-half`](https://pds-geosciences.wustl.edu/missions/lunarp/reduced/hydrogenhd.dat) | small | 0.5 МБ | 15,2 км | 1998-01-16 – 1999-07-31 | 2001-12 | `lunar-prospector` |
| [`lend-counts-half`](https://pds-geosciences.wustl.edu/lro/lro-l-lend-2-edr-v1/lrolen_0xxx/data/2011/20111211/lend_rdr_alde_20111211.dat) | standard | 26.8 МБ (6 файлов) | 15,2 км | 2011-12-11 – 2016-09-14 | 2017-02-21 | `lend` |

Выведено из потока нейтронов: косвенный признак водорода, а не воды; прибор видит около 45 км. Числа ниже нуля — шум. LEND даёт счёт нейтронов, а не ppm; его действительное разрешение в печати оспаривается.

Цитаты:

- Feldman, W. C., et al. (2001), Evidence for water ice near the lunar poles, J. Geophys. Res. 106(E10), 23231-23251, doi:10.1029/2000JE001444
- Mitrofanov, I. G., et al. (2010), Hydrogen mapping of the lunar south pole using the LRO neutron detector experiment LEND, Science 330, 483-486, doi:10.1126/science.1185696; LRO-L-LEND-4/5-V1.0, NASA PDS

## Температура

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`diviner-tbol-4`](https://pds-geosciences.wustl.edu/lro/urn-nasa-pds-lro_diviner_derived1/data_derived_gdr_l3/2010/cylindrical/img/dgdr_tbol_avg_cyl_20100606d_004_img.img) | small | 24.9 МБ (24 файлов) | 7,6 км | 2010-06-06 – 2010-12-14 | 2011-04-22 | `diviner` |
| [`diviner-local-time-half`](https://pds-geosciences.wustl.edu/lro/urn-nasa-pds-lro_diviner_derived1/data_derived_gcp/global_cumul_avg_cyl_00n10n_002.tab) | standard | 2.81 ГБ (36 файлов) | 15,2 км | 2009-07-05 – 2015-04-01 | 2016-05-27 | `diviner` |
| [`diviner-night-32`](https://pds-geosciences.wustl.edu/lro/urn-nasa-pds-lro_diviner_derived1/data_derived_gdr_l3/cylindrical/img/dgdr_st_clc_cyl_0030_032_img.img) | standard | 88.5 МБ (2 файла) | 947,6 м | 2009-07-05 – 2010-11-30 | 2011-10-01 | `diviner` |

Small — шесть дневных и шесть ночных карт 2010 года. Местное время от карты к карте сдвигается, поэтому наибольшее и наименьшее из них — «самое тёплое и холодное из увиденного за полгода», а не рекорды; есть пустые места. Настоящие полдень, полночь, максимум и минимум по местному времени — `diviner-local-time-half` в standard.

Цитаты:

- Paige, D. A., et al. (2010), Diviner Lunar Radiometer observations of cold traps in the Moon's south polar region, Science 330, 479-482, doi:10.1126/science.1187726; LRO-L-DLRE-5-GDR-V1.0, NASA PDS
- Williams, J.-P., et al. (2017), The global surface temperatures of the Moon as measured by the Diviner Lunar Radiometer Experiment, Icarus 283, 300-325, doi:10.1016/j.icarus.2016.08.012; LRO-L-DLRE-5-GCP-V1.0, NASA PDS
- Bandfield, J. L., et al. (2011), Lunar surface rock abundance and regolith fines temperatures derived from LRO Diviner Radiometer data, J. Geophys. Res. 116, E00H02, doi:10.1029/2011JE003866; LRO-L-DLRE-5-GDR-V1.0, NASA PDS

## Гравитация

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`grail-freeair-4`](https://pds-geosciences.wustl.edu/grail/grail-l-lgrs-5-rdr-v1/grail_1001/rsdmap/gggrx_0660pm_anom_l320.img) | small | 4.2 МБ (2 файла) | 7,6 км | 2012-03-01 – 2012-05-29 | 2013-09-04 | `grail` |
| [`grail-anomalies-16`](https://pds-geosciences.wustl.edu/grail/grail-l-lgrs-5-rdr-v1/grail_1001/rsdmap/gggrx_1200a_anom_l660.img) | standard | 132.7 МБ (4 файла) | 1,9 км | 2012-03-01 – 2012-12-14 | 2016-04-01 | `grail` |

Small — аномалия в свободном воздухе. Аномалия Буге — в standard, для принятой плотности 2500 кг/м³.

Цитаты:

- Zuber, M. T., et al. (2013), Gravity field of the Moon from the GRAIL mission, Science 339, 668-671, doi:10.1126/science.1231507; GRAIL-L-LGRS-5-RDR-V1.0, NASA PDS
- Goossens, S., et al. (2016), A global degree and order 1200 model of the lunar gravity field using GRAIL mission data, LPSC 47, abstract 1484; GRAIL-L-LGRS-5-RDR-V1.0, NASA PDS

## Освещённость и вечная тень

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`lola-sunlight-85n-60m`](https://imbrium.mit.edu/EXTRAS/ILLUMINATION/IMG/AVGVISIB_85N_060M_201608.IMG) | small | 51.2 МБ (2 файла) | 60 м | 2009-07-13 – 2013-07-18 | 2016-09-15 | `lola` |
| [`lola-sunlight-85s-60m`](https://imbrium.mit.edu/EXTRAS/ILLUMINATION/IMG/AVGVISIB_85S_060M_201608.IMG) | small | 51.2 МБ (2 файла) | 60 м | 2009-07-13 – 2013-07-18 | 2016-09-15 | `lola` |
| [`lola-light-65n-240m`](https://imbrium.mit.edu/EXTRAS/ILLUMINATION/IMG/AVGVISIB_65N_240M_201608.IMG) | standard | 164.9 МБ (4 файла) | 240 м | 2009-07-13 – 2013-07-18 | 2016-09-15 | `lola` |
| [`lola-light-65s-240m`](https://imbrium.mit.edu/EXTRAS/ILLUMINATION/IMG/AVGVISIB_65S_240M_201608.IMG) | standard | 164.9 МБ (4 файла) | 240 м | 2009-07-13 – 2013-07-18 | 2016-09-15 | `lola` |

Расчёт по высотам LOLA, а не наблюдение. Small — только широты больше 82,9°, вечная тень там — значение 0. От 65° — standard.

Цитаты:

- Mazarico, E., et al. (2011), Illumination conditions of the lunar polar regions using LOLA topography, Icarus 211, 1066-1081, doi:10.1016/j.icarus.2010.10.030

## Имена МАС

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`iau-names`](https://asc-planetarynames-data.s3.us-west-2.amazonaws.com/MOON_nomenclature_center_pts.zip) | small | 23.8 МБ | — | — | — | `iau-nomenclature` |

Файл пересобирается каждый день, поэтому закреплённой суммы нет: размер спрашивается у сервера, сумма запоминается при загрузке.

Цитаты:

- International Astronomical Union (IAU) Working Group for Planetary System Nomenclature, Gazetteer of Planetary Nomenclature, https://planetarynames.wr.usgs.gov

## Места посадок

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`landing-sites`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/EXTRAS/SHAPEFILE/ANTHROPOGENIC_OBJECTS/ANTHROPOGENIC_OBJECTS_180.ZIP) | small | 1.6 МБ (2 файла) | — | 1959-09-13 – 2026-08-14 | 2026-08-14 | `lroc` |

Только то, что LROC нашёл на снимках, с погрешностью для каждого места. Не найденных аппаратов в файле нет.

Цитаты:

- Wagner, R. V., et al. (2017), Coordinates of anthropogenic features on the Moon, Icarus 283, 92-103, doi:10.1016/j.icarus.2016.05.011; LRO-L-LROC-5-RDR-V1.0, NASA PDS

## Пути

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`apollo-traverses`](https://pds.lroc.im-ldi.com/data/LRO-L-LROC-5-RDR-V1.0/LROLRC_2001/EXTRAS/SHAPEFILE/APOLLO_11/APOLLO_11.ZIP) | small | 0.7 МБ (3 файла) | — | 1969-07-20 – 1971-02-06 | 2026-08-03 | `lroc` |

Пешие пути Apollo 11, 12, 14. Пути роверов — в разделе «Чего не нашлось».

Цитаты:

- LROC team, Apollo mapping data; LRO-L-LROC-5-RDR-V1.0, NASA PDS

## Эфемериды

| Продукт | Ступень | Размер | Шаг | Измерено | Выпущено | Источник |
|---|---|---:|---:|---|---|---|
| [`naif-kernels`](https://naif.jpl.nasa.gov/pub/naif/generic_kernels/spk/planets/de440s.bsp) | small | 32.9 МБ (5 файлов) | — | 1849-12-26 – 2150-01-22 | 2020-12-21 | `naif` |
| [`naif-orientation`](https://naif.jpl.nasa.gov/pub/naif/generic_kernels/pck/moon_pa_de440_200625.bpc) | small | 12.9 МБ | — | — | 2020-06-25 | `naif` |

Солнце, Земля и Луна. Орбиты аппаратов — JPL Horizons, отдельно.

Цитаты:

- Park, R. S., et al. (2021), The JPL planetary and lunar ephemerides DE440 and DE441, Astron. J. 161, 105, doi:10.3847/1538-3881/abd414; Acton, C. H. (1996), Planet. Space Sci. 44, 65-70
- Park, R. S., et al. (2021), The JPL planetary and lunar ephemerides DE440 and DE441, Astron. J. 161, 105, doi:10.3847/1538-3881/abd414

## Лицензии

| Источник | Лицензия | Подпись | Условия |
|---|---|---|---|
| `lola` | LicenseRef-NASA-PublicDomain | NASA/GSFC/MIT LOLA | <https://www.nasa.gov/nasa-brand-center/images-and-media/> |
| `lroc` | LicenseRef-LROC-PDS-PublicDomain | NASA/GSFC/Intuitive Machines | <https://lroc.im-ldi.com/about/terms> |
| `nasa-moon-kit` | LicenseRef-NASA-PublicDomain | NASA's Scientific Visualization Studio, LROC WAC | <https://www.nasa.gov/nasa-brand-center/images-and-media/> |
| `diviner` | LicenseRef-NASA-PublicDomain | NASA/UCLA Diviner | <https://www.nasa.gov/nasa-brand-center/images-and-media/> |
| `lend` | LicenseRef-NASA-PublicDomain | NASA/Roscosmos LEND | <https://www.nasa.gov/nasa-brand-center/images-and-media/> |
| `grail` | LicenseRef-NASA-PublicDomain | NASA/JPL/GSFC GRAIL | <https://www.nasa.gov/nasa-brand-center/images-and-media/> |
| `lunar-prospector` | LicenseRef-NASA-PublicDomain | NASA/LANL Lunar Prospector | <https://www.nasa.gov/nasa-brand-center/images-and-media/> |
| `usgs-lro-mosaics` | LicenseRef-USGS-PublicDomain | NASA/GSFC, USGS Astrogeology | <https://astrogeology.usgs.gov/search/map/moon_lro_lola_dem_118m> |
| `sldem2015` | LicenseRef-USGS-PublicDomain | NASA LOLA, ISAS/JAXA Kaguya, USGS Astrogeology | <https://astrogeology.usgs.gov/search/map/moon_lro_lola_selene_kaguya_tc_dem_merge_60n60s_59m> |
| `usgs-moon-geology` | CC0-1.0 | USGS Astrogeology, Fortezzo, Spudis, Harrel 2020 | <https://astrogeology.usgs.gov/search/map/unified_geologic_map_of_the_moon_1_5m_2020> |
| `iau-nomenclature` | LicenseRef-IAU-Gazetteer-PublicDomain | IAU WGPSN, USGS Astrogeology | <https://planetarynames.wr.usgs.gov/Page/FAQ> |
| `ice-favorability` | LicenseRef-USGS-NoConstraints | Cannon and Britt 2020, USGS Astrogeology | <https://astrogeology.usgs.gov/search/map/moon_ice_favorability_index_south_pole_591mp> |
| `lemelin-2021` | CC-BY-4.0 | Lemelin et al. 2021, CC BY 4.0 | <https://doi.org/10.5281/zenodo.4646092> |
| `lucey-2021` | CC-BY-4.0 | Lucey et al. 2021, CC BY 4.0 | <https://doi.org/10.5281/zenodo.4558194> |
| `naif` | LicenseRef-NAIF-Rules | NASA/JPL NAIF | <https://naif.jpl.nasa.gov/naif/rules.html> |
| `jpl-horizons` (без продукта в каталоге) | LicenseRef-NASA-PublicDomain | NASA/JPL Horizons | <https://ssd-api.jpl.nasa.gov/doc/horizons.html> |
| `nasa-tn-d-7469` (без продукта в каталоге) | LicenseRef-NASA-PublicDomain | NASA/MSFC, E. C. Smith, W. C. Mastin (1973) | <https://ntrs.nasa.gov/citations/19740003321> |
| `usgs-apollo17-haase` (без продукта в каталоге) | LicenseRef-USGS-CiteAuthors | I. Haase et al. (2018), TU Berlin, DLR, LROC Team, USGS Astrogeology | <https://astrogeology.usgs.gov/search/map/moon_apollo_17_lroc_nac_landing_site_orthomosaic_50cm> |
| `deep-space-chronicle` (без продукта в каталоге) | LicenseRef-NASA-PublicDomain | NASA History Division, A. A. Siddiqi (2002) | <https://ntrs.nasa.gov/citations/20020052429> |
| `nasa-science` (без продукта в каталоге) | LicenseRef-NASA-PublicDomain | NASA Science | <https://www.nasa.gov/nasa-brand-center/images-and-media/> |
| `apollo-by-the-numbers` (без продукта в каталоге) | LicenseRef-NASA-PublicDomain | NASA History Division, R. W. Orloff (2000) | <https://ntrs.nasa.gov/citations/20010008244> |

- Работы NASA в США не охраняются авторским правом; NASA просит указывать источник и не намекать на своё
  одобрение. Знаки NASA не использовать.
- LROC: свободны данные архива PDS. Картинки самого сайта LROC охраняются — их не брать.
- NAIF: ядра SPICE можно раздавать только неизменёнными; изменённый файл — переименовать и подписать.
- МАС: сайт справочника 28.12.2026 отдавал просроченный сертификат; права прочитаны в описании внутри самого
  архива (`metadata_nomenclature_points_MOON.xml`): «Public domain».
- JPL Horizons: на странице API отдельных условий нет, действует общее правило NASA.

## Не включено из-за прав

| Что | Почему |
|---|---|
| Мозаики минералов Kaguya MI на сайте USGS (59 м, 37,7 ГБ каждая) | на странице не названы условия; JAXA свои данные разрешает, но предупреждает о правах третьих лиц |
| NASA Moon Trek | условия использования сервиса не найдены; его слои — те же первичные продукты, что здесь |
| Таблица посадок NSSDCA | на странице нет условий; «public domain» в FAQ NSSDCA сказано только про фотогалерею; места посадок — из LROC, `deep-space-chronicle` и `apollo-by-the-numbers` |
| Beyond Earth, NASA SP-2018-4041 | в книге и на NTRS отметки о правах нет; вместо неё первое издание (2002), открытое по NTRS |

## Чего не нашлось

- **Пути Луноходов 1 и 2, Yutu, Yutu-2, Pragyan** — открытого файла координат от первоисточника нет.
- **Пути роверов Apollo 15–17** — готового слоя в архиве LROC нет. Для Apollo 15 и 16 есть таблицы отчёта
  NASA TN D-7469, для Apollo 17 — карта Haase et al. (2018); оба источника записаны в `registry`.
- **Находки льда M3 (Li et al. 2018)** сеткой — файла с лицензией нет, северный полюс не покрыт.
- **Минералы M3** — в PDS только отдельные пролёты, общей карты нет.
- **Карты максимума и минимума температуры на сайте Diviner UCLA** — у сервера неполная цепочка сертификатов;
  обходить проверку не стали.
- **Карта водорода Lawrence et al. (2022)** и **полярные карты минералов Lemelin et al. (2022)** — места загрузки не нашлось.

## Как проверяется файл

1. Размер — точно по каталогу; сумма MD5 — если её дал архив (для LROC и Zenodo — из ответа сервера или API).
2. Где архив суммы не даёт, у small в каталоге закреплён SHA-256 первой загрузки: он ловит порчу и подмену
   *после* неё, но не доказывает, что первый файл был верным.
3. У standard и full без суммы источника проверяется размер, SHA-256 запоминается в `sums.json` при загрузке.
4. Начало файла должно быть того же вида, что и имя: страница HTML вместо данных отвергается.
5. Неподходящий файл удаляется. Загрузка продолжается с места обрыва, не больше двух файлов сразу,
   User-Agent — `planetary-data-loader/1.0`.
