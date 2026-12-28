import { topicOf } from './plan';
import { nameIn } from './questions';
import type { Theme } from './story';
import type { Reader } from './turns';

const MAKE =
  /презентаци|слайд-?шоу|(?:сделай|подготовь|создай|собери|составь|покажи)(?:те)? (?:\S+ ){0,2}рассказ(?![а-яё])|таныстырылым|тұсаукесер|әңгіме (?:құрастыр|жаса|дайында)|(?<![a-z])(?:presentation|slide ?show)(?![a-z])|(?:make|create|prepare|show|tell) (?:me |us )?(?:a|the) (?:\S+ )?story (?:about|of)/;
const TELL = /^(?:пожалуйста,? )?расскажи(?:те)? (?:(?:мне|нам|подробно|немного|пожалуйста) )*(?:о|об|обо|про) |^(?:please |can you |could you )?tell (?:me |us )?about |^\S.* туралы (?:айт|әңгімеле|баянда)/;
const WORLD = /(?<![а-яё])мир(?:а|е|у|ом|овые|овых)?(?![а-яё])|планет|(?<![а-яё])земл(?:я|и|е|ю|ёй|ей)(?![а-яё])|әлем|жер шар|дүние|(?<![a-z])(?:world|planet|earth|globe)(?![a-z])/;
const HERE = /(?<![а-яё])(?:об? этом|этом месте|этой стране|нем|ней)(?![а-яё])|(?:осы|бұл|сол)(?: жер| ел)? туралы|(?<![a-z])(?:about|of) (?:this|it|that)(?![a-z])/;
/** A table of the user has shows of its own. */
const FILE = /файл|таблиц|(?<![а-яё])данн(?:ым|ых)|кесте|(?<![a-z])(?:file|table|spreadsheet|my data)(?![a-z])/;
/** A paper is made of a place, not told. */
const PAPER = /отч[её]т|есеп|(?<![a-z])(?:report|pdf)(?![a-z])|пдф/;
const THEMES: readonly [Theme, RegExp][] = [
  ['lakes', /оз[её]р(?:а|ах|ам)?(?![а-яё])|көлдер|(?<![a-z])lakes(?![a-z])/],
  ['summits', /(?<![а-яё])гор(?:ы|ах)?(?![а-яё])|вершин|(?<![а-яәғқңөұүһі])таулар|шыңдар|(?<![a-z])(?:mountains|peaks|summits)(?![a-z])/],
];
const TOPICS: Partial<Record<string, Theme>> = { volcanoes: 'volcanoes', quakes: 'quakes', fires: 'fires', heritage: 'heritage' };
const DROP =
  /^(?:презентаци\S*|рассказ\S*|слайд\S*|шоу|сделай\S*|подготовь\S*|создай\S*|собери\S*|составь\S*|покажи\S*|хочу|небольш\S*|коротк\S*|красив\S*|интересн\S*|подробн\S*|немного|нам|глубок\S*|высок\S*|больш\S*|крупн\S*|известн\S*|знаменит\S*|терең|биік|үлкен|deep|deepest|high|highest|озер\S*|гор(?:ы|ах)|вулкан\S*|землетрясени\S*|пожар\S*|наследи\S*|юнеско|вершин\S*|планет\S*|земл\S*|дүние\S*|таныстырылым\S*|тұсаукесер\S*|әңгіме\S*|баянда\S*|құрастыр\S*|жаса\S*|дайында\S*|көрсет\S*|бер\S*|қысқа|әдемі|көлдер\S*|шыңдар\S*|жанартау\S*|сілкін\S*|өрт\S*|мұра\S*|presentation|slide|slideshow|show|story|make|create|prepare|give|us|short|nice|beautiful|great|lakes|mountains|summits|volcano\S*|earthquakes?|fires?|wildfires?|heritage|sites?|unesco|globe|would|like|want|need)$/;

/** A story of a country, a place or a theme: some chapters one after another. */
export const readStory: Reader = (text, lang, last) => {
  const low = text.toLowerCase().trim();
  const make = MAKE.test(low);
  if ((!make && !TELL.test(low)) || FILE.test(low) || PAPER.test(low)) return null;
  const topic = topicOf(low);
  const theme = THEMES.find(([, r]) => r.test(low))?.[0] ?? (topic && TOPICS[topic]) ?? null;
  const name = nameIn(text, DROP);
  const here = HERE.test(low) ? (last?.places.at(-1) ?? null) : null;
  if (!name || (here && !topic)) {
    if (theme && (make || WORLD.test(low))) return async (d) => (await import('./story')).themeStory(theme, d);
    return make && here ? async (d) => (await import('./story')).placeStory(here, d) : null;
  }
  // Volcanoes of one country are a show of the layer there is.
  if (topic) return make && theme ? (d) => d.run({ do: 'show', places: [name], topic }) : null;
  return async (d) => {
    const { nameStory } = await import('./story');
    if (await nameStory(name, make, d)) return;
    // Not a country: the words and numbers of the place, as before.
    const { readQuestion } = await import('./answers');
    await readQuestion(d.text, lang, last)?.(d);
  };
};
