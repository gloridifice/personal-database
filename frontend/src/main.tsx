import { createRoot } from 'react-dom/client';
import '@astryxdesign/core/reset.css';
import '@astryxdesign/core/astryx.css';
import '@astryxdesign/core/theme.css';
import '../vendor/motion-ui/foundation.css';
import './styles.css';
import App from './App';

const appearance = window.matchMedia('(prefers-color-scheme: dark)');
function applyAppearance() {
  document.documentElement.dataset.theme = appearance.matches ? 'dark' : 'light';
}
appearance.addEventListener('change', applyAppearance);
if (import.meta.hot) import.meta.hot.dispose(() => appearance.removeEventListener('change', applyAppearance));
applyAppearance();

const root = document.getElementById('root');
if (!root) throw new Error('找不到应用挂载点。');
createRoot(root).render(<App />);
