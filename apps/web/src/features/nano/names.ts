import type { Bounds, Language, LngLat } from '@jafari/maps';
import { CITIES, type City } from './cities';
import { slip } from './slip';
import { SUMMITS } from './summits';

/*
 * Names of the places that people ask for most, in three languages. A request is read by them at once: in any case, without capital letters
 * and with a slip of the finger. Everything else is looked for in the index.
 */

/** Countries: ISO 3166-1 alpha-2, then `ru/kk/en`; the first name of a language is what it is called by, an empty Kazakh one is the same as the Russian. */
const LANDS =
  "AD Андорра//Andorra|AE ОАЭ,Эмираты,Арабские Эмираты,Объединённые Арабские Эмираты/БАӘ,Біріккен Араб Әмірліктері/UAE,United Arab Emirates,Emirates|AF Афганистан/Ауғанстан/Afghanistan|AL Албания//Albania|AM Армения//Armenia|AO Ангола//Angola|AR Аргентина//Argentina|AT Австрия/Аустрия/Austria|AU Австралия/Аустралия/Australia|AZ Азербайджан/Әзербайжан,Әзірбайжан/Azerbaijan|BA Босния и Герцеговина,Босния/Босния және Герцеговина/Bosnia and Herzegovina,Bosnia|BB Барбадос//Barbados|BD Бангладеш//Bangladesh|BE Бельгия//Belgium|BF Буркина-Фасо//Burkina Faso|BG Болгария//Bulgaria|BH Бахрейн//Bahrain|BI Бурунди//Burundi|BJ Бенин//Benin|BN Бруней//Brunei|BO Боливия//Bolivia|BR Бразилия//Brazil|BS Багамы,Багамские острова/Багам аралдары/Bahamas|BT Бутан//Bhutan|BW Ботсвана//Botswana|BY Беларусь,Белоруссия/Беларусь/Belarus|BZ Белиз//Belize|CA Канада//Canada|CD Демократическая Республика Конго,ДР Конго/Конго Демократиялық Республикасы/DR Congo,Democratic Republic of the Congo|CF Центральноафриканская Республика,ЦАР/Орталық Африка Республикасы/Central African Republic|CG Республика Конго/Конго Республикасы/Republic of the Congo|CH Швейцария//Switzerland|CI Кот-д’Ивуар//Ivory Coast,Côte d’Ivoire|CL Чили//Chile|CM Камерун//Cameroon|CN Китай/Қытай/China|CO Колумбия//Colombia|CR Коста-Рика//Costa Rica|CU Куба//Cuba|CV Кабо-Верде//Cape Verde|CY Кипр//Cyprus|CZ Чехия//Czechia,Czech Republic|DE Германия//Germany|DJ Джибути//Djibouti|DK Дания//Denmark|DO Доминиканская Республика/Доминикан Республикасы/Dominican Republic|DZ Алжир//Algeria|EC Эквадор//Ecuador|EE Эстония//Estonia|EG Египет/Мысыр,Египет/Egypt|ER Эритрея//Eritrea|ES Испания//Spain|ET Эфиопия//Ethiopia|FI Финляндия//Finland|FJ Фиджи//Fiji|FR Франция//France|GA Габон//Gabon|GB Великобритания,Англия,Британия,Соединённое Королевство/Ұлыбритания,Англия/United Kingdom,UK,Great Britain,Britain,England|GD Гренада//Grenada|GE Грузия//Georgia|GH Гана//Ghana|GL Гренландия//Greenland|GM Гамбия//Gambia|GN Гвинея//Guinea|GQ Экваториальная Гвинея/Экваторлық Гвинея/Equatorial Guinea|GR Греция/Грекия,Греция/Greece|GT Гватемала//Guatemala|GW Гвинея-Бисау//Guinea-Bissau|GY Гайана//Guyana|HK Гонконг//Hong Kong|HN Гондурас//Honduras|HR Хорватия//Croatia|HT Гаити//Haiti|HU Венгрия//Hungary|ID Индонезия//Indonesia|IE Ирландия//Ireland|IL Израиль//Israel|IN Индия/Үндістан/India|IQ Ирак//Iraq|IR Иран//Iran|IS Исландия//Iceland|IT Италия//Italy|JM Ямайка//Jamaica|JO Иордания//Jordan|JP Япония/Жапония/Japan|KE Кения//Kenya|KG Кыргызстан,Киргизия/Қырғызстан/Kyrgyzstan|KH Камбоджа//Cambodia|KM Коморы/Комор аралдары/Comoros|KP Северная Корея,КНДР/Солтүстік Корея/North Korea|KR Южная Корея,Республика Корея,Корея/Оңтүстік Корея,Корея/South Korea,Korea|KW Кувейт//Kuwait|KZ Казахстан/Қазақстан/Kazakhstan|LA Лаос//Laos|LB Ливан//Lebanon|LI Лихтенштейн//Liechtenstein|LK Шри-Ланка//Sri Lanka|LR Либерия//Liberia|LS Лесото//Lesotho|LT Литва//Lithuania|LU Люксембург//Luxembourg|LV Латвия//Latvia|LY Ливия//Libya|MA Марокко//Morocco|MC Монако//Monaco|MD Молдова//Moldova|ME Черногория//Montenegro|MG Мадагаскар//Madagascar|MK Северная Македония,Македония/Солтүстік Македония/North Macedonia,Macedonia|ML Мали//Mali|MM Мьянма,Бирма/Мьянма/Myanmar,Burma|MN Монголия/Моңғолия/Mongolia|MR Мавритания//Mauritania|MT Мальта//Malta|MU Маврикий//Mauritius|MV Мальдивы,Мальдивские острова/Мальдив аралдары,Мальдив/Maldives|MW Малави//Malawi|MX Мексика//Mexico|MY Малайзия//Malaysia|MZ Мозамбик//Mozambique|NA Намибия//Namibia|NE Нигер//Niger|NG Нигерия//Nigeria|NI Никарагуа//Nicaragua|NL Нидерланды,Голландия/Нидерланд/Netherlands,Holland|NO Норвегия//Norway|NP Непал//Nepal|NZ Новая Зеландия/Жаңа Зеландия/New Zealand|OM Оман//Oman|PA Панама//Panama|PE Перу//Peru|PG Папуа — Новая Гвинея/Папуа — Жаңа Гвинея/Papua New Guinea|PH Филиппины/Филиппин,Филиппиндер,Филиппин аралдары/Philippines|PK Пакистан/Пәкістан/Pakistan|PL Польша//Poland|PR Пуэрто-Рико//Puerto Rico|PS Палестина//Palestine|PT Португалия//Portugal|PW Палау//Palau|PY Парагвай//Paraguay|QA Катар//Qatar|RO Румыния//Romania|RS Сербия//Serbia|RU Россия,РФ/Ресей/Russia|RW Руанда//Rwanda|SA Саудовская Аравия/Сауд Арабиясы/Saudi Arabia|SB Соломоновы острова/Соломон аралдары/Solomon Islands|SC Сейшелы,Сейшельские острова/Сейшел аралдары/Seychelles|SD Судан//Sudan|SE Швеция//Sweden|SG Сингапур//Singapore|SI Словения//Slovenia|SK Словакия//Slovakia|SL Сьерра-Леоне//Sierra Leone|SM Сан-Марино//San Marino|SN Сенегал//Senegal|SO Сомали//Somalia|SR Суринам//Suriname|SS Южный Судан/Оңтүстік Судан/South Sudan|SV Сальвадор//El Salvador|SY Сирия//Syria|SZ Эсватини,Свазиленд//Eswatini,Swaziland|TD Чад//Chad|TG Того//Togo|TH Таиланд,Тайланд/Тайланд,Таиланд/Thailand|TJ Таджикистан/Тәжікстан/Tajikistan|TL Восточный Тимор/Шығыс Тимор/East Timor,Timor-Leste|TM Туркменистан/Түрікменстан/Turkmenistan|TN Тунис//Tunisia|TO Тонга//Tonga|TR Турция/Түркия/Turkey,Türkiye|TT Тринидад и Тобаго/Тринидад және Тобаго/Trinidad and Tobago|TV Тувалу//Tuvalu|TW Тайвань//Taiwan|TZ Танзания//Tanzania|UA Украина//Ukraine|UG Уганда//Uganda|US США,Америка,Соединённые Штаты,Штаты/АҚШ,Америка/United States,USA,America,US|UY Уругвай//Uruguay|UZ Узбекистан/Өзбекстан/Uzbekistan|VA Ватикан//Vatican,Vatican City|VE Венесуэла//Venezuela|VN Вьетнам//Vietnam|VU Вануату//Vanuatu|WS Самоа//Samoa|XK Косово//Kosovo|YE Йемен//Yemen|ZA ЮАР,Южно-Африканская Республика,Южная Африка/Оңтүстік Африка Республикасы,ОАР/South Africa|ZM Замбия//Zambia|ZW Зимбабве//Zimbabwe";

