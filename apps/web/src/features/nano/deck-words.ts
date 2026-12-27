import { nameIn } from './questions';
import { seen, topicOf } from './plan';

/** What is wanted of shows, reports and charts. */
export type DeckAsk =
  | { do: 'slides'; about: string | null; file: boolean }
  | { do: 'branches' | 'mail' | 'showcase' | 'brand' | 'widget' }
  | { do: 'script'; play: boolean }
  | { do: 'chart'; rest: string }
  | { do: 'tour'; place: string }
  | { do: 'then'; place: string | null };

const B = '(?<![\\p{L}\\p{N}])';
const E = '(?![\\p{L}\\p{N}])';
const re = (s: string) => new RegExp(`${B}(?:${s})`, 'iu');
const POWER = re(`power\\s?point|pptx${E}|пауэр\\s?пойнт|повер\\s?пойнт|пп?тх${E}`);
const TALK = re(`(?:сделай|подготовь|создай|собери|составь|нужен|напиши)(?:те)? (?:\\S+ ){0,3}?(?:доклад|слайды)|доклад с картами|слайды (?:о|об|про|по)${E}|баяндама (?:жаса|дайында|құрастыр)|слайд(?:тар)? (?:жаса|дайында)|(?:make|create|prepare) (?:me |us )?(?:a |some |the )?(?:\\S+ )?(?:slides|slide deck|deck)${E}`);
const REPORT = re(`отч[её]т|есеп(?!те)|report`);
const MANY = re(`(?:всем|каждому|всех|все|моим) (?:\\S+ )?(?:филиал|точк|объект|магазин|офис|склад|мест)|филиалам|(?:барлық|әр) (?:\\S+ )?(?:филиал|нүкте|нысан|дүкен|кеңсе|қойма|орын)|(?:all|each|every)(?: of)?(?: my| the| our)? (?:branch|point|place|store|shop|office|warehouse|site)`);
const POST = re(`(?:на|по) (?:мою |мой |нашу )?(?:почт[уе]|e-?mail|имейл|емейл)|(?:пошта|email)\\S*(?:ға|ма|мызға)|by (?:e-?)?mail|to my (?:e-?)?mail|(?:e-?)mail me`);
const REGULAR = re('кажд|ежедневн|по расписанию|еженедельн|утренн|сводк|отч[её]т|присылай|күн сайын|кесте бойынша|есеп|жібер|every|daily|schedul|brief|report');
const SHOWCASE = re(`(?:режим|включи|запусти)(?:те)? (?:\\S+ )?витрин|витрин(?:а|у)${E}|(?:для|на) (?:большого|большом|большой) экран|витрина режим|үлкен экран|(?:showcase|kiosk|lobby|signage|wall)(?: mode| screen| display)?${E}|(?:for|on) (?:a |the )?(?:big|large) screen`);
const NO_SHOWCASE = /магазин|торгов|магазинов|shop window/i;
const SCRIPT = re(`(?:мой|свой|мо[её]го|своего|новый|мои|свои) (?:\\S+ )?сценари|сценари\\S* (?:показа|экскурси|презентаци)|(?:менің|өз) (?:\\S+ )?сценари|көрсету сценари|(?:my|own|custom) (?:\\S+ )?script|script of (?:the|a|my) show|show script`);
const PLAY = re('покажи|проиграй|запусти|начни|включи|көрсет|іске қос|баста|play|show|start|run');
const SCRIPT_EDIT = re('напиши|создай|измени|открой|новый|редактир|жаз|өзгерт|аш|write|create|edit|open|new');
const BRAND = re(`(?:логотип|фирменн\\S* (?:цвет|стил)|цвет\\S* (?:нашей |моей )?компани|корпоративн\\S* (?:цвет|стил)|компания\\S* (?:логотип|түс)|company (?:logo|colou?rs?)|brand (?:colou?rs?|style)|(?:my|our|the) logo)`);
const WIDGET = re(`виджет|(?:код|карт\\S*) для (?:моего |нашего )?сайта|встро\\S* карт|встав\\S* карт\\S* (?:на|в) (?:\\S+ )?сайт|карт\\S* на (?:мой |мо[её]м |наш |нашем |свой |сво[её]м )?сайт|код встав|iframe|сайт(?:қа|ыма|ымызға) (?:арналған )?(?:карта|код|виджет)|картаны сайт|embed|widget|map (?:for|on|in) (?:my|our|a|the) (?:web)?site`);
const CHART = re(`графи[кг](?!\\S* (?:работ|дежурст|отпуск|движени))|диаграмм|(?:line |bar )?charts?${E}|graph(?:s)?${E}|(?:a|the) plot of|гистограмм`);
const WORK = /режим работы|часы работы|жұмыс (?:график|кесте)|working hours|(?:опл\S*|плат[её]ж\S*) график/i;
const TOUR = re(`экскурси|(?:прогулка|прогуляемся|прогуляй|погуляем|проведи меня|проведи нас) по${E}|(?:бойынша |саяхат )экскурсия|(?:walking |city |guided )?tour (?:of|around|through|in)${E}|(?:guide|walk) (?:me|us) (?:around|through)|show me around`);
/** Many places one after another are a flight that is there already. */
const PLURAL = re(`город(?:ам|ов|а)${E}|столиц|стран(?:ам|ы)?${E}|вулкан|озер|озёр|гор(?:ам|ы)${E}|қалалар|елдер|астаналар|cities|towns|capitals|countries|volcano|lakes|mountains|филиал|branches|таблиц|файл|table`);
const THEN = re(`тогда и сейчас|раньше и (?:сейчас|теперь)|было и стало|(?:бұрын|ол кезде) (?:және|мен) қазір|then and now|как (?:изменил(?:ась|ся|ось|ись)|менял(?:ась|ся|ось|ись)|поменял(?:ась|ся|ось|ись))|қалай өзгерді|how (?:has|have|did|had) \\S.* chang`);
const PAST = /погод|температур|климат|ауа рай|weather|climate|таблиц|файл|кесте|table|file|верси|за (?:неделю|сутки|день|месяц|час)|апта|week|month|yesterday|вчера|кеше/i;

