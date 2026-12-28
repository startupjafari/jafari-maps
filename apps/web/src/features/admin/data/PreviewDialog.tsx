import { Button, Dialog, Note, Switch } from '@jafari/maps-ui';
import { ArrowRight } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { useLoad } from '../../../lib/data';
import { getPreview, isOlder, type LayerPreview, obstacle, replaced, startJob } from '../../../lib/datacenter';
import { useFormat } from '../../../lib/format';
import { anyName } from '../../../lib/sources';
import { Failure } from '../../search/SearchSheet';
import { amountOf, FormError, sentence } from '../sources/parts';
import { TableSkeleton } from '../Table';
import { nameOf, problem } from './parts';

/** What is in the package and what it would change, before anything is touched. */
export function PreviewDialog({ file, tiles, onClose, onStarted }: { file: string; /** Whether a layer is made of pictures. */ tiles(source: string): boolean; onClose(): void; onStarted(): void }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const u = t.admin.updates;
  const c = t.admin.center;
  const { data: p, error, reload } = useLoad(`preview ${file}`, (signal) => getPreview(file, signal));
  const [older, setOlder] = useState(false);
  const [activate, setActivate] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);

  const install = async () => {
    setBusy(true);
    setRefusal(null);
    try {
      await startJob({ kind: 'install', file, ...(older && { allow_older: true }), ...(activate && { activate: true }) });
      onStarted();
    } catch (e) {
      setRefusal(sentence(e));
      setBusy(false);
    }
  };
  if (!p)
    return (
      <Dialog title={u.preview} closeLabel={t.app.close} onClose={onClose}>
        {error ? <Failure error={error} retry={reload} /> : <TableSkeleton />}
      </Dialog>
    );

  const { info, disk } = p;
  const layers = info.kind === 'layers';
  const stop = obstacle(p);
  const ready = !stop && !p.already;
  const old = isOlder(p);
  const cut = layers ? replaced(p) : [];
  const base = layers ? p.layers.some((l) => l.base !== null) : info.needs !== null;
  const facts: [string, string][] = [
    [c.kind, `${layers ? u.kindLayers : u.kindMap}, ${base ? (layers ? u.partial : c.addition(info.needs!)) : c.full}`],
    ...(info.region ? ([[u.region, info.region]] as [string, string][]) : []),
    ...(info.obtained ? ([[u.obtained, f.date(info.obtained, true)]] as [string, string][]) : []),
    [u.packed, f.date(info.packed ?? info.created, true)],
    [u.room, u.roomText(f.bytes(disk.need), f.bytes(disk.free))],
    [u.compatible, stop === 'platform_too_old' || stop === 'package_format' ? u.compatibleNo : u.compatibleYes],
  ];
  return (
    <Dialog title={layers ? file : `${nameOf(info.names, lang, info.dataset)} ${info.version}`} closeLabel={t.app.close} onClose={onClose}>
      <Note tone={info.trusted_by ? 'info' : 'warning'}>
        {info.trusted_by ? c.signedBy(info.trusted_by) : `${c.unknownKey}. ${c.unknownKeyText}`}
        <span className="cap">
          {c.fingerprint}: <code>{info.signer}</code>
        </span>
      </Note>
      <dl className="pairs">
        {facts.map(([k, v]) => (
          <div key={k}>
            <dt>{k}</dt>
            <dd className="jm-num">{v}</dd>
          </div>
        ))}
      </dl>
      <section className="stack stack--tight" aria-labelledby="preview-changes">
        <h3 className="jm-field__label" id="preview-changes">
          {u.changes}
        </h3>
        <ul className="plain">
          {!layers && (
            <li className="plain__stack">
              <b>{nameOf(info.names, lang, info.dataset)}</b>
              <Versions from={p.map?.installed ?? null} to={p.map?.incoming ?? info.version} />
              <span className="muted small">{u.mapStays}</span>
            </li>
          )}
          {p.layers.map((l) => (
            <Layer key={l.source} layer={l} tiles={tiles(l.source)} />
          ))}
          {layers && !p.layers.length && <li className="muted">{u.nothingInside}</li>}
        </ul>
      </section>
      {p.already && !stop && <Note>{u.already}</Note>}
      {stop && stop !== 'untrusted' && (
        <div role="alert">
          <Note tone="warning">{problem(t, stop)}</Note>
        </div>
      )}
      {ready && cut.length > 0 && (
        <Note tone="warning">
          <b>{u.cut(info.region ?? u.cutArea)}</b>
          <span className="cap">{u.cutText(cut.map((l) => anyName(l.names, lang, l.source)).join(', '))}</span>
        </Note>
      )}
      {ready && old && (
        <>
          <Note tone="warning">
            <b>{u.older}</b>
            <span className="cap">{u.olderText}</span>
          </Note>
          <Switch label={u.allowOlder} checked={older} onChange={setOlder} />
        </>
      )}
      {ready && !layers && <Switch label={u.activate} hint={u.activateHint} checked={activate} onChange={setActivate} />}
      <FormError>{refusal}</FormError>
      <div className="jm-dialog__foot">
        <Button onClick={onClose}>{ready ? t.app.cancel : t.app.close}</Button>
        {ready && (
          <Button variant="primary" loading={busy} disabled={old && !older} onClick={() => void install()}>
            {c.install}
          </Button>
        )}
      </div>
    </Dialog>
  );
}

function Versions({ from, to }: { from: string | number | null; to: string | number }) {
  const u = useT().admin.updates;
  return (
    <span className="change jm-num">
      {from ?? u.notInstalled}
      <ArrowRight size={14} aria-label={u.becomes} />
      {to}
    </span>
  );
}

function Layer({ layer: l, tiles }: { layer: LayerPreview; tiles: boolean }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const u = t.admin.updates;
  return (
    <li className="plain__stack">
      <b>{anyName(l.names, lang, l.source)}</b>
      <Versions from={l.installed} to={l.incoming} />
      <span className="muted small jm-num">{u.counts(amountOf(t, l.added, tiles, f.number), amountOf(t, l.changed, tiles, f.number), amountOf(t, l.removed, tiles, f.number))}</span>
      {l.new && l.access !== undefined && (
        <span className="small">
          {u.seenBy}: {!l.access ? <b className="warning">{u.seenAll}</b> : l.access.role === 'viewer' && !l.access.users ? u.seenStaff : t.layers.access.role[l.access.role]}
        </span>
      )}
      {l.older && <span className="warning small">{u.older}</span>}
      {l.error && l.error !== 'older' && <span className="danger small">{problem(t, l.error)}</span>}
    </li>
  );
}