export type Kind = 'continent' | 'ocean' | 'sea' | 'lake' | 'mountains' | 'desert' | 'region' | 'state' | 'islands';
/**
 * Parts of the world, which the index of settlements and objects does not have or takes for a village of the same name: their middle and
 * the frame they are seen in, `lon lat west south east north`. The frame is for the camera and for counting what lies in it, not a border.
 */
const AREAS = `
continent Европа/Еуропа/Europe 15 50 -11 35 41 71;Азия//Asia 90 38 27 -8 150 68;Африка//Africa 20 3 -18 -35 51 37;Северная Америка/Солтүстік Америка/North America -100 45 -168 12 -52 72;Южная Америка/Оңтүстік Америка/South America -60 -18 -82 -56 -34 13;Латинская Америка/Латын Америкасы/Latin America -65 -10 -117 -56 -34 32;Антарктида/Антарктида/Antarctica 0 -80 -180 -85 180 -64;Арктика//Arctic 0 80 -180 67 180 85;Океания/Мұхит аралдары/Oceania 165 -15 112 -47 180 15
ocean Атлантика,Атлантический океан/Атлант мұхиты/Atlantic,Atlantic Ocean -35 15 -75 -45 10 60;Тихий океан/Тынық мұхиты/Pacific Ocean,Pacific -160 5 -180 -45 -90 55;Индийский океан/Үнді мұхиты/Indian Ocean 78 -20 40 -45 110 20;Северный Ледовитый океан/Солтүстік Мұзды мұхит/Arctic Ocean 0 82 -180 72 180 85
sea Каспий,Каспийское море/Каспий теңізі,Каспий/Caspian Sea,Caspian 50.8 41.8 46.5 36.5 54.8 47.3;Чёрное море/Қара теңіз/Black Sea 34.5 43.2 27.4 40.9 41.8 46.7;Аральское море,Арал/Арал теңізі,Арал/Aral Sea 60.2 45.5 58 43.4 62 46.9;Азовское море/Азов теңізі/Sea of Azov 36.6 46.1 34.8 45.2 39.4 47.3;Средиземное море,Средиземноморье/Жерорта теңізі/Mediterranean Sea,Mediterranean 18 35.5 -6 30 36.5 46;Балтийское море,Балтика/Балтық теңізі/Baltic Sea 19.5 58 9.5 53.5 30 66;Северное море/Солтүстік теңіз/North Sea 3 56.5 -4 51 9 61;Красное море/Қызыл теңіз/Red Sea 38 20.5 32.4 12.5 43.5 30;Мёртвое море/Өлі теңіз/Dead Sea 35.48 31.5 35.2 31 35.7 31.9;Японское море/Жапон теңізі/Sea of Japan 135 40 127 34 142 52;Охотское море/Охот теңізі/Sea of Okhotsk 150 54 137 44 163 62;Берингово море/Беринг теңізі/Bering Sea -178 58 162 51 -157 66;Баренцево море/Баренц теңізі/Barents Sea 38 74 17 68 68 81;Карибское море,Карибы/Кариб теңізі/Caribbean Sea,Caribbean -75 15.5 -89 9 -60 23;Мексиканский залив/Мексика шығанағы/Gulf of Mexico -90 25 -98 18 -80.5 30.7;Персидский залив/Парсы шығанағы/Persian Gulf 51.5 27 47.7 23.8 56.8 30.4;Южно-Китайское море/Оңтүстік Қытай теңізі/South China Sea 114 13 103 0 121 23;Жёлтое море/Сары теңіз/Yellow Sea 123 36 118 32 127 41;Аравийское море/Араб теңізі/Arabian Sea 64 15 51 7 77 26;Бенгальский залив/Бенгал шығанағы/Bay of Bengal 88 14 80 6 95 22.5
lake Байкал,озеро Байкал/Байқал,Байқал көлі,Байкал/Baikal,Lake Baikal 107.8 53.4 103.6 51.4 110 55.9;озеро Балхаш/Балқаш көлі/Lake Balkhash 74.55 46.38 73.2 44.9 79.4 47;Иссык-Куль/Ыстықкөл/Issyk-Kul,Lake Issyk-Kul 77.3 42.45 76 42.1 78.4 42.8;Алаколь/Алакөл/Alakol 81.75 46.1 81.2 45.8 82.2 46.5;Бурабай,Боровое/Бурабай,Бұрабай/Burabay,Borovoe 70.3 53.08 70.1 52.95 70.5 53.2;озеро Виктория/Виктория көлі/Lake Victoria 33 -1 31.6 -3 34.9 0.5;Танганьика/Танганьика көлі/Tanganyika,Lake Tanganyika 29.6 -6.2 29 -8.9 31.3 -3.3;Великие озёра/Ұлы көлдер/Great Lakes -84.5 45 -92.3 41.3 -76 49;Титикака/Титикака көлі/Titicaca,Lake Titicaca -69.3 -15.8 -70.2 -16.7 -68.5 -15.2;Ладожское озеро/Ладога көлі/Lake Ladoga 31.5 60.8 29.8 59.8 33 61.8
mountains Альпы,Альпийские горы/Альпі таулары,Альпі/Alps 10 46.5 5.5 43.8 16.5 48;Гималаи/Гималай,Гималай таулары/Himalayas,Himalaya 84 28.5 73 26.5 96 36;Кавказ,Кавказские горы/Кавказ таулары,Кавказ/Caucasus 44 42.6 37.5 39.5 50 44.5;Карпаты/Карпат таулары,Карпат/Carpathians 24.5 47.5 17.5 44.5 27 50;Уральские горы,Урал/Орал таулары/Ural Mountains,Urals 59.5 58 55 51 67 69;Тянь-Шань/Тянь-Шань,Тәңіртау/Tian Shan,Tien Shan 80 42 69 39.8 95 45;Памир//Pamir,Pamirs 73 38.5 69.5 36.8 76 40;Алтай,Горный Алтай,Алтайские горы/Алтай,Алтай таулары/Altai,Altai Mountains 87.5 49.5 82 46 93 53;Заилийский Алатау/Іле Алатауы/Trans-Ili Alatau 77 43.1 75.8 42.8 78.6 43.4;Анды/Анд таулары,Анд/Andes -69 -20 -80 -55 -62 11;Скалистые горы/Жартасты таулар/Rocky Mountains,Rockies -113 46 -128 35 -103 60;Пиренеи/Пиреней таулары,Пиреней/Pyrenees 0.7 42.6 -2 41.8 3.3 43.4;Каракорум//Karakoram 76.5 35.8 73 34 79 37.2;Гиндукуш//Hindu Kush 70.5 35.8 66 33.8 74 37.5
desert Сахара,пустыня Сахара/Сахара,Сахара шөлі/Sahara,Sahara desert 10 23 -17 14 37 35;Гоби,пустыня Гоби/Гоби,Гоби шөлі/Gobi,Gobi desert 104 43 95 38.5 114 47;Каракумы/Қарақұм/Karakum 60 39.5 53.5 36.5 65.5 42.5;Кызылкум/Қызылқұм/Kyzylkum 64 42.5 60.5 40 69 45;Калахари//Kalahari 22 -23 18.5 -28 26.5 -18;Намиб//Namib 15 -23.5 11.7 -29 17 -16;Атакама//Atacama -69.3 -24 -71 -28 -67.5 -19
region Сибирь/Сібір/Siberia 96 60 60 49.5 125 74;Дальний Восток/Қиыр Шығыс/Russian Far East 140 58 119 42 180 73;Камчатка,Камчатский край/Камчатка/Kamchatka 159.5 56 155.5 50.8 165 62;Якутия,Республика Саха/Якутия/Yakutia 128 65 105 55.5 163 74;Сахалин//Sakhalin 143 50.5 141.6 45.8 144.9 54.5;Дагестан//Dagestan 47 43 45 41.1 48.7 45;Чечня/Шешенстан/Chechnya 45.7 43.4 44.8 42.4 46.7 44;Татарстан/Татарстан/Tatarstan 50.7 55.4 47.2 53.9 54.3 56.7;Башкирия,Башкортостан/Башқұртстан/Bashkortostan 56.5 54.3 53.1 51.5 60 56.6;Крым/Қырым/Crimea 34.3 45.2 32.4 44.3 36.7 46.2;Центральная Азия,Средняя Азия/Орталық Азия,Орта Азия/Central Asia 66 45 46.4 35 87.5 55.5;Ближний Восток/Таяу Шығыс/Middle East 45 29 25 12 63.5 42;Юго-Восточная Азия/Оңтүстік-Шығыс Азия/Southeast Asia 110 5 92 -11 141 28.5;Скандинавия//Scandinavia 15 64 4.5 54.5 31.5 71.3;Прибалтика,Балтия/Балтық елдері/Baltics,Baltic states 24.8 57 20.9 53.9 28.3 59.7;Балканы/Балқан,Балқан түбегі/Balkans 21 43 13.5 36.3 29 46.8;Патагония//Patagonia -70 -46 -76 -56 -62 -38;Амазония,Амазонка/Амазония,Амазонка/Amazon,Amazonia,Amazon rainforest -61 -5 -78 -16 -48 5;Тибет//Tibet 88 31.5 78.4 27 99.1 36.5;Синьцзян/Шыңжаң/Xinjiang 85 41.5 73.5 34.3 96.4 49.2;Кашмир//Kashmir 76 34.3 73 32.5 80.3 37;Бавария//Bavaria 11.5 49 8.9 47.2 13.9 50.6;Тоскана//Tuscany 11.1 43.4 9.7 42.2 12.4 44.5;Каталония//Catalonia 1.6 41.8 0.1 40.5 3.4 42.9;Андалусия//Andalusia -4.6 37.4 -7.6 36 -1.6 38.8;Шотландия//Scotland -4.2 56.8 -7.8 54.6 -0.7 60.9;Уэльс//Wales -3.7 52.3 -5.4 51.3 -2.6 53.5;Лапландия//Lapland 25 68 15 66 31 70.2;Курилы,Курильские острова/Курил аралдары,Курил/Kuril Islands,Kurils 151 46.8 145 43.3 156.8 51;Западный Казахстан,Западно-Казахстанская область/Батыс Қазақстан/West Kazakhstan 50.5 49.8 46.4 48.2 54.9 51.8;Восточный Казахстан,Восточно-Казахстанская область/Шығыс Қазақстан/East Kazakhstan 84 49 81.3 46.9 87.4 51.2;Северный Казахстан,Северо-Казахстанская область/Солтүстік Қазақстан/North Kazakhstan 69 54.2 65.9 52.2 74.1 55.5;Мангистау/Маңғыстау/Mangystau 53 43.8 50.2 41.2 56.5 45.7
state Джорджия//Georgia -83.4 32.7 -85.6 30.35 -80.8 35;Калифорния//California -119.5 37.2 -124.5 32.5 -114.1 42;Техас//Texas -99.3 31.3 -106.7 25.8 -93.5 36.5;Флорида//Florida -82.3 28.5 -87.7 24.5 -80 31;Аляска//Alaska -152 64.5 -169 54.5 -130 71.4;Гавайи,Гавайские острова/Гавай аралдары,Гавайи/Hawaii -156.5 20.3 -160.3 18.9 -154.8 22.3;Невада//Nevada -116.8 39 -120 35 -114 42;Аризона//Arizona -111.8 34.3 -114.8 31.3 -109 37;Колорадо//Colorado -105.6 39 -109.1 37 -102 41;Орегон//Oregon -120.6 44 -124.6 42 -116.5 46.3;Юта//Utah -111.7 39.3 -114.1 37 -109 42;Монтана//Montana -109.6 47 -116.1 44.4 -104 49;Луизиана//Louisiana -92 31 -94.1 28.9 -88.8 33;Оклахома//Oklahoma -97.5 35.5 -103 33.6 -94.4 37;Квебек//Quebec -71.8 52.5 -79.8 45 -57.1 62.6;Онтарио//Ontario -85.5 50 -95.2 41.7 -74.3 56.9;Квинсленд//Queensland 144.6 -22.5 138 -29.2 153.6 -10.7
islands Бали//Bali 115.1 -8.4 114.4 -8.9 115.75 -8.05;Суматра//Sumatra 101.5 -0.5 95 -6 106.1 5.7;Борнео,Калимантан/Калимантан,Борнео/Borneo 114 0.5 108.8 -4.2 119.3 7.1;Сицилия//Sicily 14.1 37.6 12.4 36.6 15.7 38.3;Сардиния//Sardinia 9 40.1 8.1 38.8 9.9 41.3;Корсика//Corsica 9.1 42.2 8.5 41.3 9.6 43.05;Крит//Crete 24.9 35.25 23.5 34.9 26.4 35.7;Родос//Rhodes 28 36.2 27.7 35.85 28.25 36.5;Санторини//Santorini 25.43 36.4 25.33 36.32 25.5 36.48;Канары,Канарские острова/Канар аралдары/Canary Islands,Canaries -15.8 28.3 -18.2 27.6 -13.4 29.45;Хоккайдо//Hokkaido 142.8 43.4 139.7 41.3 145.9 45.6;Окинава//Okinawa 127.95 26.5 127.6 26.05 128.35 26.9;Огненная Земля/Отты Жер/Tierra del Fuego -68.5 -54 -74.7 -55.7 -65 -52.4;Шпицберген//Svalbard,Spitsbergen 17 78.5 10 76.4 28 80.8;Галапагосы,Галапагосские острова/Галапагос аралдары/Galapagos,Galapagos Islands -90.7 -0.6 -92 -1.5 -89.2 0.7;остров Пасхи,Пасхи/Пасха аралы/Easter Island -109.35 -27.12 -109.47 -27.21 -109.22 -27.05`;

