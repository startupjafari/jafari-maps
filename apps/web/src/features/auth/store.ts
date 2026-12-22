import { createStore, useStore } from '../../lib/store';

const auth = createStore<{ open: boolean }>({ open: false });
export const useAuthOpen = () => useStore(auth, (s) => s.open);
export const openAuth = () => auth.set({ open: true });
export const closeAuth = () => auth.set({ open: false });
