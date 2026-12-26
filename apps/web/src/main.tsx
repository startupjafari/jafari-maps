import '@jafari/maps-ui/styles.css';
import './styles/app.css';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { Boundary } from './features/Boundary';
import { loadLanguage } from './i18n';
import { ahead } from './lib/data';
import { EMBED } from './lib/nav';
import { settings } from './lib/settings';

// The engine is the largest file and compiles for long on a weak device: it comes beside the answers of the server, not after them.
void import('@jafari/maps').then((m) => m.warmUp()).catch(() => {});
ahead();
document.documentElement.toggleAttribute('data-embed', EMBED);

const start = settings.get().language;
loadLanguage(start).finally(() =>
  createRoot(document.getElementById('root')!).render(
    <Boundary>
      <App />
    </Boundary>,
  ),
);
