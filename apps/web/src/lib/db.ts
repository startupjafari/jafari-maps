/** A key-value table in IndexedDB: imported layers do not fit localStorage. */
let opened: Promise<IDBDatabase> | null = null;

function open(): Promise<IDBDatabase> {
  opened ??= new Promise((resolve, reject) => {
    const req = indexedDB.open('jafari-maps', 1);
    req.onupgradeneeded = () => req.result.createObjectStore('layers', { keyPath: 'id' });
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => {
      opened = null;
      reject(req.error ?? new Error('IndexedDB'));
    };
  });
  return opened;
}

async function run<T>(mode: IDBTransactionMode, act: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const tx = db.transaction('layers', mode);
    const req = act(tx.objectStore('layers'));
    // A write is safe only when the transaction completes, not when the request does.
    tx.oncomplete = () => resolve(req.result);
    tx.onabort = tx.onerror = () => reject(tx.error ?? new Error('IndexedDB'));
  });
}

export const dbAll = <T>() => run('readonly', (s) => s.getAll() as IDBRequest<T[]>);
export const dbPut = (value: unknown) => run('readwrite', (s) => s.put(value));
export const dbDelete = (id: string) => run('readwrite', (s) => s.delete(id));
