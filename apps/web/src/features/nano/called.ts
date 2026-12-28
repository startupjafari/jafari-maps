import { places } from '../places/store';
import { callOwn } from './names';

/*
 * What the user has saved in "Places" is known to Jafari Nano by its name: `spot`, `namedAs` and `find` take it like any other place, so
 * every kind of request understands "a way home" and "weather at the warehouse". The newest of equal names is meant.
 */
const tell = () => callOwn((places.get().items ?? []).map((p) => ({ name: p.name, at: p.position })));
places.subscribe(tell);
tell();
