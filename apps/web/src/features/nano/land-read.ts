/* What is asked of the ground: measure, heights, what is seen, volumes, slopes, a way for a cable, the Sun and the wind, a house. Without the network. */

export type LandAsk =
  /** `null`: it is drawn on the map. */
  | { do: 'size'; of: 'area' | 'length'; place: string | null; to: string | null }
  | { do: 'profile'; place: string | null; to: string | null }
  | { do: 'view'; place: string | null; above: number | null; km: number | null }
  | { do: 'mast'; place: string | null; above: number | null; target: number | null; km: number | null; mhz: number | null }
  | { do: 'link'; place: string | null; to: string | null; above: number | null; target: number | null; mhz: number | null }
  /** Metres above the sea; `null`: as much is cut as is filled. */
  | { do: 'dig'; place: string | null; level: number | null }
  /** Rise over run. */
  | { do: 'slopes'; place: string | null; than: number | null; steeper: boolean }
  | { do: 'trace'; of: 'cable' | 'pipe'; place: string | null; to: string | null }
  | { do: 'energy'; of: 'sun' | 'wind'; place: string | null }
  | { do: 'house'; place: string | null; height: number | null; floors: number | null };

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}_])';
const any = (s: string, flags = 'iu') => new RegExp(`${L}(?:${s})${R}`, flags);

const HERE = any('отсюда|здесь|тут|(?:с|из|от|для|на|в)?\\s*(?:этой|этого|этом|этот|данной|данного|выбранной|моей|моего)\\s*(?:точк\\p{L}*|мест\\p{L}*|участк\\p{L}*|холм\\p{L}*|гор[ыа])?|осы\\s+(?:жер|нүкте|орын|учаске|телім)\\p{L}*|(?:бұл\\s+)?(?:мұнда|осында|бұл\\s+жер)\\p{L}*|(?:from\\s+|of\\s+|on\\s+|at\\s+)?(?:here|this\\s+(?:point|place|spot|hill|plot|site|area|land)|that\\s+point)', 'giu');
const NUM = '(\\d+(?:[.,]\\d+)?)';
const M = '(?:м|метр\\p{L}*|m|met(?:er|re)s?)';
const UNIT = {
  km: new RegExp(`(?:в\\s+)?(?:радиус\\p{L}*\\s+|на\\s+|в\\s+|до\\s+|within\\s+|up\\s+to\\s+|радиусы\\s+)?${NUM}\\s*-?\\s*(?:км|километр\\p{L}*|km|kilomet\\p{L}*|шақырым\\p{L}*)(?:\\s+(?:радиус\\p{L}*|шегінде|ішінде))?${R}`, 'iu'),
  mhz: new RegExp(`(?:(?:на\\s+)?(?:частот\\p{L}*|at|жиілі\\p{L}*)\\s+|на\\s+)?${NUM}\\s*-?\\s*(мгц|mhz|мегагерц\\p{L}*|ггц|ghz|гигагерц\\p{L}*)${R}`, 'iu'),
  floors: new RegExp(`(?:(?:в|на)\\s+)?${NUM}\\s*-?\\s*(?:этаж\\p{L}*|қабат\\p{L}*|stor(?:e?y|ies|eys)|floors?|floored|storied)${R}`, 'iu'),
  target: new RegExp(`(?:при[её]мник\\p{L}*|антенна\\s+абонент\\p{L}*|абонент\\p{L}*|қабылдағыш\\p{L}*|receivers?)\\s+(?:на\\s+)?(?:высот\\p{L}*\\s+|биіктігі\\s+|at\\s+)?${NUM}\\s*-?\\s*${M}${R}`, 'iu'),
  level: new RegExp(`(?:(?:на|до|под)\\s+)?(?:отметк\\p{L}*|уровн\\p{L}*|белгі\\p{L}*|деңгей\\p{L}*|(?:to\\s+(?:the\\s+)?|at\\s+)?(?:level|elevation)(?:\\s+of)?)\\s+(?:до\\s+)?${NUM}\\s*${M}?${R}|${NUM}\\s*-?\\s*${M}\\s+(?:деңгей|белгі)\\p{L}*`, 'iu'),
  above: new RegExp(`(?:(?:с\\s+|на\\s+)?(?:высот\\p{L}*|биіктігі|биіктіктен|height|tall|рост\\p{L}*)\\s+(?:в\\s+|до\\s+|of\\s+)?)?${NUM}\\s*-?\\s*${M}(?:ов\\p{L}*)?(?:\\s+(?:высот\\p{L}*|биік\\p{L}*|tall|high))?${R}`, 'iu'),
  /** The size of a station: what it yields is told by the kilowatt. */
  power: new RegExp(`(?:мощност\\p{L}*\\s+(?:в\\s+)?|на\\s+)?${NUM}\\s*-?\\s*(?:квт\\p{L}*|киловатт\\p{L}*|кіловатт\\p{L}*|киловат\\p{L}*|kw\\p{L}*|kilowatts?|мвт|mw|кв\\.?\\s*м|м2|м²|m2)(?:\\s+of)?${R}`, 'iu'),
  /** 5 %, 5 degrees, 5°. */
  slope: new RegExp(`${NUM}\\s*-?\\s*(%|процент\\p{L}*|пайыз\\p{L}*|percent|градус\\p{L}*|°|degrees?|deg)`, 'iu'),
};

