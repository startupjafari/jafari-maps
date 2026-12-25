import { Button, ConfirmDialog, IconButton, Note, toast } from '@jafari/maps-ui';
import { FileText, FileUp, Pause, Play, Trash2, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { picturesDict } from '../../../i18n/pictures';
import { type DatasetVersion, deletePackage, deleteUpload, type PackageFile, type Upload } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import { Table } from '../Table';
import { type Contents, ContentsDialog } from './dialogs';
import { nameOf, problem } from './parts';
import { Progress } from './Progress';
import { discard, resume, sameFile, send, type Sending, stop, useSendings } from './uploads';
import { reject } from './Versions';

interface Props {
  packages: readonly PackageFile[];
  uploads: readonly Upload[];
  /** Names of the other files that are kept with the packages. */
  taken: readonly string[];
  installed: readonly DatasetVersion[];
  free: number;
  onChange(): Promise<void>;
  onPreview(file: string): void;
}

export function Packages({ packages, uploads, taken, installed, free, onChange, onPreview }: Props) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.center;
  const c = picturesDict[lang];
  const sendings = useSendings();
  const input = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const [problems, setProblems] = useState<string[]>([]);
  const [contents, setContents] = useState<Contents | null>(null);
  const [remove, setRemove] = useState<PackageFile | null>(null);

  const take = (files: File[]) => {
    const bad: string[] = [];
    let left = free;
    const good = files.filter((x) => {
      const begun = uploads.find((u) => sameFile(u, x));
      const need = x.size - (begun?.offset ?? 0);
      if (!/\.(jmp|sqlite)$/i.test(x.name)) bad.push(c.notOurs(x.name));
      else if (!/^[A-Za-z0-9_-][A-Za-z0-9._-]*\.(jmp|sqlite)$/.test(x.name) || x.name.length > 200) bad.push(c.badName(x.name));
      else if (packages.some((p) => p.file === x.name) || taken.includes(x.name)) bad.push(d.exists(x.name));
      else if (need > left) bad.push(d.noSpace(f.bytes(need), f.bytes(left)));
      else {
        left -= need;
        return true;
      }
      return false;
    });
    setProblems(bad);
    if (good.length) send(good);
  };
  const taking = useRef(take);
  taking.current = take;
  // The whole page takes the file: dropped beside the frame, it would open instead of this page and stop other uploads.
  useEffect(() => {
    const files = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files');
    const dragover = (e: DragEvent) => {
      if (!files(e)) return;
      e.preventDefault();
      setOver(true);
    };
    const dragleave = (e: DragEvent) => !e.relatedTarget && setOver(false);
    const drop = (e: DragEvent) => {
      if (!files(e)) return;
      e.preventDefault();
      setOver(false);
      if (!document.querySelector('dialog[open]')) taking.current([...(e.dataTransfer?.files ?? [])]);
    };
    addEventListener('dragover', dragover);
    addEventListener('dragleave', dragleave);
    addEventListener('drop', drop);
    return () => {
      removeEventListener('dragover', dragover);
      removeEventListener('dragleave', dragleave);
      removeEventListener('drop', drop);
    };
  }, []);
  // Begun earlier or on another computer: only the person has the rest of the file.
  const orphans = uploads.filter((u) => !sendings.some((s) => s.id === u.id || sameFile(u, s.file)));
  const has = (id: string, version: string) => installed.some((v) => v.id === id && v.version === version);

  return (
    <div className="stack">
      <div className="dropzone" data-over={over || undefined}>
        <FileUp size={24} aria-hidden />
        <div>
          <b>{over ? d.dropNow : c.drop}</b>
          <p className="muted small">{d.dropHint}</p>
        </div>
        <Button variant="primary" onClick={() => input.current?.click()}>
          {c.choose}
        </Button>
        <input
          ref={input}
          type="file"
          hidden
          multiple
          accept=".jmp,.sqlite"
          onChange={(e) => {
            const files = [...(e.target.files ?? [])];
            e.target.value = '';
            take(files);
          }}
        />
      </div>
      {problems.map((p) => (
        <div key={p} role="alert">
          <Note tone="warning">{p}</Note>
        </div>
      ))}
      {(sendings.length > 0 || orphans.length > 0) && (
        <ul>
          {sendings.map((s) => (
            <SendingRow key={`${s.file.name} ${s.file.size}`} item={s} onGone={() => void onChange()} />
          ))}
          {orphans.map((u) => (
            <Progress key={u.id} title={u.file} value={u.bytes ? u.offset / u.bytes : 0} tone="warning" text={`${d.sending(f.bytes(u.offset), f.bytes(u.bytes))}. ${d.again}`}>
              <IconButton label={`${d.goOn}: ${u.file}`} icon={Play} onClick={() => input.current?.click()} />
              <IconButton
                label={`${d.dropUpload}: ${u.file}`}
                icon={X}
                onClick={() =>
                  void deleteUpload(u.id)
                    .catch((e) => toast(explain(e).title, { tone: 'error' }))
                    .then(onChange)
                }
              />
            </Progress>
          ))}
        </ul>
      )}
      {!packages.length ? (
        <p className="muted empty">{d.noPackages}</p>
      ) : (
        <Table
          label={d.packages}
          rows={packages}
          rowKey={(p) => p.file}
          columns={[
            {
              key: 'package',
              label: d.package,
              cell: (p) => (
                <>
                  {p.info && (
                    <b className="line">
                      {p.info.kind === 'layers' ? t.admin.updates.kindLayers : `${nameOf(p.info.names, lang, p.info.dataset)} ${p.info.version}`}
                    </b>
                  )}
                  <code>{p.file}</code>
                  {!p.info && <span className="line danger">{problem(t, p.error)}</span>}
                </>
              ),
            },
            {
              key: 'kind',
              label: d.kind,
              cell: (p) =>
                !p.info ? (
                  '—'
                ) : p.info.kind === 'layers' ? (
                  p.info.layers?.some((l) => l.base !== null) ? (
                    t.admin.updates.partial
                  ) : (
                    d.full
                  )
                ) : !p.info.needs ? (
                  d.full
                ) : (
                  <>
                    {d.addition(p.info.needs)}
                    {!has(p.info.dataset, p.info.needs) && <span className="line warning">{d.needsFirst(p.info.needs)}</span>}
                  </>
                ),
            },
            {
              key: 'signature',
              label: d.signature,
              cell: (p) => (!p.info ? '—' : p.info.trusted_by ? p.info.trusted_by : <span className="tag tag--warning">{d.unknownKey}</span>),
            },
            { key: 'size', label: d.size, num: true, cell: (p) => <span className="line">{f.bytes(p.bytes)}</span> },
          ]}
          actions={(p) => {
            const i = p.info;
            const map = i?.kind !== 'layers';
            const done = !!i && map && has(i.dataset, i.version);
            return (
              <>
                <Button
                  disabled={!i || done || !i.trusted_by || (map && !!i.needs && !has(i.dataset, i.needs))}
                  aria-label={`${done ? d.installed : t.admin.updates.review}: ${p.file}`}
                  onClick={() => onPreview(p.file)}
                >
                  {done ? d.installed : t.admin.updates.review}
                </Button>
                <IconButton
                  label={`${d.contents}: ${p.file}`}
                  icon={FileText}
                  disabled={!i}
                  onClick={() =>
                    i &&
                    setContents({
                      title: map ? `${nameOf(i.names, lang, i.dataset)} ${i.version}` : p.file,
                      files: i.files,
                      sources: i.sources,
                      signature: { by: i.trusted_by, fingerprint: i.signer },
                    })
                  }
                />
                <IconButton label={`${t.app.delete}: ${p.file}`} icon={Trash2} onClick={() => setRemove(p)} />
              </>
            );
          }}
        />
      )}
      {packages.some((p) => p.info && !p.info.trusted_by) && <Note tone="warning">{d.unknownKeyText}</Note>}
      {contents && <ContentsDialog contents={contents} onClose={() => setContents(null)} />}
      {remove && (
        <ConfirmDialog
          title={d.deletePackage}
          text={d.deletePackageText(remove.file)}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onClose={() => setRemove(null)}
          onConfirm={() =>
            deletePackage(remove.file).then(() => {
              toast(d.deleted);
              return onChange();
            }, reject)
          }
        />
      )}
    </div>
  );
}

