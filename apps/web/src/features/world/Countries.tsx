import { Button, Select } from '@jafari/maps-ui';
import { useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { can, CAPABILITIES } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { sourceName } from '../../lib/sources';
import { landsOf, nameIn, useRegion, type WorldInfo, type WorldMember } from '../../lib/world';

/** What the one map is made of: every country with its date, size and licences, and what is not there. */
export function Countries({ info, onGo }: { info: WorldInfo; onGo?(m: WorldMember): void }) {
  const t = useT();
  const w = t.world;
  const lang = useLang();
  const f = useFormat();
  const region = useRegion();
  const { members, missing } = useMemo(() => {
    const by = (a: { id: string; names?: WorldMember['names'] }, b: typeof a) => nameIn(a.names, lang, a.id).localeCompare(nameIn(b.names, lang, b.id), lang);
    return { members: [...info.members].sort(by), missing: [...info.missing].sort(by) };
  }, [info, lang]);
  const total = info.members.reduce((n, m) => n + m.bytes, info.base.bytes);
  return (
    <>
      <p className="muted small">
        {members.length ? `${w.installed(members.length, landsOf(members))}. ${w.size}: ${f.bytes(total)}.` : w.none}
      </p>
      {onGo && members.length > 1 && (
        <Select
          label={w.country}
          value={region?.dataset ?? ''}
          options={[...(region?.dataset ? [] : [{ value: '', label: w.choose }]), ...members.map((m) => ({ value: m.id, label: nameIn(m.names, lang, m.id) }))]}
          onChange={(id) => {
            const m = members.find((x) => x.id === id);
            if (m) onGo(m);
          }}
        />
      )}
      <ul className="countries">
        {[...members, info.base].map((m) => (
          <li key={m.id}>
            <details>
              <summary>
                <b>{m === info.base ? w.base : nameIn(m.names, lang, m.id)}</b>
                <span className="muted small jm-num">
                  {f.date(Date.parse(m.created))}, {f.bytes(m.bytes)}
                </span>
              </summary>
              <dl className="facts facts--flush">
                <div className="fact">
                  <dt>{w.has}</dt>
                  <dd>{CAPABILITIES.filter((c) => can(m, c)).map((c) => t.data.capabilities[c].toLowerCase()).join(', ')}</dd>
                </div>
                <div className="fact">
                  <dt>{w.sources}</dt>
                  <dd>
                    {m.sources.map((s) => (
                      <span key={s.id} className="cap small">
                        <a className="link" href={/^https?:/.test(s.url) ? s.url : undefined} target="_blank" rel="noopener noreferrer">
                          {sourceName(s.id)}
                        </a>{' '}
                        <span className="muted">
                          {s.version}, {s.license}
                        </span>
                      </span>
                    ))}
                  </dd>
                </div>
              </dl>
              {onGo && m !== info.base && (
                <Button onClick={() => onGo(m)}>{w.go}</Button>
              )}
            </details>
          </li>
        ))}
      </ul>
      {missing.length > 0 && (
        <details className="countries__missing">
          <summary>
            {w.missing}: <span className="jm-num">{missing.length}</span>
          </summary>
          <p className="muted small">{w.missingText}</p>
          <p className="small">{missing.map((m) => nameIn(m.names, lang, m.id)).join(', ')}</p>
        </details>
      )}
      {info.apart.length > 0 && (
        <p className="muted small">
          {w.apart}: {info.apart.join(', ')}. {w.apartText}
        </p>
      )}
    </>
  );
}
