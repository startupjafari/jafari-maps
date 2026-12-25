import { Button } from '@jafari/maps-ui';
import { useLang, useT } from '../../../i18n';
import { pictureDate } from '../../../i18n/satellite';
import { useFormat } from '../../../lib/format';
import { go } from '../../../lib/nav';
import { hasDate, isRaster, type SourceState } from '../../../lib/sources';
import { amountOf, nameOfSource, StatusTag } from '../sources/parts';
import { Table } from '../Table';

/** Every layer that has data here, and how fresh it is. */
export function Layers({ list }: { list: readonly SourceState[] }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.sources;
  const u = t.admin.updates;
  const rows = list.filter((s) => s.current);
  if (!rows.length) return <p className="muted empty">{u.noLayers}</p>;
  const time = (x: number | null) => <span className="line">{x ? f.date(x * 1000, true) : '—'}</span>;
  return (
    <Table
      label={u.layers}
      rows={rows}
      rowKey={(s) => s.definition.id}
      columns={[
        { key: 'name', label: u.layer, cell: (s) => <b>{nameOfSource(s, lang)}</b> },
        { key: 'state', label: d.state, cell: (s) => <StatusTag status={s.status} /> },
        { key: 'version', label: t.admin.center.version, num: true, cell: (s) => <span className="line">{s.current!.version}</span> },
        { key: 'objects', label: d.objects, num: true, cell: (s) => <span className="line">{amountOf(t, s.current!.objects, isRaster(s), f.number)}</span> },
        { key: 'observed', label: d.observed, num: true, cell: (s) => (hasDate(s) ? <span className="line">{pictureDate(lang, s.current!.observed! * 1000, s.definition.raster?.dated ?? 'day')}</span> : time(s.current!.observed)) },
        { key: 'fetched', label: d.fetched, num: true, cell: (s) => time(s.current!.fetched) },
      ]}
      actions={(s) => (
        <Button aria-label={`${u.versionsOf}: ${nameOfSource(s, lang)}`} onClick={() => go({ admin: 'sources', source: s.definition.id })}>
          {u.versionsOf}
        </Button>
      )}
    />
  );
}