function SendingRow({ item: s, onGone }: { item: Sending; onGone(): void }) {
  const t = useT();
  const f = useFormat();
  const d = t.admin.center;
  const { name, size } = s.file;
  const live = s.state === 'sending' || s.state === 'waiting' || s.state === 'queued';
  const why = s.state === 'failed' ? explain(s.error).title : { queued: d.queued, sending: '', waiting: d.waiting, stopped: d.stopped }[s.state];
  const text = d.sending(f.bytes(s.offset), f.bytes(size));
  return (
    <Progress
      title={name}
      value={size ? s.offset / size : 0}
      tone={s.state === 'failed' ? 'danger' : s.state === 'sending' ? 'normal' : s.state === 'queued' ? 'quiet' : 'warning'}
      valueText={text}
      text={
        <>
          <span className="jm-num">{text}</span>
          {why && `. ${why}`}
        </>
      }
    >
      {live ? (
        <IconButton label={`${d.stop}: ${name}`} icon={Pause} onClick={() => stop(s.file)} />
      ) : (
        <IconButton label={`${d.goOn}: ${name}`} icon={Play} onClick={() => resume(s.file)} />
      )}
      <IconButton
        label={`${d.dropUpload}: ${name}`}
        icon={X}
        onClick={() => void discard(s.file).then(onGone, (e) => toast(explain(e).title, { tone: 'error' }))}
      />
    </Progress>
  );
}