/** "How much would 5 kW of panels give": what they yield, in either order. */
const [SUN, GIVES] = ['(?:солнечн|ветр(?:ов|ян|еног|як)|ветрогенерат|фотоэлектр|күн\\s+(?:электр|панел|станц|батаре)|жел\\s+(?:электр|генератор|турбин)|solar|wind\\s+(?:turbine|farm)|photovolt|pv(?![\\p{L}]))', '(?:даст|дадут|да[её]т|дают|выраб|произвед|производ|получ|энерги|выход|квт|киловатт|кіловатт|береді|бере\\s+алады|өндір|шығар|қуат|give|produc|generat|yield|output|make|kw|kilowatt|electricity|energy|get(?![\\p{L}]))'];
const YIELD = `(?:сколько|какую|какая|каков|выработк|рассчита|посчита|хватит|қанша|қандай|есепте|how\\s+much|how\\s+many|what|calculate|estimate|output|yield|\\d+\\s*(?:квт|kw))\\p{L}*(?=.*${SUN})(?=.*${GIVES})|${SUN}\\p{L}*(?=.*(?:сколько|қанша|how\\s+much|выработк|output|yield))(?=.*${GIVES})`;
const KINDS: Record<Exclude<LandAsk['do'], 'size' | 'link'>, RegExp> = {
  profile: any('профил\\p{L}*\\s+(?:высот\\p{L}*|рельеф\\p{L}*|местност\\p{L}*|склон\\p{L}*)|(?:высотн\\p{L}*|рельефн\\p{L}*)\\s+профил\\p{L}*|разрез\\s+(?:рельеф|местност)\\p{L}*|перепад\\p{L}*\\s+высот\\p{L}*|(?:биіктік|бедер|рельеф)\\p{L}*\\s+(?:профил|қимас)\\p{L}*|(?:elevation|height|terrain)\\s+profile|profile\\s+of\\s+(?:the\\s+)?(?:heights?|terrain|elevation)'),
  view: any('(?:что|как\\s+далеко)\\s+(?:будет\\s+)?(?:видно|видать|просматрива\\p{L}*)|зон\\p{L}*\\s+видимост\\p{L}*|какой\\s+вид\\s+(?:с|откр)\\p{L}*|(?:не(?:\\s+нәрсе)?|қай\\s+жер\\p{L}*)\\s+көрін\\p{L}*|көрін(?:у|етін)\\s+(?:аймақ|аймағ|жер)\\p{L}*|көру\\s+аймағ\\p{L}*|viewshed|(?:what|how\\s+far)\\s+(?:can\\s+(?:i|you|we|one|be)\\s+(?:see|seen)|(?:is|are)\\s+(?:visible|seen))|visible\\s+area|what\\s+do\\s+(?:i|you|we)\\s+see'),
  mast: any('(?:видимост|зон|покрыти|сигнал|охват|достан|добь|накро|ловит)\\p{L}*(?=.*(?:вышк|мачт|антенн|ретранслятор|базов\\p{L}*\\s+станц|передатчик))|(?:вышк|мачт|антенн|ретранслятор|передатчик)\\p{L}*(?=.*(?:видимост|зон|покры|сигнал|охват|достан|добь|накро|френел|высот|\\d))|(?:мұнара|антенна|діңгек)\\p{L}*(?=.*(?:көрін|аймақ|аймағ|қамт|сигнал|жет|\\d))|(?:coverage|visibility|range|line\\s+of\\s+sight|signal|fresnel)(?=.*(?:mast|tower|antenna|repeater|base\\s+station))|(?:mast|tower|antenna|repeater|base\\s+station)s?(?=.*(?:cover|visib|range|line\\s+of\\s+sight|see|signal|fresnel|\\d))|зон\\p{L}*\\s+френеля|френель\\s+аймағ\\p{L}*|fresnel\\s+zone'),
  dig: any('выемк\\p{L}*|насып\\p{L}*|котлован\\p{L}*|земляны(?:е|х)\\s+работ\\p{L}*|(?:сколько|объ[её]м)\\s+(?:земл|грунт)\\p{L}*|(?:выровн|вертикальн\\p{L}*\\s+планиров|спланир)\\p{L}*|қазба\\p{L}*|үйінді\\p{L}*|жер\\s+жұмыс\\p{L}*|топырақ\\s+көлем\\p{L}*|(?:жерді|телімді|учаскені)\\s+тегісте\\p{L}*|cut\\s+(?:and|&)\\s+fill|earthworks?|excavation|how\\s+much\\s+(?:earth|soil|dirt)|level\\s+(?:the|this)\\s+(?:plot|site|ground|land)'),
  slopes: any('(?:уклон|склон|наклон|крутизн)\\p{L}*(?=.*(?:\\d|ровн|пологи|крут|меньше|больше))|(?:пологи|ровн)\\p{L}*\\s+(?:участк|мест|земл|площадк|склон)\\p{L}*|(?:участк|мест|земл|площадк|склон)\\p{L}*(?=.*уклон\\p{L}*\\s*(?:до|меньше|менее|не|ниже|<))|где\\s+(?:тут\\s+|здесь\\s+)?(?:ровно|крутые\\s+склоны|круто)|(?:еңіс|көлбеу|беткей)\\p{L}*(?=.*(?:\\d|аз|көп|кіші|үлкен))|тегіс\\s+(?:жер|учаске|телім|алаң)\\p{L}*|(?:slope|gradient|grade)s?(?=.*(?:\\d|less|under|below|over|more|steep|gentle))|(?:flat|level|gentle|steep)\\s+(?:ground|land|areas?|plots?|places?|slopes?)'),
  trace: any('(?:трасс|проло[жг]|провести|провед|протян|тян(?:уть|и)|маршрут|путь|прокла[дс])\\p{L}*(?=.*(?:кабел|труб|водопровод|газопровод|нефтепровод|лэп|линию?\\s+электропередач|оптик|оптоволок|канал|коллектор|теплотрасс))|(?:кабель|труба|құбыр|сым|су\\s+құбыр|газ\\s+құбыр)\\p{L}*(?=.*(?:тарт|жүргіз|трасса|жол|өткіз))|(?:route|lay|run|path|way|plan)(?:ing)?(?=.*(?:cable|pipe|pipeline|power\\s+line|fib(?:er|re)|water\\s+main))'),
  energy: any('(?:солнечн|ветр(?:ов|ян|еног|як))\\p{L}*(?=.*(?:пригод|подход|подойд|годит|выгод|построить|поставить|разместить|установить|где\\s+(?:лучше|можно|ставить)|стоит\\s+ли|потенциал|место\\s+для))|(?:пригод|подход|подойд|годит|построить|поставить|разместить|установить|потенциал|мест|где\\s+(?:лучше|можно))\\p{L}*(?=.*(?:солнечн|ветр(?:ов|ян|еног|як))\\p{L}*\\s*(?:электр|станц|панел|батаре|парк|ферм|генерат|установ|энерг)?)|(?:күн|жел)\\s+(?:электр|панел|станц|батаре|генератор|энерги|парк)\\p{L}*(?=.*(?:жарам|қолайлы|салу|орнат|қою|қай\\s+жер|қайда|әлеует))|(?:suitable|good|best|where|suitability|potential|could|should)(?=.*(?:solar|wind)\\s+(?:farm|panel|park|plant|power|turbine|station|energy)s?)|(?:solar|wind)\\s+(?:suitability|potential)|' + YIELD),
  house: any('(?:3d|3д)[\\s-]*(?:проект|модел|здани|дом|макет)\\p{L}*|(?:поставь|построй|добавь|нарисуй|посади|размести|вставь|загрузи|открой)(?:те)?(?=.*(?:здани|\\bдом|башн|этаж|корпус|небоскр|glb|gltf|3d|3д)\\p{L}*)(?=.*(?:\\d|проект|модел|мо[йюе]|glb|gltf|3d|3д))|(?:ғимарат|үй|мұнара)\\p{L}*(?=.*(?:3d|3д|жоба|қабат|биікт))(?=.*(?:қой|сал|қос|көрсет|жоба))|(?:put|place|add|draw|build|load|open)(?=.*(?:building|house|tower|block|glb|gltf|3d\\s+model))(?=.*(?:\\d|my|project|model|glb|gltf))|3d\\s+(?:model|project|building|design)'),
};
/** Something on the screen, in the air or in space, or a plain request for a layer. */
const OTHERS = any('на\\s+(?:снимк|карт|экран)\\p{L}*|со\\s+спутник\\p{L}*|из\\s+космоса|из\\s+окна\\s+самол\\p{L}*|картада|жерсерік\\p{L}*|ғарыш\\p{L}*|on\\s+the\\s+(?:map|picture|screen)|from\\s+(?:space|a\\s+satellite|orbit)|сияни\\p{L}*|затмени\\p{L}*|звезд\\p{L}*|звёзд\\p{L}*|созвезди\\p{L}*|планет\\p{L}*|жұлдыз\\p{L}*|stars?|eclipse|aurora|спутник\\p{L}*|мкс|iss|прогноз\\p{L}*|погод\\p{L}*|weather|forecast|снег\\p{L}*|лавин\\p{L}*|пожар\\p{L}*|оползн\\p{L}*|маршрут\\s+для|пешком|велосипед\\p{L}*');

