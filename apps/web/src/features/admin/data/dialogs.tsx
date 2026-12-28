import { Button, Dialog, Note, Select } from '@jafari/maps-ui';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { type DataFile, type DatasetVersion, type DataSource, partOf, startJob } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import { sourceName } from '../../../lib/sources';
import { ToggleTile } from '../../ToggleTile';
import { nameOf, partName } from './parts';

export interface Contents {
  title: string;
  files: DataFile[];
  sources: DataSource[];
  /** Only a package has a signature. */
  signature?: { by: string | null; fingerprint?: string };
}

export function ContentsDialog({ contents: c, onClose }: { contents: Contents; onClose(): void }) {
  const t = useT();
  const f = useFormat();
  const d = t.admin.center;
  return (
    <Dialog title={c.title} closeLabel={t.app.close} onClose={onClose}>
      {c.signature && (
        <Note tone={c.signature.by ? 'info' : 'warning'}>
          {c.signature.by ? d.signedBy(c.signature.by) : `${d.unknownKey}. ${d.unknownKeyText}`}
          {c.signature.fingerprint && (
            <span className="cap">
              {d.fingerprint}: <code>{c.signature.fingerprint}</code>
            </span>
          )}
        </Note>
      )}
      <section className="stack stack--tight">
        <h3 className="jm-field__label">{d.files}</h3>
        <ul className="plain">
          {c.files.map((x) => (
            <li key={x.name}>
              <span>
                {partName(t, x.name)} <code>{x.name}</code>
              </span>
              <span className="muted jm-num">{f.bytes(x.bytes)}</span>
            </li>
          ))}
        </ul>
      </section>
      <section className="stack stack--tight">
        <h3 className="jm-field__label">{d.licences}</h3>
        {!c.sources.length && <p className="muted">{d.noLicences}</p>}
        <ul className="plain">
          {c.sources.map((s) => (
            <li key={`${s.id}-${s.version}`} className="plain__stack">
              <b>
                {sourceName(s.id)} <span className="muted jm-num">{s.version}</span>
              </b>
              <span>
                {/^https?:/.test(s.url) ? (
                  <a href={s.url} target="_blank" rel="noopener noreferrer">
                    {s.attribution}
                  </a>
                ) : (
                  s.attribution
                )}
              </span>
              <code>{s.license}</code>
            </li>
          ))}
        </ul>
      </section>
    </Dialog>
  );
}

export function ExportDialog({ version: v, others, onClose, onStarted }: { version: DatasetVersion; others: DatasetVersion[]; onClose(): void; onStarted(): void }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.center;
  const [off, setOff] = useState<readonly string[]>([]);
  const [base, setBase] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const files = v.files.filter((x) => !off.includes(x.name));
  // The manifest and the report travel with any package and are not a choice.
  const choices = v.files.filter((x) => !['report', 'other'].includes(partOf(x.name).part));
  const any = choices.some((x) => !off.includes(x.name));
  return (
    <Dialog title={d.exportTitle(`${nameOf(v.names, lang, v.id)} ${v.version}`)} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!any) return setError(d.exportNone);
          setBusy(true);
          setError(null);
          try {
            await startJob({ kind: 'export', dataset: v.id, version: v.version, ...(off.length && { files: files.map((x) => x.name) }), ...(base && { base }) });
            onStarted();
          } catch (x) {
            const { title, text } = explain(x);
            setError([title, text].filter(Boolean).join('. '));
            setBusy(false);
          }
        }}
      >
        <div className="stack stack--tight">
          <span className="jm-field__label" id="export-parts">
            {d.exportWhat}
          </span>
          <div className="tiles" role="group" aria-labelledby="export-parts">
            {choices.map((x) => {
              const on = !off.includes(x.name);
              return (
                <ToggleTile
                  key={x.name}
                  label={partName(t, x.name)}
                  hint={f.bytes(x.bytes)}
                  checked={on}
                  onChange={() => {
                    setError(null);
                    setOff(on ? [...off, x.name] : off.filter((n) => n !== x.name));
                  }}
                />
              );
            })}
          </div>
        </div>
        {others.length > 0 && (
          <div className="stack stack--tight">
            <Select
              label={d.exportBase}
              value={base}
              onChange={setBase}
              options={[{ value: '', label: d.exportFull }, ...others.map((o) => ({ value: o.version, label: d.exportSince(o.version) }))]}
            />
            {base && <p className="jm-field__hint">{d.exportSinceNote(base)}</p>}
          </div>
        )}
        <p className="muted">{d.exportSize(f.bytes(files.reduce((s, x) => s + x.bytes, 0)))}</p>
        <Note>{d.exportNote}</Note>
        {error && (
          <p className="jm-field__error" role="alert">
            {error}
          </p>
        )}
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {d.exportStart}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
