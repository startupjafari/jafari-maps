import type { Language } from '@jafari/maps';
import { LogIn } from 'lucide-react';
import { selfDict } from '../../i18n/nano-self';
import { canEditLayers, session } from '../../lib/session';
import { openAuth } from '../auth/store';
import CommandsView from './CommandsView';
import { cleanText } from './saved';
import { deleteCommand, desk, isTaken, loadCommands, saveCommand } from './self-desk';
import { readSelfAsk } from './self-read';
import type { Answer, Doing } from './turns';
import { did } from './undo';

/** Requests of one command. */
export const MOST_REQUESTS = 12;
/** One a line; a command does not call another one, or itself. */
export const requestsOf = (lines: readonly string[]) => lines.map(cleanText).filter((x) => x && readSelfAsk(x)?.do !== 'command').slice(0, MOST_REQUESTS);

export function listOfCommands(lang: Language): Answer {
  const say = selfDict[lang];
  if (!session.get().user) return { title: say.commands, text: say.commandsSign, actions: [{ label: say.signIn, icon: LogIn, run: openAuth }] };
  return { title: say.commands, text: say.commandsText, view: CommandsView };
}
export async function answerCommands(d: Doing) {
  if (session.get().user) await loadCommands().catch(() => {});
  d.answer(listOfCommands(d.lang));
}
export function runCommand(name: string, d: Doing) {
  const list = requestsOf(desk.get().commands.find((c) => c.name === name)?.requests ?? []);
  if (list.length) d.steps(list);
  else d.answer(listOfCommands(d.lang));
}
/** "Remember the command “morning round”: …; …". */
export async function teach(name: string, list: readonly string[], d: Doing) {
  const say = selfDict[d.lang];
  if (!canEditLayers(session.get().user)) return d.answer({ ...listOfCommands(d.lang), text: session.get().user ? say.commandsViewer : say.commandsSign });
  try {
    await saveCommand(null, { name, requests: requestsOf(list) });
  } catch (e) {
    return d.answer({ title: isTaken(e) ? say.commandTaken : say.commandFailed, text: '', view: CommandsView });
  }
  did({
    what: say.commandSaved(name),
    async undo() {
      const made = desk.get().commands.find((c) => c.name === name);
      if (made) await deleteCommand(made.id);
    },
  });
  d.answer({ title: say.commandSaved(name), text: say.commandsText, view: CommandsView });
}
