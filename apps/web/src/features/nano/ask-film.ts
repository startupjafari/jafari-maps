import { readStory } from './ask-story';
import { film, startFilm } from './film-store';
import type { Reader } from './turns';

const FILM = 'видео(?:ролик\\S*|запис\\S*)?|ролик\\S*|клип\\S*|бейне(?!бақы|кам)\\S*|видеоны|(?:a |the |this |it as a |as a )?(?:video|movie|clip)';
const MAKE = 'сохрани\\S*|сделай\\S*|запиши\\S*|сними\\S*|создай\\S*|скачай\\S*|хочу|сақта\\S*|жаса\\S*|түсір\\S*|жаз\\S*|save|make|record|create|export|download|get';
/** Nothing but a film is asked for: a video of a camera or a file is another thing. */
const ALONE = new RegExp(`^(?:(?:пожалуйста|теперь|мне|нам|мой|это|этот|этого|показ|показа|из|как|в|и|для|осыны|осы|көрсетілімді|маған|етіп|please|now|me|this|it|show|the|of|as|a|for|in|to|${FILM}|${MAKE}|вертикальн\\S*|горизонтальн\\S*|квадратн\\S*|сторис\\S*|телефон\\S*|тік|көлденең|vertical|portrait|landscape|horizontal|stories|phone|файл\\S*|голосом|с|дауыспен|with|voice)\\s*)+[.!]?$`);
const HAS = new RegExp(`(?:^|\\s)(?:${FILM})(?=\\s|[.!]|$)`);
const DOES = new RegExp(`(?:^|\\s)(?:${MAKE})(?=\\s|[.!]|$)`);
const TALL = /вертикальн|сторис|тік(?![а-яё])|vertical|portrait|stories/;
const WIDE = /горизонтальн|көлденең|landscape|horizontal/;
/** "Make a video about Japan": first the story, then its film. */
const ABOUT = new RegExp(`(?:сделай|сними|создай|подготовь|собери)(?:те)? (?:мне |нам )?(?:\\S+ )?(?:видео(?:ролик)?|ролик|клип)(?= (?:о|об|про) )|(?:make|create) (?:me |us )?(?:a |an )?(?:\\S+ )?(?:video|clip|movie)(?= (?:about|of) )|(?:бейне(?:ролик)?|ролик|видео) (?:жаса|түсір|дайында)\\S*`);

const formatOf = (low: string) => (TALL.test(low) ? 'tall' : WIDE.test(low) ? 'wide' : null);

export const readFilm: Reader = (text, lang, last) => {
  const low = text.toLowerCase().trim().replace(/[,"«»]/g, '').replace(/\s+/g, ' ');
  if (ALONE.test(low) && HAS.test(low) && DOES.test(low)) {
    return async (d) => {
      const { reel } = await import('./show');
      d.keep();
      if (!reel()) return d.say('noFilm');
      const format = formatOf(low);
      if (format) {
        const { voice } = await import('./voice-speak');
        void startFilm(format, voice.get().on);
      } else film.set({ step: 'choose' });
    };
  }
  if (!ABOUT.test(low)) return null;
  const tell = readStory(low.replace(ABOUT, lang === 'kk' ? 'таныстырылым жаса' : lang === 'en' ? 'make a presentation' : 'сделай презентацию'), lang, last);
  return tell && (async (d) => {
    await tell(d);
    if (!d.signal.aborted) film.set({ step: 'choose' });
  });
};
