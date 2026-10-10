import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import type { TaskItemDto, TaskMutationRequest } from '../../../bindings/types';
import type { VemiApi, CommandError } from './api';
import { localError } from './api';

function localDay(date = new Date()) {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}
function shiftDay(days: number) {
  const date = new Date(); date.setHours(12, 0, 0, 0); date.setDate(date.getDate() + days); return localDay(date);
}
const groups = ['Просрочено', 'Сегодня', 'Предстоящие', 'Без даты', 'Выполненные'] as const;

function TaskCard({ task, mutateTask, busy, changed, openSource }: {
  task: TaskItemDto; mutateTask: (request: TaskMutationRequest) => Promise<void>;
  busy: boolean; changed: () => Promise<void>; openSource: (id: string) => void;
}) {
  const [date, setDate] = useState(task.action.due ?? '');
  const [mutating, setMutating] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  useEffect(() => setDate(task.action.due ?? ''), [task.action.due]);
  async function mutate(change: Omit<TaskMutationRequest, 'materialId' | 'actionId' | 'expectedRevision'>) {
    setMutating(true); setError(null);
    try {
      await mutateTask({ materialId: task.source.materialId, actionId: task.action.id,
        expectedRevision: task.source.revision, ...change });
    } catch (cause) { setError(localError(cause)); }
    finally { setMutating(false); }
  }
  const disabled = busy || mutating;
  return <article className="task-card" data-task-id={task.action.id}>
    <label className="task-check"><input aria-label={task.action.status === 'done' ? 'Вернуть задачу' : 'Выполнить задачу'}
      type="checkbox" checked={task.action.status === 'done'} disabled={disabled}
      onChange={event => void mutate({ status: event.target.checked ? 'done' : 'open' })} />
      <strong>{task.action.title}</strong></label>
    <p className="task-source">Источник: <button className="text-button" disabled={disabled}
      onClick={() => openSource(task.source.materialId)}>{task.source.title}</button></p>
    <p className="task-meta">{[task.action.due ? `Срок: ${task.action.due}` : 'Без даты', task.source.project,
      ...task.source.tags.map(tag => `#${tag}`)].filter(Boolean).join(' · ')}</p>
    <div className="task-actions">
      {([['Сегодня', 0], ['Завтра', 1], ['Через неделю', 7]] as const).map(([label, days]) =>
        <button key={label} disabled={disabled} onClick={() => void mutate({ due: shiftDay(days) })}>{label}</button>)}
      <label className="task-date">Выбрать дату<input aria-label={`Дата задачи: ${task.action.title}`} type="date" value={date}
        disabled={disabled} onChange={event => setDate(event.target.value)} /></label>
      <button disabled={disabled || !date || date === task.action.due} onClick={() => void mutate({ due: date })}>Сохранить дату</button>
      {task.action.due && <button disabled={disabled} onClick={() => { setDate(''); void mutate({ due: '' }); }}>Без даты</button>}
    </div>
    {error && <p role="alert" className="error">{error.message}<button disabled={disabled} onClick={() => void changed()}>Обновить задачи</button></p>}
  </article>;
}

