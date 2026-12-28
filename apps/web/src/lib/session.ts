import { api, ApiError, setUnauthorizedHandler } from './api';
import { createStore, useStore } from './store';

export type Role = 'owner' | 'admin' | 'editor' | 'viewer';
export interface User {
  id: string;
  login: string;
  name: string;
  role: Role;
  /** Asks for a code from an authenticator application at sign-in. */
  totp?: boolean;
  /** `ldap`: the password and the role come from the directory of the organization. */
  origin?: 'local' | 'ldap';
}
/** How the server is run (`--mode`). */
export const SERVER_MODES = ['online', 'on-premise', 'air-gapped'] as const;
export type ServerMode = (typeof SERVER_MODES)[number];
export interface Me {
  user: User;
  organization: { id: string; name: string };
}
interface Session {
  status: 'loading' | 'ready' | 'offline';
  user: User | null;
  organization: string | null;
  /** The server has no owner yet: the first visitor creates one. */
  setup: boolean;
  publicAccess: boolean;
  serverVersion: string | null;
  mode: ServerMode | null;
  /** People may sign in with their directory account. */
  ldap: boolean;
}

export const session = createStore<Session>({
  status: 'loading',
  user: null,
  organization: null,
  setup: false,
  publicAccess: true,
  serverVersion: null,
  mode: null,
  ldap: false,
});
export const useSession = <R>(select: (s: Session) => R) => useStore(session, select);
export const isAdmin = (u: User | null) => u?.role === 'admin' || u?.role === 'owner';
export const canEditLayers = (u: User | null) => !!u && u.role !== 'viewer';

const accept = (me: Me | null) => session.set({ status: 'ready', user: me?.user ?? null, organization: me?.organization.name ?? null });

export async function loadSession(): Promise<void> {
  session.set({ status: 'loading' });
  try {
    // Both at once: the second answer is worth nothing without the first, but it is not waited for in vain.
    const me = api<Me>('/auth/me').catch((e: unknown) => {
      if (e instanceof ApiError && e.status === 401) return null;
      throw e;
    });
    me.catch(() => {});
    const s = await api<{ setup_required: boolean; public_access: boolean; version: string; mode?: string; ldap?: boolean; offline?: true }>('/auth/status');
    // A kept copy of the start of the program, public/sw.js: who is signed in is asked when the server is back.
    if (s.offline) addEventListener('online', () => void loadSession(), { once: true });
    session.set({ setup: s.setup_required, publicAccess: s.public_access, serverVersion: s.version, mode: SERVER_MODES.find((m) => m === s.mode) ?? null, ldap: s.ldap ?? false });
    accept(await me);
  } catch {
    session.set({ status: 'offline' });
  }
}

/** `totp`: a code from the application or a recovery code. */
export async function signIn(login: string, password: string, totp?: string) {
  accept(await api<Me>('/auth/login', { method: 'POST', body: { login, password, ...(totp && { totp }) } }));
}
export async function createOwner(body: { token: string; organization: string; login: string; name: string; password: string }) {
  accept(await api<Me>('/auth/setup', { method: 'POST', body }));
  session.set({ setup: false });
}
export async function signOut() {
  await api('/auth/logout', { method: 'POST' });
  accept(null);
}

/** Called once when the server stops recognizing a session the page relies on. */
export function onSessionEnd(f: () => void) {
  setUnauthorizedHandler(() => {
    if (!session.get().user) return;
    accept(null);
    f();
  });
}

export const changePassword = (current: string, next: string) =>
  api<void>('/auth/password', { method: 'POST', body: { current, new: next } });

export const beginTotp = (password: string) => api<{ secret: string; uri: string }>('/auth/totp/begin', { method: 'POST', body: { password } });
export async function confirmTotp(code: string) {
  const { recovery_codes } = await api<{ recovery_codes: string[] }>('/auth/totp/confirm', { method: 'POST', body: { code } });
  setTotp(true);
  return recovery_codes;
}
export async function disableTotp(password: string, code: string) {
  await api<void>('/auth/totp/disable', { method: 'POST', body: { password, code } });
  setTotp(false);
}
function setTotp(totp: boolean) {
  const { user } = session.get();
  if (user) session.set({ user: { ...user, totp } });
}
