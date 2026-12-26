import { Button } from '@jafari/maps-ui';
import { ArrowRight } from 'lucide-react';
import { useLang } from '../../i18n';
import { mindDict } from '../../i18n/nano-mind';
import { show } from './show';
import { useNano } from './store';

/** The second thing of a request like "show Osaka and make a report on it": the first is looked at in peace. */
export default function Next() {
  const next = useNano((s) => s.next);
  const d = mindDict[useLang()];
  if (!next) return null;
  return (
    <Button variant="primary" icon={ArrowRight} onClick={() => void show(next)}>
      {d.next(next)}
    </Button>
  );
}