const MEASURE = any('измерь|измерить|измерьте|померь|померить|замерь|замерить|обмерь|өлше(?:ш[іi]|п\\s+бер|ңіз|у)?|measure');
const AREA = any('площад[ьи]|гектар\\p{L}*|сот(?:ок|ки)|ауданы?н?|аумағы?н?|area|acres|hectares|size|участ\\p{L}*|пол[ея]|телім\\p{L}*|учаске\\p{L}*|plot|field');
const LENGTH = any('длин\\p{L}*|расстояни\\p{L}*|протяж[её]нност\\p{L}*|периметр\\p{L}*|ұзынды\\p{L}*|қашықты\\p{L}*|арақашықты\\p{L}*|length|distance|perimeter|long|far|лини\\p{L}*|line');

const value = (s: string) => Number(s.replace(',', '.'));
/** A quantity is read and leaves the phrase. */
function take(s: string, r: RegExp): [number | null, string, string] {
  const m = r.exec(s);
  if (!m) return [null, '', s];
  const n = m.slice(1).find((x) => x && /^\d/.test(x))!;
  return [value(n), m.slice(1).find((x) => x && !/^\d/.test(x)) ?? '', `${s.slice(0, m.index)} ${s.slice(m.index + m[0].length)}`];
}

const FILLER = any(
  [
    'даст|дадут|да[её]т|дают|выраб\\p{L}*|произв\\p{L}*|получ\\p{L}*|выход|хватит|крыш\\p{L}*|кровл\\p{L}*|квт|мощност\\p{L}*|фотоэлектр\\p{L}*|ветрогенер\\p{L}*|год\\p{L}*|месяц\\p{L}*|день|сутки|дотян\\p{L}*|пройд\\p{L}*|дойд\\p{L}*|добива\\p{L}*|связ\\p{L}*|радио\\p{L}*|раци\\p{L}*|работать|напрямую|это|накр\\p{L}*|достан\\p{L}*|добь\\p{L}*|ловит|высотой|выемк\\p{L}*|насып\\p{L}*|котлован\\p{L}*|земляны\\p{L}*|работ\\p{L}*|выровн\\p{L}*|спланир\\p{L}*|планировк\\p{L}*|вертикальн\\p{L}*|покажи|показать|покажите|посчитай|посчитать|рассчитай|рассчитать|вычисли|определи|построй|построить|найди|найти|нарисуй|составь|сделай|сколько|какой|какая|какие|какое|каков|будет|нужно|надо|можно|можешь|мне|нам|пожалуйста|плиз|ли|где|что|как|далеко|и|а|или|для|по|при|с|со|от|до|из|в|во|на|под|над|у|между|если|объ[её]м\\p{L}*|высот\\p{L}*|рельеф\\p{L}*|местност\\p{L}*|все|всю|весь|есть|будут|лучше|лучшее|лучшую|самый|самую|самая|дешев\\p{L}*|дешёв\\p{L}*|недорог\\p{L}*|оптимальн\\p{L}*|коротк\\p{L}*|удобн\\p{L}*|вариант|хорошо|пригодн\\p{L}*|пригодность|подход\\p{L}*|подойд\\p{L}*|годит\\p{L}*|построить|поставить|поставь|разместить|установить|установку|строительств\\p{L}*|станц\\p{L}*|электростанц\\p{L}*|электр\\p{L}*|панел\\p{L}*|батаре\\p{L}*|парк\\p{L}*|ферм\\p{L}*|генератор\\p{L}*|энерг\\p{L}*|солнечн\\p{L}*|ветр\\p{L}*|потенциал\\p{L}*|мест\\p{L}*|район\\p{L}*|окрестност\\p{L}*|около|возле|рядом|вокруг|участ\\p{L}*|земл\\p{L}*|грунт\\p{L}*|вынуть|привезти|вывезти|прид[её]тся|зон\\p{L}*|видимост\\p{L}*|покрыти\\p{L}*|охват\\p{L}*|сигнал\\p{L}*|френел\\p{L}*|вышк\\p{L}*|мачт\\p{L}*|антенн\\p{L}*|ретранслятор\\p{L}*|передатчик\\p{L}*|базов\\p{L}*|прям\\p{L}*|есть|уклон\\p{L}*|склон\\p{L}*|наклон\\p{L}*|крутизн\\p{L}*|пологи\\p{L}*|ровн\\p{L}*|крут\\p{L}*|меньше|менее|больше|более|не|ниже|выше|круче|положе|чем|площадк\\p{L}*|кабел\\p{L}*|труб\\p{L}*|водопровод\\p{L}*|газопровод\\p{L}*|нефтепровод\\p{L}*|лэп|лини\\p{L}*|электропередач\\p{L}*|оптик\\p{L}*|оптоволок\\p{L}*|теплотрасс\\p{L}*|канал\\p{L}*|коллектор\\p{L}*|трасс\\p{L}*|проло\\p{L}*|провести|проведи|прокладк\\p{L}*|проклад\\p{L}*|протян\\p{L}*|маршрут\\p{L}*|путь|здани\\p{L}*|дом\\p{L}*|башн\\p{L}*|корпус\\p{L}*|проект\\p{L}*|модел\\p{L}*|макет\\p{L}*|добавь|посади|размести|вставь|загрузи|открой|glb|gltf|3d|3д|мой|моего|мою|моё|площад\\p{L}*|длин\\p{L}*|расстояни\\p{L}*|периметр\\p{L}*|протяж[её]нност\\p{L}*|карте|видно|открывается|откроется|вид|стоит|этажн\\p{L}*|поля|поле|профил\\p{L}*|перепад\\p{L}*|разрез\\p{L}*',
    'береді|бере|алады|өндір\\p{L}*|шығар\\p{L}*|қуат\\p{L}*|шатыр\\p{L}*|төбе\\p{L}*|жыл\\p{L}*|станция\\p{L}*|батарея\\p{L}*|панель\\p{L}*|байланыс\\p{L}*|радио\\p{L}*|жете|жетеді|сигнал\\p{L}*|өте|өтеді|көрсет\\p{L}*|есепте\\p{L}*|тап|табыңыз|сал|салу\\p{L}*|қой|қою\\p{L}*|қос|орнат\\p{L}*|үшін|қанша|қандай|қай|қайда|жер\\p{L}*|болады|бола|ма|ме|мен|және|керек|ең|арзан\\p{L}*|тиімді|қолайлы|жарамды\\p{L}*|жарай\\p{L}*|арасында\\p{L}*|дейін|маңы\\p{L}*|айнала\\p{L}*|төңірег\\p{L}*|биікті\\p{L}*|бедер\\p{L}*|көрін\\p{L}*|көру|аймақ\\p{L}*|аймағ\\p{L}*|нәрсе|не|мұнара\\p{L}*|діңгек\\p{L}*|қамт\\p{L}*|жиілі\\p{L}*|еңіс\\p{L}*|көлбеу\\p{L}*|беткей\\p{L}*|тегіс\\p{L}*|аз|көп|кіші|үлкен|төмен|жоғары|астам|кем|қазба\\p{L}*|үйінді\\p{L}*|көлем\\p{L}*|жұмыс\\p{L}*|топырақ|телім\\p{L}*|учаске\\p{L}*|кабель\\p{L}*|құбыр\\p{L}*|сым\\p{L}*|тарт\\p{L}*|жүргіз\\p{L}*|өткіз\\p{L}*|жол\\p{L}*|су|газ|күн|жел|электр\\p{L}*|әлеует\\p{L}*|ғимарат\\p{L}*|үй\\p{L}*|жоба\\p{L}*|қабат\\p{L}*|аудан\\p{L}*|аумағы?н?|ұзынды\\p{L}*|қашықты\\p{L}*',
    'give|gives|produces?|generates?|yields?|output|kw|roof\\p{L}*|rooftops?|electricity|year|yearly|annual|month|day|per|if|install|installed|reach|reaches|work|works|radio|signals?|link|contact|connection|communication|through|walkie-?talkies?|show|me|calculate|compute|find|draw|make|build|put|place|add|load|open|get|give|lay|run|plan|route|routing|path|way|the|a|an|of|for|to|from|in|on|at|near|around|by|with|and|or|between|is|are|it|be|can|could|would|should|will|do|does|i|you|we|one|see|seen|what|where|which|how|much|far|my|our|please|good|best|cheap\\p{L}*|optimal|suitable|suitability|potential|solar|wind|farms?|panels?|parks?|plants?|power|turbines?|stations?|energy|line|sight|visible|visibility|view|viewshed|coverage|covers?|covered|range|signal|fresnel|zones?|masts?|towers?|antennas?|repeaters?|base|frequency|slopes?|gradients?|grade|steep\\p{L}*|gentle|flat|level|less|more|than|under|below|over|above|up|ground|land|areas?|plots?|places?|sites?|spots?|cut|fill|earthworks?|excavation|earth|soil|dirt|volumes?|cables?|pipes?|pipelines?|fib(?:er|re)|water|main|elevation|heights?|terrain|relief|profile|buildings?|houses?|blocks?|models?|project|design|story|storey|high|tall|length|distance|perimeter|size|measure|field|there|from here',
  ].join('|'),
  'giu',
);

