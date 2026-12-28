import '@jafari/maps-ui/styles.css';
import './styles/app.css';
import { lazy, Suspense } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { Boundary } from './features/Boundary';
import { loadLanguage } from './i18n';
import { ahead } from './lib/data';
import { EMBED } from './lib/nav';
import { settings } from './lib/settings';

// The engine is the largest file and compiles for long on a weak device: it comes beside the answers of the server, not after them.
// A customer with a link sees one line and needs neither the map nor an account.
const token = /^#arrival=([\w-]{20,100})$/.exec(location.hash)?.[1];
if (!token) {
  void import('@jafari/maps').then((m) => m.warmUp()).catch(() => {});
  ahead();
}
document.documentElement.toggleAttribute('data-embed', EMBED);
const ArrivalPage = lazy(() => import('./features/arrival/Arrival').then((m) => ({ default: m.ArrivalPage })));

const start = settings.get().language;
loadLanguage(start).finally(() =>
  createRoot(document.getElementById('root')!).render(
    <Boundary>
      {token ? (
        <Suspense fallback={null}>
          <ArrivalPage token={token} lang={start} />
        </Suspense>
      ) : (
        <App />
      )}
    </Boundary>,
  ),
);
