import { api, ApiError } from '../../lib/api';
import { session } from '../../lib/session';
import { createStore, useStore } from '../../lib/store';
import { spotOwn } from './names';
import { own } from './own-store';
import { knowCommands } from './self-read';

/** Kinds of requests that an organization can close to a role. The server refuses the data of them; here they are only not offered. */
export const SKILLS = ['model', 'voice', 'devices', 'sites', 'cells', 'events', 'routes', 'commands'] as const;
export type Skill = (typeof SKILLS)[number];
export interface Command {
  id: string;
  name: string;
  requests: string[];
  author: string | null;
}
interface Desk {
  /** Texts of requests that were not understood or were rated are kept for the administrator. */
  journal: boolean;
  closed: readonly Skill[];
  commands: readonly Command[];
}
const START: Desk = { journal: false, closed: [], commands: [] };
export const desk = createStore<Desk>(START);
export const useDesk = <R>(select: (s: Desk) => R) => useStore(desk, select);
export const isClosed = (s: Skill) => desk.get().closed.includes(s);

let whose: string | null = null;
/** Asked for when Jafari Nano is opened. A server of an older version has none of it, and nothing is lost. */
export async function loadDesk() {
  const user = session.get().user?.id ?? '';
  if (whose !== user) (desk.set(START), knowCommands([]));
  whose = user;
  const about = await api<{ journal: boolean; closed: Skill[] }>('/assistant/desk').catch(() => null);
  if (about && whose === user) desk.set({ journal: about.journal === true, closed: Array.isArray(about.closed) ? about.closed : [] });
  if (user && !isClosed('commands')) await loadCommands().catch(() => {});
}
export async function loadCommands() {
  const commands = await api<Command[]>('/assistant/commands');
  if (!Array.isArray(commands)) return;
  desk.set({ commands });
  knowCommands(commands.map((c) => c.name));
}
export async function saveCommand(id: string | null, body: { name: string; requests: string[] }) {
  await api(id ? `/assistant/commands/${id}` : '/assistant/commands', { method: id ? 'PUT' : 'POST', body });
  await loadCommands();
}
export async function deleteCommand(id: string) {
  await api(`/assistant/commands/${id}`, { method: 'DELETE' });
  await loadCommands();
}
export const isTaken = (e: unknown) => e instanceof ApiError && e.code === 'name_taken';

/** Nothing that may be about a table or places of the user goes to the journal, whoever has turned it on. */
export const mayTell = (isOwn: boolean, text: string) => !isOwn && own.get().table === null && !spotOwn(text).length;
/** `true`: the text was kept as well. The server decides that, not the page. */
export async function rate(kind: string, good: boolean, text: string | null): Promise<boolean> {
  const { kept } = await api<{ kept: boolean }>('/assistant/journal', { method: 'POST', body: { kind, good, ...(text && desk.get().journal && { text: text.slice(0, 300) }) } });
  return kept;
}
/** A request that nobody has read. Without the journal not even its number is told. */
export async function tellUnread(text: string): Promise<boolean> {
  if (!desk.get().journal) return false;
  return api<{ kept: boolean }>('/assistant/journal', { method: 'POST', body: { kind: 'unread', text: text.slice(0, 300) } }).then((r) => r.kept, () => false);
}