/** "From A to B", "between A and B", "А мен Б арасында". */
const PAIRS = [
  /(?:^|\s)между\s+(.+?)\s+и\s+(.+)/iu,
  /(?:^|\s)от\s+(.+?)\s+(?:до|к)\s+(.+)/iu,
  /(?:^|\s)(?:из|с)\s+(.+?)\s+(?:до|в|на|к)\s+(.+)/iu,
  /(?:^|\s)between\s+(.+?)\s+and\s+(.+)/iu,
  /(?:^|\s)from\s+(.+?)\s+to\s+(.+)/iu,
  /(?:^|\s)(\S+(?:\s\S+)?)\s+(?:мен|пен|бен)\s+(\S+(?:\s\S+)?)\s+арас\p{L}*/iu,
  /(?:^|\s)(\S+?)(?:нан|нен|дан|ден|тан|тен)\s+(\S+?)(?:ға|ге|қа|ке|на|не)?\s+дейін/iu,
];
const bare = (s: string) => s.replace(FILLER, ' ').replace(FILLER, ' ').replace(/\s+/g, ' ').trim();
function pairOf(s: string): [string, string] | null {
  for (const r of PAIRS) {
    const m = r.exec(s);
    // The name may hold a word that is left out elsewhere: only the end is cleaned.
    if (m) return [m[1]!.trim(), bare(m[2]!) || m[2]!.trim()];
  }
  return null;
}

