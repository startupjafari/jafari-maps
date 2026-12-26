import { describe, expect, it, vi } from 'vitest';
import { fold } from './names';
import { asQuestion, readQuestionText } from './questions';
import { senseOf } from './sense';
import { topicOf } from './topics';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

describe('the same thing in other words', () => {
  it.each([
    ['Помоги с домашкой', 'none'],
    ['включи музыку', 'none'],
  ])('%s', (text, sense) => expect(senseOf(fold(text), 0)).toBe(sense));

  it('tells a subject by what is said about it', () => {
    expect(topicOf('where can I land a plane near Oslo')).toBe('airports');
    expect(topicOf('light pollution in Europe')).toBe('night');
    // A mountain is not the weather.
    expect(topicOf('show me mount rainier')).toBeNull();
  });

  it('asks which country is the first', () => {
    expect(readQuestionText('who emits the most carbon')).toMatchObject({ is: 'lands', by: 'co2' });
    expect(readQuestionText('где живут дольше всего')).toMatchObject({ is: 'lands', by: 'life_expectancy' });
    expect(readQuestionText('What makes Petra special?')).toEqual({ is: 'about', where: 'Petra' });
  });
});

describe('a question that Jafari Nano has recognized', () => {
  it('becomes one of ours', () => {
    expect(asQuestion('far', ['Осло', 'Берген'], 'долго ли пилить')).toMatchObject({ is: 'far' });
    expect(asQuestion('risk', ['Каракас'], 'можно ли одной гулять')).toMatchObject({ is: 'risk', where: 'Каракас' });
  });
  it('is dropped when there is nothing to ask about', () => {
    expect(asQuestion('height', [], 'как настроение')).toBeNull();
  });
});
