import { createRoot } from 'react-dom/client';
import '@fontsource/barlow-condensed/700-italic.css';
import '@fontsource/barlow-condensed/800-italic.css';
import '@fontsource/barlow/600.css';
import '@fontsource/barlow/700-italic.css';
import './style.css';
import App from './App';

createRoot(document.getElementById('root') as HTMLElement).render(<App />);