/** Whether two places can be joined by radio, in any order of the words. */
const RADIO = any('радио(?:связ|сигнал|канал|лини|мост|волн|рел)\\p{L}*|радио\\s+(?:связ|сигнал|байланыс)\\p{L}*|радиобайланыс\\p{L}*|раци[яиюей]\\p{L}*|(?:сигнал|байланыс)\\p{L}*\\s+(?:жет|өт|дойд|дотян|пройд|дости)\\p{L}*|(?:пройд|дойд|дотян|добь|дости)\\p{L}*\\s+(?:ли\\s+)?сигнал\\p{L}*|radio(?:\\s+(?:signal|link|contact|connection|communication|wave)s?)?|walkie-?talkies?|microwave\\s+link');
const EACH = 0.0174533;
/** `null`: it is not about the ground. */
export function readLandText(text: string): LandAsk | null {
  let s = ` ${text.replace(/(\d)\s*-\s*(?=\p{L})/gu, '$1 ').replace(/[«»"“”?!;:()]|[.,](?!\d)/g, ' ').replace(/\s+/g, ' ')} `;
  if (OTHERS.test(s) || s.length > 220) return null;
  const measure = MEASURE.test(s);
  const kinds = (Object.keys(KINDS) as (keyof typeof KINDS)[]).filter((k) => KINDS[k].test(s));
  const link = (/между|between|арас/iu.test(s) && any('(?:пряма\\p{L}*\\s+)?видимост\\p{L}*|line\\s+of\\s+sight|see\\s+each\\s+other|тікелей\\s+көрін\\p{L}*|көрін\\p{L}*|radio\\s+link|радиолини\\p{L}*|радиомост\\p{L}*').test(s)) || (RADIO.test(s) && !!pairOf(s));
  if (!measure && !kinds.length && !link) return null;
  /** What is most definite goes first: a mast has a height, and so has a house. */
  const order = ['house', 'dig', 'energy', 'trace', 'profile', 'mast', 'slopes', 'view'] as const;
  const kind = link ? 'link' : order.find((k) => kinds.includes(k));
  const here = HERE.test(s);
  HERE.lastIndex = 0;
  s = s.replace(HERE, ' ');
  const quantity = (r: RegExp) => {
    const [n, unit, rest] = take(s, r);
    s = rest;
    return [n, unit.toLowerCase()] as const;
  };
  /** What is left is a name, or it is about something else. */
  const place = (): string | null | undefined => {
    if (here) return bare(s).split(' ').length > 5 ? undefined : null;
    const left = bare(s.replace(MEASURE, ' '));
    return left.split(' ').length > 4 ? undefined : left || null;
  };
  const one = <T extends object>(ask: T): (T & { place: string | null }) | null => {
    const p = place();
    return p === undefined ? null : { ...ask, place: p };
  };
  const two = <T extends object>(ask: T): (T & { place: string | null; to: string | null }) | null => {
    const pair = pairOf(s);
    if (pair && !pair.some((x) => x.split(' ').length > 4)) return { ...ask, place: pair[0], to: pair[1] };
    const p = place();
    return p === undefined ? null : { ...ask, place: p, to: null };
  };
  const mhz = () => {
    const [n, unit] = quantity(UNIT.mhz);
    return n && (/^(?:г|g)/.test(unit) ? n * 1000 : n);
  };
  switch (kind) {
    case 'house': {
      const [floors] = quantity(UNIT.floors);
      const [height] = quantity(UNIT.above);
      return one({ do: 'house', height, floors });
    }
    case 'dig':
      return one({ do: 'dig', level: quantity(UNIT.level)[0] ?? quantity(UNIT.above)[0] });
    case 'energy':
      quantity(UNIT.power);
      return one({ do: 'energy', of: any('солнечн\\p{L}*|күн|solar').test(s) ? 'sun' : 'wind' });
    case 'trace':
      return two({ do: 'trace', of: any('кабел\\p{L}*|лэп|лини\\p{L}*|оптик\\p{L}*|оптоволок\\p{L}*|сым\\p{L}*|cables?|fib(?:er|re)|power').test(s) ? 'cable' : 'pipe' });
    case 'profile':
      return two({ do: 'profile' });
    case 'link':
    case 'mast': {
      const f = mhz();
      const [target] = quantity(UNIT.target);
      const [km] = quantity(UNIT.km);
      const [above] = quantity(UNIT.above);
      return kind === 'link' ? two({ do: 'link', above, target, mhz: f }) : one({ do: 'mast', above, target, km, mhz: f });
    }
    case 'slopes': {
      const steeper = any('больше|более|круче|выше|крут(?:ые|ой|ых)|свыше|көп|үлкен|жоғары|астам|over|more|above|steep(?:er)?').test(s) && !any('не\\s+(?:больше|более|круче|выше)|no\\s+more').test(s);
      const [n, unit] = quantity(UNIT.slope);
      if (n !== null && (n <= 0 || (unit.startsWith('г') || unit === '°' || unit.startsWith('d') ? n >= 80 : n > 500))) return null;
      return one({ do: 'slopes', steeper, than: n === null ? null : /^(?:г|°|d)/.test(unit) ? Math.tan(n * EACH) : n / 100 });
    }
    case 'view': {
      const [km] = quantity(UNIT.km);
      const [above] = quantity(UNIT.above);
      return one({ do: 'view', above, km });
    }
  }
  if (!AREA.test(s) && !LENGTH.test(s) && bare(s.replace(MEASURE, ' '))) return null;
  // "Measure the distance" needs a line, everything else an area.
  return two({ do: 'size', of: LENGTH.test(s) && !any('площад\\p{L}*|area|ауданы?н?').test(s) ? 'length' : 'area' });
}
