import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { QuickCapture } from './QuickCapture';
import { CommandPalette } from './CommandPalette';
import { SyntheticFlowApi, syntheticNow, syntheticRecall } from './fixtures';
import { rankRecall } from './recall';
import './flow.css';

function FlowHarness() {
  const [api] = useState(() => new SyntheticFlowApi());
  const [modal, setModal] = useState<'capture' | 'palette' | null>(null);
  const [theme, setTheme] = useState<'light' | 'dark'>('light');
  const [notice, setNotice] = useState('Это отдельный прототип. Все материалы ниже синтетические; настоящий Vault не подключён.');
  const [mode, setMode] = useState(api.mode);
  const [visible, setVisible] = useState(api.items);
  const suggestions = rankRecall(syntheticRecall, syntheticNow, '2026-10-13');
  return <div className="flow-harness" data-theme={theme}>
    <main><span className="flow-eyebrow">VEMI FLOW · SYNTHETIC HARNESS</span><h1>Меньше действий. Больше сохранённых мыслей.</h1><p role="status">{notice}</p>
      <div className="flow-actions"><button className="flow-primary" onClick={() => setModal('capture')}>Записать мысль</button><button onClick={() => setModal('palette')}>Открыть палитру</button><button onClick={() => setTheme(theme === 'light' ? 'dark' : 'light')}>Тема: {theme === 'light' ? 'светлая' : 'тёмная'}</button></div>
      <label>Синтетический исход сохранения <select value={mode} onChange={event => { const next = event.target.value as typeof mode; setMode(next); api.mode = next; }}><option value="success">Успех</option><option value="slow-success">Отложенный успех · loading</option><option value="denied">Отказ в записи</option><option value="lost-response">Сохранено, ответ потерян</option></select></label>
      <h2>Вернуться к важному · концепция Recall</h2><p>Фиксированное время сценария: 13 октября 2026. Никаких LLM или фонового наблюдения.</p>{suggestions.map(item => <article className="flow-tile" key={item.id}><strong>{item.title}</strong><p>{item.reason}</p></article>)}
      <h2>Синтетические входящие</h2>{visible.map(item => <article className="flow-tile" key={item.id}><strong>{item.metadata.title}</strong><p>{item.body || item.url}</p></article>)}
      {modal === 'capture' && <QuickCapture api={api} onClose={() => setModal(null)} onReviewInbox={() => { setVisible([...api.items]); setNotice('Синтетические входящие обновлены. Проверьте запись перед повтором.'); setModal(null); }} draftKey="vemi.flow.harness.capture.v1" />}
      {modal === 'palette' && <CommandPalette api={api} recent={api.items.slice(0, 5)} onClose={() => setModal(null)} onQuickCapture={() => setModal('capture')} onNavigate={section => { setNotice(`Прототип перехода: ${section}. Production навигация не менялась.`); setVisible([...api.items]); setModal(null); }} onOpen={id => { const item = api.items.find(item => item.id === id); setNotice(`Выбран синтетический материал: ${item?.metadata.title ?? id}`); setModal(null); }} />}
    </main>
  </div>;
}
createRoot(document.getElementById('root')!).render(<FlowHarness />);
