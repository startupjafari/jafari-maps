import { readBizText } from './biz-read';
import { own } from './own-store';
import type { Reader } from './turns';

/** "Where do our branches take clients from each other", "where is nothing of ours". */
export const readBiz: Reader = (text) => {
  const ask = readBizText(text);
  if (!ask) return null;
  // A table that has districts itself is added up by them, ask-own.ts; without a table there are no sales.
  if (ask.do === 'sales' && !/жител|душ|человек|тұрғын|жан\s|capita|person|resident/iu.test(text) && (!own.get().table || own.get().table!.columns.some((c) => /район|аудан|district/iu.test(c.label)))) return null;
  return (d) => import('./biz-run').then((m) => m.carry(d, ask));
};
