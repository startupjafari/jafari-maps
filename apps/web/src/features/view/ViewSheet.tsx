import { Select } from '@jafari/maps-ui';
import { useLang, useT } from '../../i18n';
import { can, datasets, useDataset } from '../../lib/data';
import { refine } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { isWorld } from '../../lib/world';
import { Sheet } from '../Sheet';
import { StylePicker } from './StylePicker';

/** Only what is a matter of taste: all the map can show is shown, and its quality finds itself (map/quality.ts). */
export default function ViewSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const list = useStore(datasets, (d) => d.list);
  const dataset = useDataset();
  const usable = (list ?? []).filter((d) => can(d, 'tiles'));
  return (
    <Sheet id="view" title={t.view.title} onClose={onClose}>
      <div className="section">
        <h3>{t.view.theme}</h3>
        <StylePicker />
      </div>
      {usable.length > 1 && dataset && !isWorld(dataset) && (
        <div className="section">
          <Select
            label={t.view.dataset}
            value={dataset.id}
            options={usable.map((d) => ({ value: d.id, label: d.names?.[lang] ?? d.id }))}
            onChange={(id) => {
              refine({ dataset: id, camera: null });
              datasets.set({ current: usable.find((d) => d.id === id) ?? dataset, home: null });
            }}
          />
        </div>
      )}
    </Sheet>
  );
}
