import { Skeleton } from '@jafari/maps-ui';
import type { ReactNode } from 'react';
import { useT } from '../../i18n';

export interface Column<T> {
  key: string;
  label: string;
  cell(row: T): ReactNode;
  num?: boolean;
  /** One of a few short words: it is never broken in the middle, long names of the neighbours are. */
  word?: boolean;
}

/** A table that becomes a list of cards on a narrow screen (labels come from data-label). */
export function Table<T>({ label, rows, columns, rowKey, actions }: { label: string; rows: readonly T[]; columns: readonly Column<T>[]; rowKey(r: T): string; actions?(r: T): ReactNode }) {
  return (
    <table className="table" aria-label={label}>
      <thead>
        <tr>
          {columns.map((c) => (
            <th key={c.key} scope="col">
              {c.label}
            </th>
          ))}
          {actions && <td />}
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={rowKey(r)}>
            {columns.map((c) => (
              <td key={c.key} data-label={c.label} className={c.num ? 'jm-num' : c.word ? 'table__word' : undefined}>
                <div>{c.cell(r)}</div>
              </td>
            ))}
            {actions && <td className="table__actions">{actions(r)}</td>}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export function TableSkeleton() {
  const t = useT();
  return (
    <div className="stack" role="status" aria-label={t.app.loading}>
      {[0, 1, 2, 3].map((i) => (
        <Skeleton key={i} height={40} />
      ))}
    </div>
  );
}