/** Cities and sights without a point: the index knows where they are. */
const MORE =
  'Киото//Kyoto;Нара//Nara;Иокогама//Yokohama;Кобе//Kobe;Нагасаки//Nagasaki;Чеджу//Jeju;Макао//Macau;Тайбэй//Taipei;Гуйлинь//Guilin;Пхукет//Phuket;Паттайя//Pattaya;Чиангмай//Chiang Mai;Нячанг//Nha Trang;Дананг//Da Nang;Янгон//Yangon;Вьентьян//Vientiane;Пномпень//Phnom Penh;Тхимпху//Thimphu;Агра//Agra;Варанаси//Varanasi;Гоа//Goa;Мале//Malé;Астрахань//Astrakhan;Воронеж//Voronezh;Нижний Новгород//Nizhny Novgorod;Пермь//Perm;Тюмень/Түмен/Tyumen;Томск/Томск/Tomsk;Барнаул//Barnaul;Оренбург/Орынбор/Orenburg;Саратов//Saratov;Калининград//Kaliningrad;Архангельск//Arkhangelsk;Магнитогорск//Magnitogorsk;Кемерово//Kemerovo;Новокузнецк//Novokuznetsk;Тула//Tula;Ярославль//Yaroslavl;Рязань//Ryazan;Псков//Pskov;Суздаль//Suzdal;Тольятти//Tolyatti;Ижевск//Izhevsk;Улан-Удэ//Ulan-Ude;Чита//Chita;Магадан//Magadan;Грозный//Grozny;Махачкала//Makhachkala;Симферополь//Simferopol;Севастополь//Sevastopol;Ялта//Yalta;Байконур/Байқоңыр/Baikonur;Экибастуз/Екібастұз/Ekibastuz;Риддер//Ridder;Рудный//Rudny;Темиртау/Теміртау/Temirtau;Каскелен/Қаскелең/Kaskelen;Жаркент//Zharkent;Хива/Хиуа/Khiva;Андижан/Әндіжан/Andijan;Наманган//Namangan;Мерв//Merv;Гюмри//Gyumri;Кутаиси//Kutaisi;Гянджа//Ganja;Каппадокия//Cappadocia;Бодрум//Bodrum;Аланья//Alanya;Трабзон//Trabzon;Бурса//Bursa;Конья//Konya;Газиантеп//Gaziantep;Дамаск//Damascus;Бейрут//Beirut;Амман//Amman;Тель-Авив//Tel Aviv;Хайфа//Haifa;Маскат//Muscat;Манама//Manama;Медина/Мәдине/Medina;Сана//Sanaa;Шираз//Shiraz;Луксор//Luxor;Хургада//Hurghada;Шарм-эль-Шейх//Sharm el-Sheikh;Марракеш//Marrakesh,Marrakech;Рабат//Rabat;Фес//Fez;Триполи//Tripoli;Аккра//Accra;Кампала//Kampala;Кигали//Kigali;Лусака//Lusaka;Хараре//Harare;Мапуту//Maputo;Претория//Pretoria;Виндхук//Windhoek;Антананариву//Antananarivo;Занзибар//Zanzibar;Дар-эс-Салам//Dar es Salaam;Могадишо//Mogadishu;Бамако//Bamako;Абиджан//Abidjan;Флоренция//Florence;Болонья//Bologna;Верона//Verona;Пиза//Pisa;Генуя//Genoa;Бари//Bari;Ницца//Nice;Канны//Cannes;Тулуза//Toulouse;Нант//Nantes;Гренобль//Grenoble;Шамони//Chamonix;Порту//Porto;Фару//Faro;Балхаш/Балқаш/Balkhash;Великий Новгород//Veliky Novgorod;Великие Луки//Velikiye Luki;Олимп//Mount Olympus;Доминика//Dominica;Барилоче//Bariloche;Переславль-Залесский//Pereslavl-Zalessky;Сергиев Посад//Sergiyev Posad;Углич//Uglich;Шу,Чу/Шу/Shu;Аксу-Жабаглы/Ақсу-Жабағлы,Ақсу-Жабағылы/Aksu-Zhabagly;Рорайма//Mount Roraima;Пунта-Аренас//Punta Arenas;Ханты-Мансийск//Khanty-Mansiysk;Шерегеш//Sheregesh;Арарат//Mount Ararat;Тасмания//Tasmania;Кировоград,Кропивницкий//Kropyvnytskyi;Орёл//Oryol;Владимир//Vladimir;Казбек//Kazbek;Монблан//Mont Blanc;Чогори,К2/К2/K2;Бен-Невис//Ben Nevis;Сноудон//Snowdon;Столовая гора//Table Mountain;Большой Барьерный риф/Үлкен тосқауыл рифі/Great Barrier Reef;Сантьяго-де-Компостела//Santiago de Compostela;Британская Колумбия//British Columbia;Порт-о-Пренс//Port-au-Prince;Джунгарские ворота/Жетісу қақпасы/Dzungarian Gate;Маркаколь/Марқакөл/Markakol;Зайсан/Зайсан/Zaysan;Конго//Congo;Гранада//Granada;Малага//Málaga;Аликанте//Alicante;Сарагоса//Zaragoza;Ибица//Ibiza;Толедо//Toledo;Берн//Bern;Базель//Basel;Люцерн//Lucerne;Лозанна//Lausanne;Зальцбург//Salzburg;Инсбрук//Innsbruck;Грац//Graz;Братислава//Bratislava;Любляна//Ljubljana;Загреб//Zagreb;Дубровник//Dubrovnik;Сплит//Split;Сараево//Sarajevo;Скопье//Skopje;Тирана//Tirana;Подгорица//Podgorica;Котор//Kotor;Варна//Varna;Бургас//Burgas;Клуж//Cluj;Кишинёв//Chișinău;Салоники//Thessaloniki;Гданьск//Gdansk;Вроцлав//Wrocław;Познань//Poznan;Брно//Brno;Лейпциг//Leipzig;Штутгарт//Stuttgart;Дюссельдорф//Düsseldorf;Бремен//Bremen;Ганновер//Hannover;Нюрнберг//Nuremberg;Роттердам//Rotterdam;Гаага//The Hague,Hague;Антверпен//Antwerp;Брюгге//Bruges;Гент//Ghent;Гётеборг//Gothenburg;Мальмё//Malmö;Берген//Bergen;Тронхейм//Trondheim;Тампере//Tampere;Турку//Turku;Рованиеми//Rovaniemi;Каунас//Kaunas;Клайпеда//Klaipeda;Юрмала//Jurmala;Тарту//Tartu;Ливерпуль//Liverpool;Лидс//Leeds;Глазго//Glasgow;Бристоль//Bristol;Оксфорд//Oxford;Кембридж//Cambridge;Йорк//York;Корк//Cork;Голуэй//Galway;Днепр//Dnipro;Гомель//Gomel;Брест//Brest;Гродно//Grodno;Лас-Вегас//Las Vegas,Vegas;Сан-Диего//San Diego;Даллас//Dallas;Остин//Austin;Атланта//Atlanta;Филадельфия//Philadelphia;Новый Орлеан//New Orleans;Детройт//Detroit;Солт-Лейк-Сити//Salt Lake City;Портленд//Portland;Орландо//Orlando;Нэшвилл//Nashville;Канзас-Сити//Kansas City;Квебек-Сити//Quebec City;Эдмонтон//Edmonton;Канкун//Cancún;Акапулько//Acapulco;Панама-Сити//Panama City;Сан-Хосе//San José;Санто-Доминго//Santo Domingo;Кингстон//Kingston;Кито//Quito;Ла-Пас//La Paz;Сукре//Sucre;Куско//Cusco;Асунсьон//Asunción;Монтевидео//Montevideo;Медельин//Medellín;Вальпараисо//Valparaíso;Мендоса//Mendoza;Крайстчерч//Christchurch;Квинстаун//Queenstown;Кэрнс//Cairns;Джуно//Juneau;Этна//Etna,Mount Etna;Везувий//Vesuvius,Mount Vesuvius;Кракатау//Krakatoa,Krakatau;Мауна-Лоа//Mauna Loa;Килауэа//Kilauea;Йеллоустон//Yellowstone;Попокатепетль//Popocatepetl,Popocatépetl;Большой каньон,Гранд-Каньон/Үлкен каньон/Grand Canyon;Мачу-Пикчу//Machu Picchu;Чарынский каньон,Чарын/Шарын шатқалы,Шарын/Charyn Canyon;Кольсай/Көлсай/Kolsai;Каинды/Қайыңды/Kaindy;Медео//Medeu,Medeo;Шымбулак/Шымбұлақ/Shymbulak;Ниагара,Ниагарский водопад/Ниагара сарқырамасы/Niagara,Niagara Falls;Нил//Nile;Волга/Еділ/Volga;Иртыш/Ертіс/Irtysh;Сырдарья/Сырдария/Syr Darya;Амударья/Амудария/Amu Darya;Янцзы//Yangtze;Дунай//Danube;Ганг//Ganges;Миссисипи//Mississippi;мыс Канаверал,Канаверал//Cape Canaveral,Canaveral';

