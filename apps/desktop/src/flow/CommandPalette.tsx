import { useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { localError, type MaterialDto, type VemiApi } from '../api';
import { FlowDialog } from './FlowDialog';
import './flow.css';

export type FlowSection = 'Главная' | 'Входящие' | 'Память' | 'Поиск' | 'Настройки';
type RecentMaterial = Pick<MaterialDto, 'id' | 'metadata'>;
export function CommandPalette({ api, recent, onClose, onOpen, onNavigate, onQuickCapture }: {
  api: Pick<VemiApi, 'searchMaterials'>; recent: RecentMaterial[]; onClose: () => void;
  onOpen: (id: string) => void; onNavigate: (section: FlowSection) => void; onQuickCapture: () => void;
}) {
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<RecentMaterial[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const request = useRef(0);
  const resultArea = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useEffect(() => () => { request.current++; }, []);
  async function search(event: FormEvent) {
    event.preventDefault();
    const generation = ++request.current;
    if (!query.trim()) { setResults(null); setLoading(false); setError(''); return; }
    setLoading(true); setResults([]); setError('');
    try {
      const page = await api.searchMaterials({ query, limit: 20 });
      if (generation === request.current) setResults(page.items.filter(item => !item.deletedAt));
    } catch (failure) { if (generation === request.current) setError(localError(failure).message); }
    finally { if (generation === request.current) setLoading(false); }
  }
  const displayed = results ?? recent.slice(0, 5);
  return <FlowDialog titleId={titleId} onClose={onClose}>
    <header className="flow-heading"><div><span className="flow-eyebrow">VEMI · ПРОТОТИП</span><h2 id={titleId}>Найти и перейти</h2></div><button onClick={onClose} aria-label="Закрыть палитру">×</button></header>
    <form onSubmit={event => { void search(event); }} className="flow-search"><label className="flow-label">Поиск материалов<input data-initial-focus value={query} maxLength={200} placeholder="Слово, название или тег" onChange={event => {
      request.current++; setQuery(event.target.value); setResults(null); setError(''); setLoading(false);
    }} onKeyDown={event => {
      if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) {
        if (event.key === 'Enter') event.preventDefault();
        return;
      }
      if (event.key === 'ArrowDown') { event.preventDefault(); resultArea.current?.querySelector<HTMLButtonElement>('button')?.focus(); }
    }} /></label><button>Найти</button></form>
    <p className="flow-muted">Enter ищет. Новая заметка создаётся только отдельной командой.</p>
    <div ref={resultArea} aria-busy={loading} aria-label="Результаты палитры" onKeyDown={event => {
      if (!['ArrowDown', 'ArrowUp'].includes(event.key)) return;
      const buttons = Array.from(resultArea.current?.querySelectorAll<HTMLButtonElement>('button') ?? []);
      const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
      if (current < 0 || !buttons.length) return;
      event.preventDefault(); buttons[(current + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length].focus();
    }}>
      <h3>{results === null ? 'Недавно открытые' : 'Результаты поиска'}</h3>
      {loading && <p role="status">Ищем на устройстве…</p>}
      {error && <p role="alert" className="flow-error">{error}</p>}
      {!loading && !error && displayed.length === 0 && <p role="status">{results === null ? 'Открытых материалов пока нет.' : 'Совпадений нет. Попробуйте другое слово.'}</p>}
      {displayed.map(item => <button className="flow-result" key={item.id} onClick={() => onOpen(item.id)}><strong>{item.metadata.title}</strong><span>{item.metadata.project || 'На этом устройстве'}</span></button>)}
    </div>
    <h3>Команды</h3><div className="flow-commands"><button className="flow-primary" onClick={onQuickCapture}>Новая заметка…</button>{(['Главная', 'Входящие', 'Память', 'Поиск', 'Настройки'] as const).map(section => <button key={section} onClick={() => onNavigate(section)}>{section}</button>)}</div>
  </FlowDialog>;
}
