import { api, ApiError, setUnauthorizedHandler } from './api';
import { createStore, useStore } from './store';

export type Role = 'owner' | 'admin' | 'editor' | 'viewer';
export interface User {
  id: string;
  login: string;
  name: string;
  role: Role;
}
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
}

export const session = createStore<Session>({
  status: 'loading',
  user: null,
  organization: null,
  setup: false,
  publicAccess: true,
  serverVersion: null,
});
export const useSession = <R>(select: (s: Session) => R) => useStore(session, select);
export const isAdmin = (u: User | null) => u?.role === 'admin' || u?.role === 'owner';
export const canEditLayers = (u: User | null) => !!u && u.role !== 'viewer';

const accept = (me: Me | null) => session.set({ status: 'ready', user: me?.user ?? null, organization: me?.organization.name ?? null });

export async function loadSession(): Promise<void> {
  session.set({ status: 'loading' });
  try {
    const s = await api<{ setup_required: boolean; public_access: boolean; version: string }>('/auth/status');
    session.set({ setup: s.setup_required, publicAccess: s.public_access, serverVersion: s.version });
    accept(await api<Me>('/auth/me').catch((e: unknown) => {
      if (e instanceof ApiError && e.status === 401) return null;
      throw e;
    }));
  } catch {
    session.set({ status: 'offline' });
  }
}

export async function signIn(login: string, password: string) {
  accept(await api<Me>('/auth/login', { method: 'POST', body: { login, password } }));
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
