import { Button, ConfirmDialog, Dialog, IconButton, Note, Select, toast } from '@jafari/maps-ui';
import { Trash2 } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { picturesDict } from '../../../i18n/pictures';
import { pictureDate } from '../../../i18n/satellite';
import { deletePackage, type PictureFile, type PictureFileLayer, startJob } from '../../../lib/datacenter';
import { useFormat } from '../../../lib/format';
import { FormError, sentence } from '../sources/parts';
import { Table } from '../Table';
import { pictureProblem } from './parts';
import { reject } from './Versions';

interface Props {
  files: readonly PictureFile[];
  free: number;
  name(source: string): string;
  onChange(): Promise<void>;
  onJob(): void;
}

/** Files with pictures of many days: what is in them, and the way into a source. */
export function Pictures({ files, free, name, onChange, onJob }: Props) {
  const t = useT();
  const lang = useLang();
  const c = picturesDict[lang];
  const f = useFormat();
  const [open, setOpen] = useState<PictureFile | null>(null);
  const [remove, setRemove] = useState<PictureFile | null>(null);
  const sum = (p: PictureFile, of: (l: PictureFileLayer) => number) => p.layers.reduce((n, l) => n + of(l), 0);
  return (
    <>
      <p className="muted small">{c.hint}</p>
      {!files.length ? (
        <p className="muted empty">{c.empty}</p>
      ) : (
        <Table
          label={c.title}
          rows={files}
          rowKey={(p) => p.file}
          columns={[
            {
              key: 'file',
              label: c.file,
              cell: (p) => (
                <>
                  <code>{p.file}</code>
                  {p.error && <span className="line danger">{pictureProblem(t, lang, p.error)}</span>}
                </>
              ),
            },
            { key: 'whose', label: c.whose, cell: (p) => (p.error ? '—' : p.sources.length ? p.sources.map(name).join(', ') : <span className="warning">{c.nobody}</span>) },
            { key: 'days', label: c.days, num: true, cell: (p) => (p.error ? '—' : <Dates layers={p.layers} />) },
            { key: 'tiles', label: c.tiles, num: true, cell: (p) => (p.error ? '—' : <span className="line">{f.number(sum(p, (l) => l.tiles))}</span>) },
            { key: 'size', label: c.size, num: true, cell: (p) => <span className="line">{f.bytes(p.bytes)}</span> },
          ]}
          actions={(p) => (
            <>
              <Button disabled={!!p.error} aria-label={`${c.review}: ${p.file}`} onClick={() => setOpen(p)}>
                {t.admin.updates.review}
              </Button>
              <IconButton label={`${t.app.delete}: ${p.file}`} icon={Trash2} onClick={() => setRemove(p)} />
            </>
          )}
        />
      )}
      {open && (
        <InstallDialog
          file={open}
          free={free}
          name={name}
          onClose={() => setOpen(null)}
          onStarted={() => {
            setOpen(null);
            onJob();
          }}
        />
      )}
      {remove && (
        <ConfirmDialog
          title={c.deleteTitle}
          text={c.deleteText(remove.file)}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onClose={() => setRemove(null)}
          onConfirm={() =>
            deletePackage(remove.file).then(() => {
              toast(t.admin.center.deleted);
              return onChange();
            }, reject)
          }
        />
      )}
    </>
  );
}

/** Of one layer or of the whole file. The layers may have days in common, so their numbers are not added up. */
function Dates({ layers }: { layers: readonly PictureFileLayer[] }) {
  const lang = useLang();
  const c = picturesDict[lang];
  const f = useFormat();
  const first = layers.flatMap((l) => l.first ?? []).sort()[0];
  const last = layers.flatMap((l) => l.last ?? []).sort().at(-1);
  if (!first || !last) return <>{c.undated}</>;
  const say = (s: string) => pictureDate(lang, Date.parse(s), 'day');
  return (
    <>
      <span className="line">{first === last ? say(first) : c.range(say(first), say(last))}</span>
      {layers.length === 1 && layers[0]!.days > 1 && <span className="line muted">{c.dates(f.number(layers[0]!.days))}</span>}
    </>
  );
}

/** What is in the file and what it would take, before anything is installed. */
function InstallDialog({ file: p, free, name, onClose, onStarted }: { file: PictureFile; free: number; name(source: string): string; onClose(): void; onStarted(): void }) {
  const t = useT();
  const lang = useLang();
  const c = picturesDict[lang];
  const f = useFormat();
  const [source, setSource] = useState(p.sources[0] ?? '');
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const tight = p.bytes > free;
  const start = async () => {
    setBusy(true);
    setRefusal(null);
    try {
      await startJob({ kind: 'pictures', file: p.file, source });
      onStarted();
    } catch (e) {
      setRefusal(sentence(e));
      setBusy(false);
    }
  };
  return (
    <Dialog title={`${c.preview}: ${p.file}`} closeLabel={t.app.close} onClose={onClose}>
      <ul className="plain">
        {p.layers.map((l) => (
          <li key={l.layer} className="plain__stack">
            <code className="wrap">{l.layer}</code>
            <span className="jm-num">
              <Dates layers={[l]} />
            </span>
            <span className="muted small jm-num">
              {c.tiles}: {f.number(l.tiles)}, {f.bytes(l.bytes)}
            </span>
          </li>
        ))}
      </ul>
      <dl className="pairs">
        <div>
          <dt>{c.room}</dt>
          <dd className="jm-num">{c.roomText(f.bytes(p.bytes), f.bytes(free))}</dd>
        </div>
        {p.sources.length === 1 && (
          <div>
            <dt>{c.source}</dt>
            <dd>{name(source)}</dd>
          </div>
        )}
      </dl>
      {p.sources.length > 1 && <Select label={c.source} value={source} options={p.sources.map((s) => ({ value: s, label: name(s) }))} onChange={setSource} />}
      {!p.sources.length ? <Note tone="warning">{c.noSource}</Note> : tight ? <Note tone="warning">{c.noRoom}</Note> : <Note>{c.what}</Note>}
      <FormError>{refusal}</FormError>
      <div className="jm-dialog__foot">
        <Button onClick={onClose}>{source && !tight ? t.app.cancel : t.app.close}</Button>
        {source && !tight && (
          <Button variant="primary" loading={busy} onClick={() => void start()}>
            {c.install}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
