import { createRoot } from 'react-dom/client';
import { App } from './App';
import { TauriApi } from './api';
import './style.css';
const api = new TauriApi();
createRoot(document.getElementById('root')!).render(<App api={api} />);
