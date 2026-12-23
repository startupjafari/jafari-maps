import type { DatasetInfo } from '@jafari/maps';
import { Button, Note, State } from '@jafari/maps-ui';
import { Database } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { can, CAPABILITIES, datasets, loadDatasets, useDataset } from '../../lib/data';
import { go } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { Credits, datasetName } from '../DatasetFacts';
import { Failure } from '../search/SearchSheet';
import { Table, TableSkeleton } from './Table';

export function DataTab() {
  const t = useT();
  const lang = useLang();
  const d = t.admin.data;
  const { list, error } = useStore(datasets, (s) => s);
  const current = useDataset();
  if (error) return <Failure error={error} retry={() => void loadDatasets(current?.id ?? null)} />;
  if (!list) return <TableSkeleton />;
  const area = ({ bbox: [w, s, e, n] }: DatasetInfo) => (
    <>
      <span className="line">{`${s.toFixed(1)}…${n.toFixed(1)}° N`}</span>
      <span className="line">{`${w.toFixed(1)}…${e.toFixed(1)}° E`}</span>
    </>
  );
  return (
    <>
      <Note>{d.cli}</Note>
      {!list.length ? (
        <State icon={Database} title={d.empty} text={d.emptyText} />
      ) : (
        <Table
          label={t.admin.tabs.data}
          rows={list}
          rowKey={(r) => `${r.id}-${r.version}`}
          columns={[
            {
              key: 'name',
              label: t.view.dataset,
              cell: (r) => (
                <>
                  <b>{datasetName(r, lang)}</b> <code>{r.id}</code>
                </>
              ),
            },
            { key: 'version', label: d.version, num: true, cell: (r) => <span className="line">{r.version}</span> },
            { key: 'zoom', label: d.zoom, num: true, cell: (r) => `${r.min_zoom}–${r.max_zoom}` },
            { key: 'area', label: d.area, num: true, cell: area },
            { key: 'has', label: d.has, cell: (r) => CAPABILITIES.filter((c) => can(r, c)).map((c) => t.data.capabilities[c]).join(', ') || '—' },
            { key: 'sources', label: d.sources, cell: (r) => <Credits dataset={r} /> },
          ]}
          actions={(r) =>
            r.id === current?.id ? (
              <span className="muted">{d.active}</span>
            ) : (
              can(r, 'tiles') && (
                <Button
                  onClick={() => {
                    datasets.set({ current: r });
                    go({ admin: null, dataset: r.id, camera: null });
                  }}
                >
                  {d.open}
                </Button>
              )
            )
          }
        />
      )}
    </>
  );
}
