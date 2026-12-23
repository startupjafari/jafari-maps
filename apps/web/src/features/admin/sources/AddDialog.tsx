import { Button, Dialog, Note, Select, TextField } from '@jafari/maps-ui';
import { FileUp, Globe, Layers2 } from 'lucide-react';
import { useRef, useState } from 'react';
import { useT } from '../../../i18n';
import { useFormat } from '../../../lib/format';
import { anyName, FILE_FORMATS, formatOf, importSource, type License, patchSource, type SourceState } from '../../../lib/sources';
import { AudienceField, EMPTY_LICENSE, LicenseFields } from './fields';
import { FormError, refused, sentence } from './parts';
import { SourceForm } from './SourceForm';
import { ThemeDialog } from './ThemeDialog';

interface Props {
  taken: readonly string[];
  sources: readonly SourceState[];
  onClose(): void;
  onSource(s: SourceState): void;
  onTheme(): void;
}

/** Three ways to a new layer; each has its own form. */
export function AddDialog({ taken, sources, onClose, onSource, onTheme }: Props) {
  const t = useT();
  const d = t.admin.sources;
  const [way, setWay] = useState<'address' | 'file' | 'theme' | null>(null);
  if (way === 'address') return <SourceForm taken={taken} onClose={onClose} onDone={onSource} />;
  if (way === 'file') return <ImportDialog onClose={onClose} onDone={onSource} />;
  if (way === 'theme') return <ThemeDialog sources={sources} onClose={onClose} onSaved={onTheme} />;
  return (
    <Dialog title={d.add} closeLabel={t.app.close} onClose={onClose}>
      <ul className="ways">
        {(
          [
            ['address', Globe, d.byAddress, d.byAddressText],
            ['file', FileUp, d.byFile, d.byFileText],
            ['theme', Layers2, d.byTheme, d.byThemeText],
          ] as const
        ).map(([id, Icon, title, text]) => (
          <li key={id}>
            <button type="button" className="way" onClick={() => setWay(id)}>
              <Icon size={22} aria-hidden />
              <span>
                <b>{title}</b>
                <span className="muted small cap">{text}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}

type FileFormat = (typeof FILE_FORMATS)[number];
/** The limit of the server for a file that becomes a source. */
const LIMIT = 64 * 1024 * 1024;

/** With `target` the file becomes its next version, and nothing else is asked. */
export function ImportDialog({ target, onClose, onDone }: { target?: SourceState; onClose(): void; onDone(s: SourceState): void }) {
  const t = useT();
  const f = useFormat();
  const d = t.admin.sources;
  const input = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<File | null>(null);
  const [format, setFormat] = useState<FileFormat>('geojson');
  const [name, setName] = useState('');
  const [license, setLicense] = useState<License>(EMPTY_LICENSE);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog title={target ? d.newFile : d.byFile} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!file) return setError(d.noFile);
          setBusy(true);
          setError(null);
          try {
            const l = target?.definition.license ?? license;
            const title = target ? anyName(target.definition.names, 'ru', target.definition.id) : name.trim();
            let s = await importSource(file, { name: title, format, license: l.id, attribution: l.attribution.trim(), url: l.url, source: target?.definition.id });
            // It is there already: if opening it fails, it stays closed and its page tells so.
            if (!target && open) s = await patchSource(s.definition.id, { access: null }).catch((x) => (refused(x), s));
            onDone(s);
          } catch (x) {
            setError(sentence(x));
            setBusy(false);
          }
        }}
      >
        <div className="stack stack--tight">
          <Button icon={FileUp} block onClick={() => input.current?.click()}>
            {file ? d.otherFile : d.chooseFile}
          </Button>
          <p className="jm-field__hint">{file ? `${file.name}, ${f.bytes(file.size)}` : d.fileHint(f.bytes(LIMIT))}</p>
          <input
            ref={input}
            type="file"
            hidden
            accept=".geojson,.json,.csv,.tsv,.kml,.kmz,.gpx,.xml,.parquet,.geoparquet,.zip,.gpkg"
            onChange={(e) => {
              const picked = e.target.files?.[0];
              e.target.value = '';
              if (!picked) return;
              if (picked.size > LIMIT) return setError(d.fileTooBig(f.bytes(LIMIT)));
              setError(null);
              setFile(picked);
              const guessed = FILE_FORMATS.find((x) => x === formatOf(picked.name));
              if (guessed) setFormat(guessed);
              if (!name) setName(picked.name.replace(/\.[^.]+$/, ''));
            }}
          />
        </div>
        <Select<FileFormat> label={d.format} value={format} onChange={setFormat} options={FILE_FORMATS.map((x) => ({ value: x, label: d.formats[x] }))} />
        {(format === 'csv' || format === 'json' || format === 'xml') && <Note>{d.fileColumns}</Note>}
        {!target && (
          <>
            <TextField label={d.name} value={name} required maxLength={120} onChange={(e) => setName(e.target.value)} />
            <LicenseFields value={license} onChange={setLicense} rights={false} />
            <AudienceField open={open} onChange={setOpen} />
          </>
        )}
        <FormError>{error}</FormError>
        <div className="jm-dialog__foot">
          <Button onClick={onClose}>{t.app.cancel}</Button>
          <Button variant="primary" type="submit" loading={busy}>
            {d.importNow}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
