import '@jafari/maps-ui/styles.css';
import './styles/app.css';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { Boundary } from './features/Boundary';
import { loadLanguage } from './i18n';
import { settings } from './lib/settings';

const start = settings.get().language;
loadLanguage(start).finally(() =>
  createRoot(document.getElementById('root')!).render(
    <Boundary>
      <App />
    </Boundary>,
  ),
);
