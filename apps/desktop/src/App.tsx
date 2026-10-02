import { useState, useEffect, useCallback, useRef, type FormEvent } from 'react';
import { localError, type VemiApi, type MaterialDto, type MetadataDto, type ActionInput, type PolicyDto, type CommandError } from './api';
import type { OriginalInfo } from '../../../bindings/types';

type View = 'Главная' | 'Входящие' | 'Память' | 'Поиск' | 'Настройки';
const views: View[] = ['Главная', 'Входящие', 'Память', 'Поиск', 'Настройки'];
function metadata(title: string): MetadataDto { return { title, category: '', project: '', tags: [] }; }
export function App({ api }: { api: VemiApi }) {
  const [view, setView] = useState<View>('Главная');
  const [items, setItems] = useState<MaterialDto[]>([]);
  const [selected, setSelected] = useState<MaterialDto | null>(null);
  const [selectionSerial, setSelectionSerial] = useState(0);
  const [error, setError] = useState<CommandError | null>(null);
  const [title, setTitle] = useState('');
  const [body, setBody] = useState('');
  const [url, setUrl] = useState('');
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [offset, setOffset] = useState(0);
  const [next, setNext] = useState<number | null>(null);
  const [notice, setNotice] = useState('');
  const generation = useRef(0);
  const refresh = useCallback(async () => {
    const current = ++generation.current;
    setLoading(true);
    try {
      const page = view === 'Поиск'
        ? await api.searchMaterials({ query, limit: 100 })
        : await api.listMaterials({ offset, limit: 30, memoryOnly: view === 'Память' });
      if (current === generation.current) { setItems(page.items); setNext(page.nextOffset); }
    } catch (e) { if (current === generation.current) setError(localError(e)); }
    finally { if (current === generation.current) setLoading(false); }
  }, [api, offset, query, view]);
  useEffect(() => { void refresh(); }, [refresh]);
  useEffect(() => {
    let active = true;
    void api.status().then(s => { if (active && s.contractVersion !== 1) setError({ code: 'invalid', message: 'Обновите приложение: версия данных не поддерживается.' }); }).catch(e => { if (active) setError(localError(e)); });
    return () => { active = false; };
  }, [api]);
  useEffect(() => {
    let active = true;
    let remove: (() => void)[] = [];
    void api.subscribe(() => { if (active) { void refresh(); setNotice('Список обновлён. Открытые поля сохраняются до вашего действия.'); } }, e => { if (active) setError(e); })
      .then(fns => { if (active) remove = fns; else fns.forEach(fn => fn()); })
      .catch(e => { if (active) setError(localError(e)); });
    return () => { active = false; remove.forEach(fn => fn()); };
  }, [api, refresh]);
  async function operate(operation: () => Promise<MaterialDto>, clearCapture = false) {
    setBusy(true); setError(null);
    try {
      const material = await operation();
      setSelected(material.deletedAt ? null : material);
      if (clearCapture) { setTitle(''); setBody(''); setUrl(''); }
      await refresh();
      return material;
    } catch (e) { const issue = localError(e); if (issue.code !== 'cancelled') setError(issue); }
    finally { setBusy(false); }
  }
  async function open(id: string) {
    setError(null);
    try { setSelected(await api.getMaterial(id)); setSelectionSerial(n => n + 1); } catch (e) { setError(localError(e)); }
  }
  function capture(e: FormEvent) {
    e.preventDefault();
    void operate(() => url.trim()
      ? api.captureUrl({ metadata: metadata(title), url: url.trim(), body })
      : api.captureText({ metadata: metadata(title), body }), true);
  }
  return <div className="layout">
    <nav aria-label="Разделы"><div className="brand">Vemi<span>Desktop</span></div><p className="offline">На вашем устройстве</p>
      {views.map(v => <button key={v} aria-current={view === v ? 'page' : undefined} onClick={() => { setView(v); setOffset(0); setError(null); }}>{v}</button>)}
      <small>Локальная основа · v1<br />Без обязательного аккаунта</small>
    </nav>
    <main><header><h1>{view}</h1><span className="badge">Offline · local-first</span></header>
      {error && <div role="alert" className="error">{error.message}{error.code === 'conflict' && <p>Обновление открытого материала заменит несохранённые поля. Сохраните нужный текст перед обновлением.</p>}</div>}
      {notice && <p role="status" className="notice">{notice}</p>}
      {view === 'Главная' && <section><h2>Сохранить материал</h2><form onSubmit={capture}>
        <label>Название<input required maxLength={200} value={title} onChange={e => setTitle(e.target.value)} /></label>
        <label>Текст<textarea required={!url.trim()} maxLength={1024 * 1024} value={body} onChange={e => setBody(e.target.value)} /></label>
        <label>URL (необязательно)<input type="url" maxLength={4096} value={url} onChange={e => setUrl(e.target.value)} placeholder="https://…" /></label>
        <div className="actions"><button className="primary" disabled={busy}>Сохранить локально</button><button type="button" disabled={busy} onClick={() => void operate(() => api.captureFile({ metadata: metadata(title.trim() || 'Локальный файл') }), true)}>Добавить файл</button></div>
      </form><p className="hint">Файл копируется в локальное хранилище. URL сохраняется без загрузки страницы.</p></section>}
      {view === 'Поиск' && <section><form onSubmit={e => { e.preventDefault(); void refresh(); }}><label>Поиск по тексту и metadata<input value={query} maxLength={500} onChange={e => setQuery(e.target.value)} /></label><button className="primary">Найти</button></form><p className="hint">Локальный полнотекстовый поиск. Semantic модель пока не подключена.</p></section>}
      {view === 'Настройки' && <section><h2>Хранение и разрешения</h2><p>По умолчанию всё остаётся на устройстве. Sync и cloud AI пока не подключены. Их разрешения независимы и сами не отправляют данные.</p><p>Выберите Material ниже; его разрешения доступны в открытой карточке.</p><p className="hint">Исходный текст и подтверждённая память — в Markdown. SQLite хранит индекс и состояние. Удаление сохраняет оригиналы.</p></section>}
      <section aria-label="Список материалов"><h2>{view === 'Память' ? 'Подтверждённые материалы' : view === 'Поиск' ? 'Результаты' : 'Материалы'}</h2>
        {loading && <p role="status">Загрузка…</p>}
        {!loading && items.length === 0 && <p className="empty">Пока ничего нет.</p>}
        <div className="materials">{items.map(m => <button className="card" key={m.id} data-material-id={m.id} onClick={() => void open(m.id)}><strong>{m.metadata.title}</strong><span>{m.kind} · {m.confirmed ? 'Память' : 'Входящие'} · {m.policy.syncAllowed || m.policy.cloudAiAllowed ? 'Разрешения изменены' : 'Только локально'}</span></button>)}</div>
        <div className="actions">{offset > 0 && <button onClick={() => setOffset(Math.max(0, offset - 30))}>Назад</button>}{next !== null && view !== 'Поиск' && <button onClick={() => setOffset(next)}>Следующая страница</button>}</div>
      </section>
    </main>
    {selected && <Detail key={`${selected.id}-${selectionSerial}`} material={selected} api={api} busy={busy} operate={operate} reload={() => void open(selected.id)} report={e => setError(localError(e))} />}
  </div>;
}
function Detail({ material: m, api, busy, operate, reload, report }: {
  material: MaterialDto; api: VemiApi; busy: boolean;
  operate: (fn: () => Promise<MaterialDto>) => Promise<MaterialDto | undefined>;
  reload: () => void; report: (e: unknown) => void;
}) {
  const [fields, setFields] = useState(m.metadata);
  const [tagInput, setTagInput] = useState(m.metadata.tags.join(', '));
  const [memory, setMemory] = useState(m.confirmed?.text ?? m.body);
  const [policy, setPolicy] = useState<PolicyDto>(m.policy);
  const [actionKind, setActionKind] = useState<ActionInput['kind']>('task');
  const [actionTitle, setActionTitle] = useState('');
  const [original, setOriginal] = useState<OriginalInfo | null>(null);
  const mutation = { id: m.id, expectedRevision: m.revision };
  const field = (key: 'title' | 'category' | 'project', value: string) => setFields(prev => ({ ...prev, [key]: value }));
  const currentMetadata = { ...fields, tags: tagInput.split(',').map(s => s.trim()).filter(Boolean) };
  async function inspect() { try { setOriginal(await api.inspectOriginal(m.id)); } catch (e) { report(e); } }
  async function confirm() {
    const result = await operate(() => api.confirmMaterial({ ...mutation, text: memory, metadata: currentMetadata, actions: [...m.actions.map(a => ({ kind: a.kind, title: a.title })), ...(actionTitle.trim() ? [{ kind: actionKind, title: actionTitle.trim() }] : [])] }));
    if (result) setActionTitle('');
  }
  return <aside aria-label="Материал"><h2>{m.metadata.title}</h2><p className="hint" data-testid="material-identity">{m.kind} · revision {m.revision}<br />{m.id}</p>
    <button disabled={busy} onClick={reload}>Обновить данные</button>
    <h3>Исходник</h3>{m.url && <p className="source">{m.url}</p>}<pre className="source">{m.body || (m.originalName ? `Локальный оригинал: ${m.originalName}` : 'Текст отсутствует')}</pre>
    {m.originalRef && <><button disabled={busy} onClick={() => void inspect()}>Проверить оригинал</button>{original && <div data-testid="original-info"><p>{original.name} · {original.sizeBytes} bytes</p>{original.preview && <pre>{original.preview}</pre>}</div>}</>}
    <h3>Metadata</h3><label>Название материала<input maxLength={200} value={fields.title} onChange={e => field('title', e.target.value)} /></label>
    <label>Категория<input maxLength={100} value={fields.category} onChange={e => field('category', e.target.value)} /></label><label>Проект<input maxLength={100} value={fields.project} onChange={e => field('project', e.target.value)} /></label><label>Теги через запятую<input value={tagInput} onChange={e => setTagInput(e.target.value)} /></label>
    <button disabled={busy} onClick={() => void operate(() => api.updateMaterial({ ...mutation, metadata: currentMetadata }))}>Сохранить metadata</button>
    <h3>Подтверждённая память</h3><label>Текст памяти<textarea maxLength={1024 * 1024} value={memory} onChange={e => setMemory(e.target.value)} /></label>
    {m.actions.map(a => <p key={a.id}>{a.kind}: {a.title}</p>)}
    <label>Производное действие<select value={actionKind} onChange={e => setActionKind(e.target.value as ActionInput['kind'])}><option value="task">Task</option><option value="event">Event</option><option value="note">Note</option></select></label><label>Название действия (необязательно)<input maxLength={200} value={actionTitle} onChange={e => setActionTitle(e.target.value)} /></label>
    <button className="primary" disabled={busy} onClick={() => void confirm()}>Подтвердить Memory</button>
    <h3>Анализ</h3><p className="hint">Локальная модель ещё не подключена. Noop возвращает пустые предложения; ваши исправления сохраняются.</p>{m.analysis.summary && <p>{m.analysis.summary}</p>}<button disabled={busy} onClick={() => void operate(() => api.reanalyzeMaterial(mutation))}>Повторить локальный анализ</button>
    <h3>Разрешения Material</h3><label className="check"><input type="checkbox" checked={policy.syncAllowed} onChange={e => setPolicy(p => ({ ...p, syncAllowed: e.target.checked }))} />Разрешить sync (будущий этап)</label><label className="check"><input type="checkbox" checked={policy.cloudAiAllowed} onChange={e => setPolicy(p => ({ ...p, cloudAiAllowed: e.target.checked }))} />Разрешить cloud AI (будущий этап)</label><button disabled={busy} onClick={() => void operate(() => api.setStoragePolicy({ ...mutation, policy }))}>Сохранить разрешения</button>
    <p className="hint">Изменение разрешений не запускает передачу. Cloud AI и sync пока недоступны.</p>
    <h3>Удаление</h3><p className="hint">Material исчезнет из списков и поиска. Markdown и оригинал останутся в хранилище.</p><button className="danger" disabled={busy} onClick={() => void operate(() => api.deleteMaterial(mutation))}>Удалить Material</button>
  </aside>;
}