const DROP = /^(?:эт\S*|power\S*|point|pptx|доклад\S*|слайд\S*|презентаци\S*|подготовь\S*|создай\S*|собери\S*|нуж[нен]\S*|напиши\S*|формат\S*|карт\S*|баяндама\S*|таныстырылым\S*|жаса\S*|дайында\S*|құрастыр\S*|make|create|prepare|slides?|deck|presentation|maps?|экскурси\S*|прогул\S*|погуля\S*|проведи\S*|устро\S*|голос\S*|гид\S*|пешеход\S*|обзорн\S*|дауыс\S*|саяхат\S*|бойынша|жүргіз\S*|tour|walking|guided?|around|through|voice|aloud|тогда|сейчас|раньше|теперь|было|стало|измен\S*|менял\S*|поменял\S*|год\S*|лет|бұрын|қазір|қалай|өзгер\S*|жыл\S*|then|now|has|have|did|changed?|since|years?|over|город\S*)$/i;
/** "По городу Алматы" is of Almaty. */
const nameOf = (text: string) => {
  const all = seen(text);
  return all.length === 1 ? all[0]!.name : nameIn(text, DROP);
};
const HERE = re('здесь|тут|об этом|этот|это|эта|осы|here|this|it');

/** `last`: the name of what was shown last. */
export function readDeckAsk(text: string, has: { file: boolean; last: string | null }): DeckAsk | null {
  const s = text.replace(/\s+/g, ' ').trim();
  const low = s.toLowerCase();
  const mine = re('таблиц|файл|кесте|филиал|table|file|branches|мои|моих|моим|менің').test(low);
  if (WIDGET.test(low)) return { do: 'widget' };
  if (POWER.test(low) || TALK.test(low)) {
    const about = mine ? null : (nameOf(s) ?? (HERE.test(low) ? has.last : null));
    return { do: 'slides', about: about ?? (mine || (has.file && !has.last) ? null : has.last), file: mine || (!about && has.file) };
  }
  if (POST.test(low) && REGULAR.test(low)) return { do: 'mail' };
  if (REPORT.test(low) && MANY.test(low)) return { do: 'branches' };
  if (BRAND.test(low)) return { do: 'brand' };
  if (SCRIPT.test(low)) return { do: 'script', play: PLAY.test(low) && !SCRIPT_EDIT.test(low) };
  if (SHOWCASE.test(low) && !NO_SHOWCASE.test(low)) return { do: 'showcase' };
  if (CHART.test(low) && !WORK.test(low)) return { do: 'chart', rest: s };
  if (TOUR.test(low) && !PLURAL.test(low) && !topicOf(low)) {
    const place = nameOf(s) ?? (HERE.test(low) || /экскурси\S*[.!]?$/i.test(low) ? has.last : null);
    return place && seen(s).length < 2 ? { do: 'tour', place } : null;
  }
  if (THEN.test(low) && !PAST.test(low) && !topicOf(low)) {
    const place = nameOf(s);
    if (place || has.last) return { do: 'then', place: place ?? has.last };
  }
  return null;
}