export interface Named {
  names: Record<Language, readonly string[]>;
  /** `null`: only its name is known, the index has the rest. */
  at: LngLat | null;
  /** What it is seen in; not a border. */
  bounds: Bounds | null;
  is: 'land' | 'city' | 'sight' | Kind;
  /** Of a country: two letters. */
  code?: string;
  city?: City;
  /** A point on the ground and not a city: named by the user, in "Places", where it hides whatever else is called so, or a landmark. */
  own?: boolean;
  /** The city of a landmark, by its Russian name. */
  inside?: string;
}

/** What people go to see in a city, where it stands and which city it is in: the index has copies of the famous ones all over the world. */
const LANDMARKS =
  'Эйфелева башня/Эйфель мұнарасы/Eiffel Tower>Париж 2.2945 48.8583;Лувр//Louvre>Париж 2.3376 48.8606;Нотр-Дам,Собор Парижской Богоматери//Notre-Dame,Notre Dame>Париж 2.3499 48.853;Триумфальная арка в Париже//Arc de Triomphe>Париж 2.295 48.8738;Биг-Бен//Big Ben>Лондон -0.1246 51.5007;Букингемский дворец/Букингем сарайы/Buckingham Palace>Лондон -0.1419 51.5014;Тауэрский мост//Tower Bridge>Лондон -0.0754 51.5055;' +
  'Колизей//Colosseum,Coliseum>Рим 12.4922 41.8902;Саграда Фамилия//Sagrada Familia>Барселона 2.1744 41.4036;Акрополь//Acropolis,Parthenon>Афины 23.7265 37.9715;Бранденбургские ворота/Бранденбург қақпасы/Brandenburg Gate>Берлин 13.3777 52.5163;Красная площадь/Қызыл алаң/Red Square>Москва 37.6208 55.7539;Московский Кремль/Мәскеу Кремлі/Moscow Kremlin>Москва 37.6175 55.752;Эрмитаж//Hermitage Museum>Санкт-Петербург 30.3146 59.9398;' +
  'Статуя Свободы,Статуя свободы/Бостандық мүсіні/Statue of Liberty>Нью-Йорк -74.0445 40.6892;Таймс-сквер//Times Square>Нью-Йорк -73.9855 40.758;Мост Золотые Ворота//Golden Gate Bridge,Golden Gate>Сан-Франциско -122.4783 37.8199;Статуя Христа-Искупителя,Христос-Искупитель//Christ the Redeemer>Рио-де-Жанейро -43.2105 -22.9519;Сиднейский оперный театр/Сидней опера театры/Sydney Opera House>Сидней 151.2153 -33.8568;' +
  'Бурдж-Халифа//Burj Khalifa>Дубай 55.2744 25.1972;Голубая мечеть/Көк мешіт/Blue Mosque>Стамбул 28.9768 41.0054;Айя-София/Әйя София/Hagia Sophia>Стамбул 28.98 41.0086;Байтерек/Бәйтерек/Baiterek,Bayterek>Астана 71.4304 51.1283;Хан Шатыр/Хан Шатыр/Khan Shatyr>Астана 71.4037 51.1325;Тадж-Махал/Тәж-Махал/Taj Mahal>Агра 78.0421 27.1751;Запретный город//Forbidden City>Пекин 116.3972 39.9169;Регистан//Registan>Самарканд 66.9749 39.6547';