export function Tasks({ api, openSource, externalBusy, setOperationBusy, registerRefresh }: {
  api: VemiApi; openSource: (id: string) => void; externalBusy: boolean;
  setOperationBusy: (active: boolean) => void;
  registerRefresh: (reload: (() => Promise<void>) | null) => void;
}) {
  const [items, setItems] = useState<TaskItemDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [query, setQuery] = useState('');
  const [title, setTitle] = useState('');
  const [due, setDue] = useState('');
  const [busy, setBusy] = useState(false);
  const [today, setToday] = useState(localDay);
  const refreshSequence = useRef(0);
  const operationInFlight = useRef(false);
  const refresh = useCallback(async () => {
    const sequence = ++refreshSequence.current;
    setLoading(true); setFailed(false); setError(null);
    try { const next = await api.listTasks(); if (sequence === refreshSequence.current) setItems(next); }
    catch (cause) { if (sequence === refreshSequence.current) { setError(localError(cause)); setFailed(true); } }
    finally { if (sequence === refreshSequence.current) setLoading(false); }
  }, [api]);
  useEffect(() => {
    registerRefresh(refresh); void refresh();
    const sequence = refreshSequence;
    return () => { registerRefresh(null); sequence.current++; };
  }, [refresh, registerRefresh]);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const updateDay = () => {
      const now = new Date(); setToday(localDay(now)); clearTimeout(timer);
      const nextMidnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
      timer = setTimeout(updateDay, Math.max(1000, nextMidnight.getTime() - now.getTime() + 100));
    };
    updateDay();
    window.addEventListener('focus', updateDay);
    document.addEventListener('visibilitychange', updateDay);
    return () => { clearTimeout(timer); window.removeEventListener('focus', updateDay); document.removeEventListener('visibilitychange', updateDay); };
  }, []);
  const filtered = useMemo(() => items.filter(task => task.action.title.toLocaleLowerCase()
    .includes(query.trim().toLocaleLowerCase())), [items, query]);
  const grouped = useMemo(() => ({
    'Просрочено': filtered.filter(t => t.action.status === 'open' && !!t.action.due && t.action.due < today),
    'Сегодня': filtered.filter(t => t.action.status === 'open' && t.action.due === today),
    'Предстоящие': filtered.filter(t => t.action.status === 'open' && !!t.action.due && t.action.due > today),
    'Без даты': filtered.filter(t => t.action.status === 'open' && !t.action.due),
    'Выполненные': filtered.filter(t => t.action.status === 'done'),
  }), [filtered, today]);
  const controlsBusy = busy || externalBusy || loading;
  async function mutateTask(request: TaskMutationRequest) {
    if (operationInFlight.current || externalBusy) return;
    operationInFlight.current = true; setBusy(true); setOperationBusy(true);
    try { await api.mutateTask(request); await refresh(); }
    finally { operationInFlight.current = false; setBusy(false); setOperationBusy(false); }
  }
  async function create(event: FormEvent) {
    event.preventDefault(); const taskTitle = title.trim(); if (!taskTitle || operationInFlight.current || externalBusy) return;
    operationInFlight.current = true;
    setBusy(true); setOperationBusy(true); setError(null);
    try {
      await api.createTask({ title: taskTitle, due: due || null });
      setTitle(''); setDue(''); await refresh();
    } catch (cause) { setError(localError(cause)); }
    finally { operationInFlight.current = false; setBusy(false); setOperationBusy(false); }
  }
  return <section aria-label="Задачи" aria-busy={loading}>
    <form className="task-create" onSubmit={event => void create(event)}>
      <label>Название задачи<input value={title} maxLength={200} disabled={controlsBusy} onChange={event => setTitle(event.target.value)} /></label>
      <label>Дата (необязательно)<input type="date" value={due} disabled={controlsBusy} onChange={event => setDue(event.target.value)} /></label>
      <button className="primary" disabled={controlsBusy || !title.trim()}>{busy ? 'Создаём…' : 'Создать задачу'}</button>
    </form>
    {error && <div role="alert" className="error">{error.message}<button onClick={() => void refresh()}>Обновить задачи</button></div>}
    <label>Поиск по названию<input aria-label="Поиск задач" value={query} maxLength={200} onChange={event => setQuery(event.target.value)} /></label>
    {loading && <p role="status">Загрузка задач…</p>}
    {!loading && failed && <p role="status">Не удалось загрузить задачи.</p>}
    {!loading && !failed && items.length === 0 && <div className="empty"><p>Задач пока нет</p></div>}
    {!loading && !failed && items.length > 0 && filtered.length === 0 && <p role="status">Задачи не найдены.</p>}
    {!loading && !failed && filtered.length > 0 && groups.map(group => grouped[group].length > 0 && <section className="task-group" key={group}>
      <h2>{group}</h2><div className="task-list">{grouped[group].map(task => <TaskCard key={task.action.id} task={task} mutateTask={mutateTask} busy={controlsBusy} changed={refresh} openSource={openSource} />)}</div>
    </section>)}
  </section>;
}
