import { useT } from '../../i18n';

/** The keys that move the map and the sheets: the same for every world. */
export function Keys() {
  const t = useT();
  return (
    <dl className="keys">
      {(
        [
          [['/'], t.menu.keys.search],
          [['Esc'], t.menu.keys.close],
          [['+', '−'], t.menu.keys.zoom],
          [['←', '→'], t.menu.keys.move],
        ] as const
      ).map(([keys, does]) => (
        <div key={does}>
          <dt>
            {keys.map((k) => (
              <kbd key={k}>{k}</kbd>
            ))}
          </dt>
          <dd>{does}</dd>
        </div>
      ))}
    </dl>
  );
}