/** The towns of Kazakhstan and the larger ones of Russia, that are mostly typed in small letters. */
const TOWNS =
  'Акколь/Ақкөл/Akkol;Аксай/Ақсай/Aksai;Аксу/Ақсу/Aksu;Алатау//Alatau;Аркалык/Арқалық/Arkalyk;Арысь,Арыс/Арыс/Arys;Атбасар//Atbasar;Аягоз/Аягөз/Ayagoz;Булаево/Булаев/Bulaev;Державинск/Державин/Derzhavinsk;Ерейментау//Ereymentaw;' +
  'Есик/Есік/Esik;Есиль/Есіл/Esil;Жанаозен/Жаңаөзен/Zhanaozen;Жанатас/Жаңатас/Zhanatas;Жетысай/Жетісай/Zhetysay;Житикара/Жітіқара/Zhitikara;Казалинск,Казалы/Қазалы/Kazaly;Кандыагаш/Қандыағаш/Kandyagash;Каражал/Қаражал/Karazhal;' +
  'Каратау/Қаратау/Karatau;Каркаралинск,Каркаралы/Қарқаралы/Karkaraly;Кентау//Kentau;Косшы/Қосшы/Kosshy;Кулсары,Кульсары/Құлсары/Kulsary;Курчатов//Kurchatov;Ленгер//Lenger;Лисаковск/Лисаков/Lisakovsk;Макинск//Makinsk;' +
  'Мамлютка/Мамлют/Mamlyut;Приозёрск,Приозерск/Приозер/Priozersk;Сарань/Саран/Saran;Сарканд,Саркан/Сарқан/Sarkand;Сарыагаш/Сарыағаш/Saryagash;Сатпаев,Сатбаев/Сәтбаев/Satbayev;Сергеевка/Сергеев/Sergeyevka;Степногорск//Stepnogorsk;' +
  'Степняк//Stepnyak;Тайынша//Taiynsha;Текели/Текелі/Tekeli;Тобыл//Tobyl;Уральск/Орал/Oral;Ушарал,Учарал/Үшарал/Usharal;Уштобе/Үштөбе/Ushtobe;Форт-Шевченко//Fort-Shevchenko;Хромтау//Khromtau;Чардара,Шардара/Шардара/Shardara;' +
  'Шалкар/Шалқар/Shalkar;Шахтинск//Shakhtinsk;Шемонаиха//Shemonaikha;Щучинск,Щучье//Shchuchinsk;Эмба/Ембі/Emba;Кордай/Қордай/Korday;Мерке/Меркі/Merki;Сарыозек/Сарыөзек/Saryozek;Отеген Батыр/Өтеген батыр/Otegen Batyr;' +
  'Узынагаш/Ұзынағаш/Uzynagash;Чунджа/Шонжы/Shonzhy;Кеген//Kegen;Нарынкол/Нарынқол/Narynkol;Карабалык/Қарабалық/Karabalyk;Федоровка/Федоров/Fyodorovka;Аксукент/Ақсукент/Aksukent;Созак,Сузак/Созақ/Sozak;' +
  'Шолаккорган/Шолаққорған/Sholakkorgan;Шиели/Шиелі/Shieli;Жанакорган/Жаңақорған/Zhanakorgan;Жосалы//Zhosaly;Айтеке-Би/Әйтеке би/Ayteke Bi;Бейнеу//Beineu;Шетпе//Shetpe;Курык/Құрық/Kuryk;Макат/Мақат/Maqat;Доссор//Dossor;' +
  'Казталовка/Казталов/Kaztalovka;Чапаево/Чапаев/Chapayevo;Актогай/Ақтоғай/Aktogay;Аксуат/Ақсуат/Aqsuat;Урджар/Үржар/Urzhar;Маканчи/Мақаншы/Makanchi;Курчум/Күршім/Kurchum;Кокпекты/Көкпекті/Kokpekty;Осакаровка/Осакаров/Osakarovka;' +
  'Ботакара/Ботақара/Botakara;Улытау/Ұлытау/Ulytau;Аксу-Аюлы/Ақсу-Аюлы/Aksu-Ayuly;Жанаарка/Жаңаарқа/Zhanaarka;Коргалжын/Қорғалжын/Korgalzhyn;Аршалы//Arshaly;Шортанды//Shortandy;Зеренда/Зеренді/Zerendi;' +
  'Володаровка,Саумалколь/Саумалкөл/Saumalkol;Пресновка//Presnovka;Липецк//Lipetsk;Череповец//Cherepovets;Ставрополь//Stavropol;Белгород//Belgorod;Курск//Kursk;Брянск//Bryansk;Калуга//Kaluga;Смоленск//Smolensk;Тверь//Tver;' +
  'Кострома//Kostroma;Иваново//Ivanovo;Рыбинск//Rybinsk;Вологда//Vologda;Петрозаводск//Petrozavodsk;Сыктывкар//Syktyvkar;Киров//Kirov;Пенза//Penza;Саранск//Saransk;Ульяновск//Ulyanovsk;Чебоксары//Cheboksary;Йошкар-Ола//Yoshkar-Ola;' +
  'Орск//Orsk;Курган//Kurgan;Тобольск//Tobolsk;Сургут//Surgut;Нижневартовск//Nizhnevartovsk;Бийск//Biysk;Горно-Алтайск//Gorno-Altaysk;Абакан//Abakan;Братск//Bratsk;Ангарск//Angarsk;Благовещенск//Blagoveshchensk;Находка//Nakhodka;' +
  'Южно-Сахалинск//Yuzhno-Sakhalinsk;Тамбов//Tambov;Энгельс//Engels;Балаково//Balakovo;Элиста//Elista;Новороссийск//Novorossiysk;Майкоп//Maykop;Анапа//Anapa;Геленджик//Gelendzhik;Пятигорск//Pyatigorsk;Кисловодск//Kislovodsk;' +
  'Нальчик//Nalchik;Владикавказ//Vladikavkaz;Дербент//Derbent;Таганрог//Taganrog;Выборг//Vyborg;Петергоф//Petergof;Гатчина//Gatchina;Коломна//Kolomna;Серпухов//Serpukhov;Подольск//Podolsk;Химки//Khimki;Мытищи//Mytishchi;' +
  'Набережные Челны//Naberezhnye Chelny;Нижнекамск//Nizhnekamsk;Альметьевск//Almetyevsk;Стерлитамак//Sterlitamak;Салават//Salavat;Салехард//Salekhard;Воркута//Vorkuta;Ухта//Ukhta;Анадырь//Anadyr';

