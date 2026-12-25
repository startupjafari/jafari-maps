import { useLang } from '../../i18n';
import { atmosphereDict } from '../../i18n/atmosphere';

/** For "About": the catalogue asks to be named wherever its stars are shown. */
export function StarCredit() {
  const a = atmosphereDict[useLang()];
  return (
    <div className="section" id="star-credit">
      <h3>{a.starsFrom}</h3>
      <p className="muted small wrap">
        <a className="link" href="https://doi.org/10.3847/1538-3881/ac686d" target="_blank" rel="noopener noreferrer">
          {a.starsText}
        </a>
      </p>
    </div>
  );
}
