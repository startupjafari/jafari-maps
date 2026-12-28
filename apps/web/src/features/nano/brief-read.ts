const OF = '(?:мо(?:и|их|им|ими|его|ей)\\s+|наш\\p{L}*\\s+|сво\\p{L}*\\s+)?(?:объект|филиал|склад|магазин|офис|точк|мест|сло)\\p{L}*';
const ENDS = `(?:\\s+(?:на\\s+(?:сегодня|день|утро|сегодняшний\\s+день)|за\\s+(?:сутки|день|ночь)|по\\s+${OF}|кажд\\p{L}+\\s+(?:утро|день)|ежедневно))*`;
const RU = new RegExp(`^(?:(?:покажи|дай|сделай|открой|собери|готовь|присылай|включи|настрой|выключи|отключи|мне|пожалуйста|кажд\\p{L}+\\s+(?:утро|день))\\s+)*(?:(?:утренн|ежедневн|дневн|сегодняшн)\\p{L}+\\s+)?сводк\\p{L}*${ENDS}$`, 'iu');
const RU_ASK = new RegExp(`^что\\s+(?:сегодня|нового|нового\\s+сегодня|случилось(?:\\s+за\\s+ночь)?|происходит|там)\\s+(?:по|с|у|на|рядом\\s+с)\\s+(?:мо|наш|сво)\\p{L}+\\s+(?:объект|филиал|склад|магазин|офис|точк|мест)\\p{L}*(?:\\s+сегодня)?$`, 'iu');
const KK = /^(?:(?:бүгінгі|күнделікті|маған)\s+)*(?:таңғы|таңертеңгі|күнделікті|бүгінгі)\s+(?:шолу|есеп|мәлімет|жиынтық)\p{L}*(?:\s+(?:көрсет|бер|дайында|аш|қос|өшір)\p{L}*)?$|^(?:бүгін\s+)?(?:менің\s+|біздің\s+)?(?:нысан|филиал|қойма|дүкен|жер)\p{L}*(?:да|де|та|те|нда|нде)\s+(?:бүгін\s+)?не\s+(?:болып\s+жатыр|болды|жаңалық)\p{L}*$/iu;
const EN = /^(?:(?:show|give|make|open|send|me|my|the|a|please|turn\s+(?:on|off)|set\s+up)\s+)*(?:morning|daily|today['’]?s)\s+(?:brief(?:ing)?|report|summary)(?:\s+(?:for\s+(?:today|my\s+\p{L}+)|every\s+(?:day|morning)|on|off))*$|^what(?:['’]s|\s+is|\s+happened)?(?:\s+(?:new|up|happening|on))?(?:\s+today)?\s+(?:with|at|near|for)\s+(?:my|our)\s+(?:places|branches|objects|sites|stores|shops|offices|warehouses|locations)(?:\s+today)?$/iu;

/** "The morning brief", "what is new at my branches today". */
export const wantsBrief = (text: string) => {
  const s = text.replace(/ё/g, 'е').replace(/[?!.,«»"“”]/g, ' ').replace(/\s+/g, ' ').trim();
  return RU.test(s) || RU_ASK.test(s) || KK.test(s) || EN.test(s);
};