const split = (s: string) => {
  const [ru, kk, en] = s.split('/').map((x) => x.split(',')) as [string[], string[], string[]];
  return { ru, kk: kk[0] ? kk : ru, en };
};
export const NAMED: readonly Named[] = [
  ...LANDS.split('|').map((s): Named => ({ names: split(s.slice(3)), at: null, bounds: null, is: 'land', code: s.slice(0, 2) })),
  ...AREAS.trim().split('\n').flatMap((line) => {
    const kind = /^\w+/.exec(line)![0] as Kind;
    return line.slice(kind.length + 1).split(';').map((s): Named => {
      const [, names, numbers] = /^(.*?)((?: -?[\d.]+){6})$/.exec(s)!;
      const [lon, lat, w, south, e, n] = numbers!.trim().split(' ').map(Number) as [number, number, number, number, number, number];
      return { names: split(names!), at: [lon, lat], bounds: [w, south, e, n], is: kind };
    });
  }),
  ...CITIES.map((c): Named => ({ names: { ru: [c.names.ru], kk: [c.names.kk], en: [c.names.en] }, at: c.at, bounds: null, is: 'city', city: c })),
  // They are looked for by their own table; here only their names count.
  ...SUMMITS.map((s): Named => ({ names: { ru: [s.names.ru], kk: [s.names.kk], en: [s.names.en] }, at: null, bounds: null, is: 'sight' })),
  ...LANDMARKS.split(';').map((s): Named => {
    const [names, inside, lon, lat] = /^(.*)>(.+) (-?[\d.]+) (-?[\d.]+)$/.exec(s)!.slice(1) as [string, string, string, string];
    return { names: split(names), at: [Number(lon), Number(lat)], bounds: null, is: 'sight', own: true, inside };
  }),
  ...`${MORE};${TOWNS}`.split(';').map((s): Named => ({ names: split(s), at: null, bounds: null, is: 'sight' })),
];
/** What else people call them; the value is one of the names above. */
const CALLED: Record<string, string> = {
  орла: 'Орёл', орле: 'Орёл', питер: 'Санкт-Петербург', спб: 'Санкт-Петербург', петербург: 'Санкт-Петербург', 'st petersburg': 'Saint Petersburg', мск: 'Москва', екб: 'Екатеринбург', екат: 'Екатеринбург', нск: 'Новосибирск', 'нижний': 'Нижний Новгород',
  'алма ата': 'Алматы', 'нур султан': 'Астана', 'нұр сұлтан': 'Астана', целиноград: 'Астана', семипалатинск: 'Семей', nyc: 'New York', 'new york city': 'New York', la: 'Los Angeles', sf: 'San Francisco', киото: 'Киото', пхенчхан: 'Пхеньян',
  кельн: 'Кёльн', франкфурт: 'Франкфурт-на-Майне', ростов: 'Ростов-на-Дону', стамбул: 'Стамбул', анталия: 'Анталья', 'сан паоло': 'Сан-Паулу', 'сан пауло': 'Сан-Паулу', 'рио': 'Рио-де-Жанейро', rio: 'Rio de Janeiro', 'лос анжелес': 'Лос-Анджелес', вегас: 'Лас-Вегас',
  kiev: 'Kyiv', odessa: 'Odesa', bangalore: 'Bengaluru', calcutta: 'Kolkata', bombay: 'Mumbai', saigon: 'Ho Chi Minh City', сайгон: 'Хошимин', 'ulan bator': 'Ulaanbaatar', 'cologne': 'Cologne', самарқан: 'Самарқанд', turkestan: 'Turkistan', 'ust kamenogorsk': 'Oskemen', uralsk: 'Oral', petropavlovsk: 'Petropavl',
  копенгагин: 'Копенгаген', джомолунгма: 'Эверест', фудзияма: 'Фудзи', 'mount everest': 'Everest', 'mount fuji': 'Fuji', 'mont blanc': 'Mont Blanc', 'мон блан': 'Монблан', 'иссык куль': 'Иссык-Куль', 'абу даби': 'Абу-Даби', тайвань: 'Тайвань', шарджа: 'ОАЭ',
};

/** One spelling for what is written in many: without Kazakh letters, accents and hyphens. */
const FOLD: Record<string, string> = { ё: 'е', ә: 'а', ғ: 'г', қ: 'к', ң: 'н', ө: 'о', ұ: 'у', ү: 'у', һ: 'х', і: 'и' };
export const fold = (s: string) => s.toLowerCase().normalize('NFC').replace(/[ёәғқңөұүһі]/g, (c) => FOLD[c]!).normalize('NFD').replace(/(?<=[a-z])[\u0300-\u036f]+/g, '').normalize('NFC').replace(/ı/g, 'i').replace(/ø/g, 'o').replace(/ł/g, 'l').replace(/ß/g, 'ss');

