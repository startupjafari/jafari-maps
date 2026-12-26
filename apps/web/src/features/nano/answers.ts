import type { Reader } from './turns';

/** Questions about the data: the coldest city, is it dangerous there, what to take along. */
export const readQuestion: Reader = () => null;

/** What neither the readers nor the plan of the model have understood; `false`: there is nothing to say either. */
export const answerFreely = async (_d: import('./turns').Doing): Promise<boolean> => false;
