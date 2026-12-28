import type { Padding } from '@jafari/maps';
import { isPhone } from '../../lib/media';

/** Where the other world stands: the upper right corner under the islands, whatever is open. A sheet comes over it and does not move it.
    The engine puts it there by what the padding leaves free, crates/mapengine/src/engine/company.rs. */
export const ballPadding = (): Required<Padding> => ({ top: isPhone() ? 102 : 76, right: 0, bottom: 0, left: 0 });