/** Everything a word may be when its ending is taken off, the word itself first. */
const RU: readonly [RegExp, readonly string[]][] = [
  [/у$/, ['а', '']], [/ю$/, ['я', 'ь', 'й', 'е']], [/(?<=[а-я]{3})ц[аеу]$/, ['ец']], [/е$/, ['а', '', 'я', 'й', 'ь']], [/и$/, ['я', 'ь', 'а', 'й']], [/ы$/, ['а', '']], [/а$/, ['']], [/я$/, ['й', 'ь', 'е']], [/ой$/, ['а', 'ая']], [/ей$/, ['я', 'а', 'яя']], [/ом$/, ['']], [/ем$/, ['ь', 'й', '', 'е']],
  [/ью$/, ['ь']], [/ах$/, ['ы', 'и', 'а']], [/ях$/, ['и', 'я']], [/ам$/, ['ы', 'и']], [/ям$/, ['и']], [/ами$/, ['ы', 'и']], [/ями$/, ['и']], [/ов$/, ['ы', 'и', 'а']], [/ев$/, ['и']], [/(?<=[лмнп])$/, ['ы']], [/(?<=[ь])$/, []], [/ь?$/, ['и']],
  [/ую$/, ['ая']], [/юю$/, ['яя']], [/(?:ого|ому|ом|ым)$/, ['ый', 'ое', 'ий', 'ой']], [/(?:его|ему|ем|им)$/, ['ий', 'ее', 'ое']], [/их$/, ['ие']], [/ых$/, ['ые']], [/(?:ими)$/, ['ие']], [/(?:ыми)$/, ['ые']],
];
/** Longest first; a possessive has an `н` before it: "теңізінде". */
const KK = /(?:лардын|лердин|(?:н?[дт][аеы]|н[аеы])[гк]?[ыи]?|[дтн][ыи]н|[дт]а?е?н|н[ае]н|[гк][ае]|н[ае]|[дтн]ик[ие]?|нин|[дтн][ыи]|н|[мбп]ен|[дт][ае]г[ыи](?:н[ыи]?)?)$/;
export type Role = 'from' | 'to' | 'with' | null;
const ABLATIVE = /[дтн][ае]н$/;
const DATIVE = /(?:[гк][ае]|н[ае])$/;
const TOGETHER = /[мбп]ен$/;
export function bases(word: string): string[] {
  const out = [word];
  if (/^[a-z'’]+$/.test(word)) {
    const own = word.replace(/['’]s?$/, '');
    return own === word ? out : [word, own];
  }
  // "Алматыдамын": I am in Almaty.
  const here = word.replace(/(?<=[дт][ае])(?:м[ыи][нз]|с[ыи][нз])$/, '');
  if (here !== word) return [word, ...bases(here)];
  const add = (s: string) => s.length > 2 && !out.includes(s) && out.push(s);
  const bare = KK.exec(word)?.[0];
  if (bare) for (let i = 0; i < bare.length; i++) if (KK.exec(word.slice(word.length - bare.length + i))?.[0] === word.slice(word.length - bare.length + i)) add(word.slice(0, word.length - bare.length + i));
  for (const [end, to] of RU) if (end.test(word)) for (const x of to) add(word.replace(end, x));
  return out;
}

interface Entry {
  of: Named;
  name: string;
  words: readonly string[];
}
const wordsOf = (name: string) => fold(name).split(/[^\p{L}\p{N}]+/u).filter(Boolean);
let index: { by: Map<string, Entry[]>; whole: Map<string, Entry>; long: Entry[] } | null = null;
function indexed() {
  if (index) return index;
  const by = new Map<string, Entry[]>();
  const whole = new Map<string, Entry>();
  const put = (of: Named, name: string, said = name) => {
    const words = wordsOf(said);
    const key = words.join(' ');
    // The first one that has a name keeps it: Algeria before its capital in Russian.
    if (!words.length || whole.has(key)) return;
    const e: Entry = { of, name, words };
    whole.set(key, e);
    by.set(words[0]!, [...(by.get(words[0]!) ?? []), e]);
  };
  for (const of of NAMED) for (const list of [of.names.ru, of.names.kk, of.names.en]) for (const n of list) put(of, n);
  for (const [said, name] of Object.entries(CALLED)) {
    const e = whole.get(wordsOf(name).join(' '));
    if (e) put(e.of, e.name, said);
  }
  for (const l of by.values()) l.sort((a, b) => b.words.length - a.words.length);
  return (index = { by, whole, long: [...whole.values()].filter((e) => e.words.length === 1 && e.words[0]!.length > 5) });
}

/** These are also plain words: they are names only when they are written so. */
const PLAIN = new Set(['шу', 'чу', 'косшы', 'находка', 'находки', 'находке', 'курган', 'степняк', 'сарань', 'макат', 'кеген', 'киров', 'олимп', 'орел', 'орла', 'орле', 'владимир', 'владимира', 'того', 'мали', 'чад', 'нара', 'нары', 'орал', 'урал', 'бари', 'гоа', 'нант', 'фес', 'гент', 'фару', 'берн', 'корк', 'сана', 'перу', 'уфа', 'йорк', 'рио', 'нил', 'медина', 'семей', 'иран', 'рим', 'пермь', 'тула', 'чита', 'мале', 'нижний', 'nice', 'split', 'cork', 'bath', 'chad', 'la', 'sf', 'us', 'fez', 'goa', 'bari', 'bern', 'york', 'jordan', 'oral', 'agra', 'nara', 'lima', 'amazon', 'america', 'bruges', 'perm', 'mali', 'togo', 'georgia', 'victoria']);
/** They are names in any case when the word stands as it is and is long enough or well known. */
const SAFE = new Set(['рим', 'перу', 'иран', 'пермь', 'урал', 'уфа', 'тула', 'чита', 'нил', 'семей', 'lima', 'agra', 'goa', 'jordan', 'georgia', 'victoria', 'america', 'amazon', 'mali', 'гоа', 'perm', 'берн', 'bern', 'york', 'йорк', 'togo', 'рио']);

/** Plain words that look like a name with an ending, found by reading all texts of the application and its documents. */
const WORDS = /^(?:ангел\S*|қосшы|косшы|ақша\S*|акша\S*|спартак\S*|тұрған\S*|турган\S*|орбит\S*|қаланы\S*|бәр[іи]\S*|қалад\S*|қалған|қатад\S*|қатар\S*|мақсат\S*|түрін\S*|мәлімет\S*|мәнін\S*|берген(?!а$|е$|у$|ом$)\S*|алмады|алатын\S*|ғана|самое|самоа?м|врем[её]н\S*|котор\S*|аралы\S*|тарту\S*|төмен\S*|басқан\S*|батқан\S*|байқа[пу]\S*|баған\S*|машин\S*|грязн\S*|грузов|грузом|грузит|қара(?:ған|ғанда|йды|у)|қанша\S*|астына|медиан\S*|медина|median|дольше|больш\S*|пользу|нужн\S*|нижн(?:его|ему|ем|ее|ей)|дель|делит\S*|делал\S*|сочини\S*|далаға|балам\S*|каков\S*|экватор\S*|equator|мост\S*|канал\S*|порту|октав\S*|inland|german|мили|маленьк\S*|пари|парим|лидер\S*|варя|нарядн\S*|болон\S*|банк\S*|венок)$/i;

export interface Spotted {
  /** As the map calls it in the language of the request. */
  name: string;
  of: Named;
  /** In the text. */
  start: number;
  end: number;
  /** By its ending or the word before it. */
  role: Role;
}
interface Token {
  text: string;
  start: number;
  end: number;
  low: string;
}
const tokensOf = (text: string): Token[] => [...text.matchAll(/[\p{L}\p{N}]+(?:['’]\p{L}+)?/gu)].map((m) => ({ text: m[0], start: m.index, end: m.index + m[0].length, low: fold(m[0]) }));

/** The same place is written in different ways: "Ақтөбе" and "Актобе". The one that is nearest to what was typed is kept, then the one of the language. */
function spelt(e: Entry, text: string, kazakh: boolean): string {
  const key = e.words.join(' ');
  let best = e.name;
  let most = -1;
  for (const lang of ['ru', 'kk', 'en'] as const)
    for (const n of e.of.names[lang]) {
      const own = wordsOf(n).join(' ');
      if (own !== key && (own.length !== key.length || own.slice(0, 4) !== key.slice(0, 4))) continue;
      const [a, b] = [n.toLowerCase(), text.toLowerCase()];
      const same = [...a].filter((c, i) => b[i] === c).length;
      const by = same * 2 + (lang === 'kk' && kazakh ? 1 : 0);
      if (by > most) [best, most] = [n, by];
    }
  return best;
}
/** Known places in the order they stand. Longer names go first: "Южная Корея" is not "Корея". */
export function spot(text: string): Spotted[] {
  const own = spotOwn(text);
  const out = [...own, ...spotNames(text).filter((p) => !own.some((o) => o.start < p.end && o.end > p.start))];
  // "Ростовской области", "Абай облысының": the region and not its town.
  const add = (name: string, start: number, end: number) => {
    const i = out.findIndex((p) => p.start < end && p.end > start);
    const own = { name, of: { names: { ru: [name], kk: [name], en: [name] }, at: null, bounds: null, is: 'region' as const }, start, end, role: null };
    if (i >= 0) out.splice(i, 1, own);
    else out.push(own);
  };
  for (const m of text.matchAll(/(?<![\p{L}-])([\p{L}-]{3,}?[сц]к)(?:ая|ой|ую|ий|ого|ом|ому)\s+(област|кра[йяюе])(?:\p{L}*)/giu)) add(`${m[1]![0]!.toUpperCase()}${m[1]!.slice(1)}${/^о/i.test(m[2]!) ? 'ая область' : 'ий край'}`, m.index, m.index + m[0].length);
  for (const m of text.matchAll(/(?<![\p{L}-])(\p{Lu}[\p{L}-]+)\s+облыс(\p{L}*)/gu)) if (!/^(?:Батыс|Шығыс|Солтүстік|Оңтүстік)/.test(m[1]!)) add(`${m[1]} облысы`, m.index, m.index + m[0].length);
  // "mount rainier", also when nobody has told of it.
  for (const m of text.matchAll(/(?<!\p{L})(?:mount|mt\.?)\s+(?!of |of$)(\p{L}{3,})/giu)) if (!out.some((p) => p.start < m.index + m[0].length && p.end > m.index)) add(`Mount ${m[1]![0]!.toUpperCase()}${m[1]!.slice(1)}`, m.index, m.index + m[0].length);
  out.sort((a, b) => a.start - b.start);
  // "Tower Bridge, London", "Париждегі Эйфель мұнарасы": one place.
  for (let i = out.length - 1; i > 0; i--) {
    const [a, b] = [out[i - 1]!, out[i]!];
    const sight = a.of.inside && b.of.names.ru.includes(a.of.inside) ? a : b.of.inside && a.of.names.ru.includes(b.of.inside) ? b : null;
    if (sight && /^\s*,?\s*(?:(?:в|во|in)\s+)?$/i.test(text.slice(a.end, b.start))) out.splice(i - 1, 2, { ...sight, start: a.start, end: b.end });
  }
  return out;
}
function spotNames(text: string): Spotted[] {
  const { by } = indexed();
  const tokens = tokensOf(text);
  const out: Spotted[] = [];
  const small = text === text.toLowerCase();
  const kazakh = /[әғқңөұүһі]/i.test(text);
  for (let i = 0; i < tokens.length; i++) {
    if ((!i || tokens[i]!.text === tokens[i]!.text.toLowerCase()) && WORDS.test(tokens[i]!.text)) continue;
    let best: { e: Entry; n: number; off: number } | null = null;
    for (const [off, base] of bases(tokens[i]!.low).entries())
      for (const e of by.get(base) ?? []) {
        const n = e.words.length;
        if (best && (n < best.n || (n === best.n && off >= best.off))) continue;
        if (n > 1 && !e.words.slice(1).every((w, k) => tokens[i + 1 + k] && bases(tokens[i + 1 + k]!.low).includes(w))) continue;
        const after = i > 0 && /^(?:to|from|in)$/.test(tokens[i - 1]!.low);
        // "Рима" is Rome, "того" is not Togo.
        if (n === 1 && PLAIN.has(base) && !(after && /^(?:split|nice|cork|bath|chad|bari|bruges|perm)$/.test(base)) && tokens[i]!.text === tokens[i]!.low && !(small && off === 0 && SAFE.has(base)) && !(SAFE.has(base) && base.length > 2 && off > 0 && !/^(нил|семей|чита|тула|урал)$/.test(base)) && !(/^(?:орал|семей)$/.test(base) && /^(?:оралда|оралдан|оралга|семейде|семейден|семейге)$/.test(tokens[i]!.low))) continue;
        best = { e, n, off };
      }
    if (!best) continue;
    const last = tokens[i + best.n - 1]!;
    const before = tokens[i - 1]?.low;
    // "Mount Kenya" is not the country.
    // … and "the mountains of France" are not a mountain that is called so.
    if (best.e.of.is === 'land' && /^(?:mount|mt|гор[аыуе])$/.test(before ?? '') && (before !== 'горы' || !best.off)) {
      const name = `${tokens[i - 1]!.text[0]!.toUpperCase()}${tokens[i - 1]!.text.slice(1)} ${best.e.name}`;
      out.push({ name, of: { ...best.e.of, names: { ru: [name], kk: [name], en: [name] }, is: 'sight', code: undefined }, start: tokens[i - 1]!.start, end: last.end, role: null });
      continue;
    }
    const own = last.low !== best.e.words.at(-1) && /[а-я]/.test(last.low);
    const role: Role = (before && /^(?:из|от|from)$/.test(before)) || /[дт][ае]м[ыи][нз]$/.test(last.low) || /(?:^|\s)(?:я|мы|i['’]?m|i am|we are|we['’]re)\s+(?:сейчас |now )?(?:в|во|на|in|at)\s+$/i.test(text.slice(0, tokens[i]!.start)) ? 'from' : before && /^(?:до|to)$/.test(before) ? 'to' : own && ABLATIVE.test(last.low) ? 'from' : own && DATIVE.test(last.low) ? 'to' : own && TOGETHER.test(last.low) ? 'with' : null;
    out.push({ name: spelt(best.e, text.slice(tokens[i]!.start), kazakh), of: best.e.of, start: tokens[i]!.start, end: last.end, role });
    i += best.n - 1;
  }
  return out;
}

/** A known name that a word is one slip away from; `null` also when there are two. */
export function misspelt(word: string): { name: string; of: Named } | null {
  if (fold(word).length < 6) return null;
  for (const w of bases(fold(word))) {
    if (w.length < 5) continue;
    const found = new Map<Named, string>();
    for (const e of indexed().long) if (Math.abs(e.words[0]!.length - w.length) < 2 && slip(w, e.words[0]!)) found.set(e.of, e.name);
    if (found.size) return found.size === 1 ? { name: [...found.values()][0]!, of: [...found.keys()][0]! } : null;
  }
  return null;
}
/** The same as `spot`, and when no name is there, one that is written with a slip. `plain`: a word that is known to be no name. */
export function spotWell(text: string, plain: (word: string) => boolean): Spotted[] {
  const sure = spot(text);
  // "edinburg in scotland": the town is written with a slip, the country is not.
  const [one] = sure;
  if (sure.length === 1 && one!.start > 6 && (one!.of.is === 'land' || one!.of.is === 'region')) {
    const near = /([\p{L}]{6,})\s*,?\s+(?:in|в|во)\s+$/iu.exec(text.slice(0, one!.start));
    const hit = near && !plain(near[1]!.toLowerCase()) && !WORDS.test(near[1]!) && misspelt(near[1]!);
    if (hit) return [{ ...hit, start: near.index, end: near.index + near[1]!.length, role: null }, one!];
  }
  if (sure.length) return sure;
  // "Сан-Фрациско": both words are the name.
  const all = tokensOf(text);
  for (const [i, t] of all.entries()) {
    const two = `${t.low} ${all[i + 1]?.low ?? ''}`;
    if (two.length < 10 || t.low.length < 3) continue;
    const e = [...indexed().whole].filter(([k]) => k.includes(' ') && k.split(' ').length === 2 && Math.abs(k.length - two.length) < 2 && slip(two, k));
    if (e.length === 1) return [{ name: e[0]![1].name, of: e[0]![1].of, start: t.start, end: all[i + 1]!.end, role: null }];
  }
  for (const t of all) {
    const hit = plain(t.text.toLowerCase()) || WORDS.test(t.text) ? null : misspelt(t.text);
    if (hit) return [{ ...hit, start: t.start, end: t.end, role: null }];
  }
  return [];
}
/** A place that the index of the map has just told of: from now on it is known by name like the others, also with an ending. */
export function remember(name: string) {
  const { by, whole } = indexed();
  const words = wordsOf(name);
  const key = words.join(' ');
  if (!key || whole.has(key)) return;
  const e: Entry = { of: { names: { ru: [name], kk: [name], en: [name] }, at: null, bounds: null, is: 'sight' }, name, words };
  whole.set(key, e);
  by.set(words[0]!, [...(by.get(words[0]!) ?? []), e]);
}
export const namedAs = (name: string): Named | null => {
  const key = wordsOf(name).join(' ');
  return mine.find((m) => m.key === key)?.of ?? indexed().whole.get(key)?.of ?? null;
};

// ------------------------------------------------- places that the user has named --

/*
 * People say "home" in many ways and save it under one of them. A word that also means something else ("дома" are houses too) counts only
 * after a word that leads to a place. All of it `fold`ed.
 */
const ROLES = {
  home: [/^(?:домой|home|уй(?:ге|ден|им\S*|имиз\S*|де(?:ги)?))$/, /^(?:дом[ауе]?|домом|house|уй(?:дин|ди)?)$/],
  work: [/^(?:офис\S*|office|кенсе\S*)$/, /^(?:работ(?:а|у|ы|е|ой)|work|жумыс(?:ка|тан|та|ым\S*)?)$/],
  store: [/^(?:склад(?:а|у|е|ом)?|warehouse|койма(?:га|дан|да|м\S*)?)$/, /^(?:depot|storage)$/],
} as const satisfies Record<string, readonly [RegExp, RegExp]>;
export type OwnRole = keyof typeof ROLES;
const MY = /^(?:мо[йяеию]|моего|моему|моей|моим|моем|мою|my|the|менин|наш\S*|our|биздин)$/;
/** What a name of the user stands for, when it is one of those that everybody has. */
export function roleOfName(name: string): OwnRole | null {
  const words = wordsOf(name).filter((w) => !MY.test(w));
  return words.length === 1 ? ((Object.keys(ROLES) as OwnRole[]).find((r) => ROLES[r].some((x) => x.test(words[0]!))) ?? null) : null;
}
const LEADS = /^(?:до|к|ко|от|из|с|со|у|на|в|во|возле|около|над|под|рядом|вокруг|через|мимо|to|from|at|near|around|by|via|over)$/;
const AWAY = /^(?:от|из|с|со|from)$/;
/** "Погода дома", "далеко ли дом". */
const ABOUT_HOME = /^(?:погода|погоду|тепло|холодно|воздух|дождь|снег|далеко|где|лети|полетели|weather|where|show)$/;

let mine: readonly { of: Named; name: string; key: string; words: readonly string[]; role: OwnRole | null }[] = [];
/** The places of the user by their names. A name that everybody knows stays what it is: a point saved as "Алматы" does not hide the city. */
export function callOwn(list: readonly { name: string; at: LngLat }[]) {
  const taken = new Set<string>();
  mine = list.flatMap(({ name, at }) => {
    const words = wordsOf(name);
    const key = words.join(' ');
    const role = roleOfName(name);
    if (key.length < (role ? 2 : 3) || taken.has(role ?? key) || indexed().whole.has(key)) return [];
    taken.add(role ?? key);
    return [{ of: { names: { ru: [name], kk: [name], en: [name] }, at, bounds: null, is: 'sight' as const, own: true }, name, key, words, role }];
  });
}
/** The place that was saved as home, office or warehouse. */
export const ownOf = (role: OwnRole): { name: string; at: LngLat } | null => {
  const m = mine.find((x) => x.role === role);
  return m ? { name: m.name, at: m.of.at! } : null;
};
export function spotOwn(text: string): Spotted[] {
  if (!mine.length) return [];
  const tokens = tokensOf(text);
  const out: Spotted[] = [];
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]!;
    let k = i - 1;
    while (k >= 0 && MY.test(tokens[k]!.low)) k--;
    const before = tokens[k]?.low ?? '';
    const led = LEADS.test(before);
    const hit = mine
      .filter((m) => {
        if (m.role) {
          const [plain, weak] = ROLES[m.role];
          return plain.test(t.low) || (weak.test(t.low) && (led || k < i - 1 || tokens.length === 1 || ABOUT_HOME.test(before) || /[дт][ае]н$|[гк][ае]$/.test(t.low)));
        }
        // One word of a small letter is a name only where a place is expected: "до дачи", "дачаға".
        const said = m.words.every((w, n) => tokens[i + n] && bases(tokens[i + n]!.low).includes(w));
        return said && (m.words.length > 1 || led || t.text !== t.text.toLowerCase() || tokens.length === 1 || (/[ғқңөұүһі]/i.test(text) && ABLATIVE.test(t.low) !== DATIVE.test(t.low)));
      })
      .sort((a, b) => b.words.length - a.words.length)[0];
    if (!hit) continue;
    const n = hit.role ? 1 : hit.words.length;
    const end = tokens[i + n - 1]!;
    const cyrillic = /[а-я]/.test(end.low);
    const role: Role = AWAY.test(before) || (cyrillic && ABLATIVE.test(end.low) && end.low.length > 4) ? 'from' : /^(?:до|к|ко|to)$/.test(before) || /^(?:домой|home)$/.test(t.low) || (/(?:[гк][ае])$/.test(end.low) && end.low.length > 3) ? 'to' : null;
    out.push({ name: hit.name, of: hit.of, start: t.start, end: end.end, role });
    i += n - 1;
  }
  return out;
}
