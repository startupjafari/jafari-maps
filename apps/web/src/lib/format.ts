import { useLang, useT } from '../i18n';
import { makeFormat } from '../i18n/quantities';

export const useFormat = () => makeFormat(useLang(), useT().units);
