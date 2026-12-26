import type { Language } from '@jafari/maps';

const ru = {
  speak: 'Сказать голосом',
  asking: 'Разрешите браузеру микрофон',
  listening: 'Слушаю… Говорите',
  hearing: 'Слышу вас',
  reading: 'Разбираю слова…',
  finish: 'Готово, показать',
  cancel: 'Отменить запись',
  private: 'Звук разбирает ваш сервер и не сохраняет',
  aloud: 'Читать ответы вслух',
  problems: {
    denied: 'Браузеру запрещён микрофон. Разрешите его в настройках сайта — значок слева от адреса — и нажмите ещё раз.',
    noMicrophone: 'Микрофон не найден. Подключите его или напишите просьбу.',
    busy: 'Микрофон не отвечает. Возможно, он занят другой программой.',
    silence: 'Ничего не слышно. Нажмите на микрофон и скажите, что показать.',
    unclear: 'Не разобрал слов. Скажите ещё раз или напишите.',
    unavailable: 'Сервер сейчас не разбирает речь. Напишите просьбу.',
    check: 'Проверьте слова: на этом языке я слышу с ошибками. Исправьте и отправьте.',
  },
};
export type VoiceDict = typeof ru;

const kk: VoiceDict = {
  speak: 'Дауыспен айту',
  asking: 'Браузерге микрофонды рұқсат етіңіз',
  listening: 'Тыңдап тұрмын… Айтыңыз',
  hearing: 'Сізді естіп тұрмын',
  reading: 'Сөздерді танып жатырмын…',
  finish: 'Дайын, көрсету',
  cancel: 'Жазуды болдырмау',
  private: 'Дыбысты сіздің серверіңіз таниды және сақтамайды',
  aloud: 'Жауаптарды дауыстап оқу',
  problems: {
    denied: 'Браузерге микрофон тыйым салынған. Сайт баптауларында — мекенжайдың сол жағындағы белгі — рұқсат беріп, қайта басыңыз.',
    noMicrophone: 'Микрофон табылмады. Оны қосыңыз немесе өтінішті жазыңыз.',
    busy: 'Микрофон жауап бермейді. Оны басқа бағдарлама пайдаланып тұрған болуы мүмкін.',
    silence: 'Ештеңе естілмейді. Микрофонды басып, не көрсету керегін айтыңыз.',
    unclear: 'Сөздерді түсінбедім. Қайта айтыңыз немесе жазыңыз.',
    unavailable: 'Сервер қазір сөзді танымайды. Өтінішті жазыңыз.',
    check: 'Сөздерді тексеріңіз: қазақ тілін әзірге қатемен естимін. Түзетіп, жіберіңіз.',
  },
};

const en: VoiceDict = {
  speak: 'Say it',
  asking: 'Let the browser use the microphone',
  listening: 'Listening… Speak now',
  hearing: 'I hear you',
  reading: 'Making out the words…',
  finish: 'Done, show it',
  cancel: 'Cancel the recording',
  private: 'Your own server reads the sound and does not keep it',
  aloud: 'Read answers aloud',
  problems: {
    denied: 'The browser is not allowed to use the microphone. Allow it in the settings of the site, left of the address, and press again.',
    noMicrophone: 'No microphone was found. Connect one or write the request.',
    busy: 'The microphone does not answer. Another program may be using it.',
    silence: 'Nothing was heard. Press the microphone and say what to show.',
    unclear: 'The words were not clear. Say it again or write it.',
    unavailable: 'The server does not understand speech now. Write the request.',
    check: 'Check the words: I still mishear this language. Correct them and send.',
  },
};

export const voiceDict: Record<Language, VoiceDict> = { ru, kk, en };
