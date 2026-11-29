import { useState, useEffect, useCallback, useRef, type FormEvent } from 'react';
import packageInfo from '../package.json';
import { localError, type VemiApi, type MaterialDto, type MetadataDto, type CommandError } from './api';
import type { MaterialChanged, StorageResult } from '../../../bindings/types';
import { useDraft } from './drafts';
import { Detail } from './Detail';

type View = 'Главная' | 'Входящие' | 'Память' | 'Поиск' | 'Настройки';
const views: View[] = ['Главная', 'Входящие', 'Память', 'Поиск', 'Настройки'];
export const kinds = { text: 'Текст', url: 'Ссылка', pdf: 'PDF', image: 'Изображение', file: 'Файл' };
export const date = (value: string) => new Date(value).toLocaleDateString('ru-RU', { day: 'numeric', month: 'short' });
function metadata(title: string): MetadataDto { return { title, category: '', project: '', tags: [] }; }
function sameMetadata(left: MetadataDto, right: MetadataDto) {
  return left.title === right.title && left.category === right.category && left.project === right.project
    && left.tags.length === right.tags.length && left.tags.every((tag, index) => tag === right.tags[index]);
}
function excerpt(m: MaterialDto, query: string) {
  const text = m.confirmed?.text || m.body || m.analysis.summary || m.originalName || m.url || '';
  const at = query ? text.toLocaleLowerCase().indexOf(query.toLocaleLowerCase()) : -1;
  return text.slice(Math.max(0, at - 50), Math.max(0, at - 50) + 180);
}
function Highlight({ text, query }: { text: string; query: string }) {
  const at = query.trim() ? text.toLocaleLowerCase().indexOf(query.toLocaleLowerCase()) : -1;
  return at < 0 ? text : <>{text.slice(0, at)}<mark>{text.slice(at, at + query.length)}</mark>{text.slice(at + query.length)}</>;
}
export function App({ api }: { api: VemiApi }) {
  const [view, setView] = useState<View>('Главная');
  const [items, setItems] = useState<MaterialDto[]>([]);
  const [selected, setSelected] = useState<MaterialDto | null>(null);
  const selectedRef = useRef<MaterialDto | null>(null);
  const [error, setError] = useState<CommandError | null>(null);
  const [draft, setDraft, draftFailed] = useDraft('vemi.capture.v1', { title: '', body: '', url: '' });
  const [welcome, setWelcome] = useDraft('vemi.welcome.v1', { seen: false });
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [offset, setOffset] = useState(0);
  const [next, setNext] = useState<number | null>(null);
  const [notice, setNotice] = useState('');
  const [listFailed, setListFailed] = useState(false);
  const [storage, setStorage] = useState<StorageResult | null>(null);
  const [storageBusy, setStorageBusy] = useState(false);
  const [storageError, setStorageError] = useState('');
  const generation = useRef(0);
  const searchTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const opening = useRef(0);
  const mutationInFlight = useRef(false);
  const mutationChangeEvents = useRef(new Map<string, MaterialChanged>());
  const editorSavePending = useRef(new Set<string>());
  const pendingEditorEvents = useRef(new Map<string, MaterialChanged>());
  const changedHandler = useRef<((event: MaterialChanged) => void) | null>(null);
  const editorFlush = useRef<(() => Promise<boolean>) | null>(null);
  const editorCanonicalFlush = useRef<(() => Promise<number | null>) | null>(null);
  const editorRebase = useRef<((material: MaterialDto) => Promise<boolean>) | null>(null);
  const registerEditorFlush = useCallback((flush: () => Promise<boolean>) => { editorFlush.current = flush; }, []);
  const registerEditorCanonicalFlush = useCallback((flush: (() => Promise<number | null>) | null) => { editorCanonicalFlush.current = flush; }, []);
  const registerEditorRebase = useCallback((rebase: ((material: MaterialDto) => Promise<boolean>) | null) => { editorRebase.current = rebase; }, []);
  const selectMaterial = useCallback((material: MaterialDto | null) => {
    selectedRef.current = material;
    setSelected(material);
  }, []);
  const invalidatePendingOperation = useCallback(() => ++opening.current, []);
  const finishCloseAttempt = useCallback((current: number) => { if (current === opening.current) setBusy(false); }, []);
  const searchInput = useRef<HTMLInputElement>(null);
  const navigate = useCallback((v: View) => {
    void (async () => {
      const current = ++opening.current;
      setBusy(true);
      try {
        if (editorFlush.current && !(await editorFlush.current())) {
          if (current === opening.current) setError({ code: 'storage', message: 'Черновик заметки не сохранён. Карточка остаётся открытой.' });
          return;
        }
        if (current !== opening.current) return;
        setView(v); setOffset(0); selectMaterial(null); setItems([]); setNext(null); setError(null); setNotice('');
      } finally {
        if (current === opening.current) setBusy(false);
      }
    })();
  }, [selectMaterial]);
  const refresh = useCallback(async () => {
    const current = ++generation.current;
    if (view === 'Настройки') return;
    setLoading(true); setListFailed(false);
    try {
      const page = view === 'Поиск'
        ? await api.searchMaterials({ query, limit: 100 })
        : await api.listMaterials({ offset, limit: 30, memoryOnly: view === 'Память', inboxOnly: view === 'Входящие' });
      if (current === generation.current) { setItems(page.items); setNext(page.nextOffset); }
    } catch (e) { if (current === generation.current) { setError(localError(e)); setListFailed(true); setItems([]); } }
    finally { if (current === generation.current) setLoading(false); }
  }, [api, offset, query, view]);
  const refreshCanonicalMaterial = useCallback((material: MaterialDto) => {
    const latest = selectedRef.current;
    if (!latest || latest.id !== material.id || material.revision < latest.revision) return;
    selectMaterial(material);
    if (view === 'Поиск') void refresh();
    else setItems(items => items.map(item => item.id === material.id ? material : item));
  }, [refresh, selectMaterial, view]);
  const editorSavePendingChanged = useCallback((id: string, pending: boolean) => {
    if (pending) {
      editorSavePending.current.add(id);
      return;
    }
    editorSavePending.current.delete(id);
    const event = pendingEditorEvents.current.get(id);
    if (!event) return;
    pendingEditorEvents.current.delete(id);
    const latest = selectedRef.current;
    if (latest?.id === id && latest.revision >= event.revision) return;
    changedHandler.current?.(event);
  }, []);
  useEffect(() => {
    const counter = generation;
    const timer = setTimeout(() => {
      searchTimer.current = undefined;
      void refresh();
    }, view === 'Поиск' ? 200 : 0);
    if (view === 'Поиск') searchTimer.current = timer;
    return () => {
      clearTimeout(timer);
      searchTimer.current = undefined;
      counter.current++;
    };
  }, [refresh, view]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && (e.code === 'KeyK' || e.key.toLowerCase() === 'k')) { e.preventDefault(); navigate('Поиск'); setTimeout(() => searchInput.current?.focus(), 0); }
      if (e.key === 'Escape' && selected) {
        e.preventDefault();
        void (async () => {
          const current = ++opening.current;
          setBusy(true);
          try {
            if (editorFlush.current && !(await editorFlush.current())) {
              if (current === opening.current) setError({ code: 'storage', message: 'Черновик заметки не сохранён. Карточка остаётся открытой.' });
              return;
            }
            if (current === opening.current) selectMaterial(null);
          } finally {
            if (current === opening.current) setBusy(false);
          }
        })();
      }
    };
    window.addEventListener('keydown', key); return () => window.removeEventListener('keydown', key);
  }, [navigate, selected, selectMaterial]);
  useEffect(() => {
    let active = true;
    let remove: (() => void) | undefined;
    void api.onCloseRequested(async () => {
      if (!active) return true;
      if (!editorFlush.current || await editorFlush.current()) return true;
      setError({ code: 'storage', message: 'Черновик заметки не сохранён. Приложение остаётся открытым.' });
      return false;
    }).then(unlisten => { if (active) remove = unlisten; else unlisten(); })
      .catch(e => { if (active) setError(localError(e)); });
    return () => { active = false; remove?.(); };
  }, [api]);
  useEffect(() => {
    let active = true;
    void api.status().then(s => { if (active && s.contractVersion !== 1) setError({ code: 'invalid', message: 'Обновите приложение: версия данных не поддерживается.' }); }).catch(e => { if (active) setError(localError(e)); });
    return () => { active = false; };
  }, [api]);
  useEffect(() => {
    let active = true;
    let remove: (() => void)[] = [];
    let materialFetchGeneration = 0;
    const onChanged = (event: MaterialChanged) => {
      if (!active) return;
      if (mutationInFlight.current) {
        const previous = mutationChangeEvents.current.get(event.id);
        if (!previous || event.revision > previous.revision) mutationChangeEvents.current.set(event.id, event);
        return;
      }
      if (editorSavePending.current.has(event.id)) {
        const previous = pendingEditorEvents.current.get(event.id);
        if (!previous || event.revision > previous.revision) pendingEditorEvents.current.set(event.id, event);
        return;
      }
      const latest = selectedRef.current;
      if (latest?.id === event.id && latest.revision >= event.revision) return;
      void refresh();
      const id = selectedRef.current?.id;
      if (id) {
        const current = ++materialFetchGeneration;
        void api.getMaterial(id).then(material => {
          const latest = selectedRef.current;
          if (!active || current !== materialFetchGeneration || !latest || latest.id !== id || material.id !== id || material.revision < latest.revision) return;
          selectMaterial(material);
        }).catch(e => {
          const latest = selectedRef.current;
          if (active && current === materialFetchGeneration && latest?.id === id) setError(localError(e));
        });
      }
    };
    changedHandler.current = onChanged;
    void api.subscribe(onChanged, e => { if (active) setError(localError(e)); })
      .then(fns => { if (active) remove = fns; else fns.forEach(fn => fn()); })
      .catch(e => { if (active) setError(localError(e)); });
    return () => { active = false; if (changedHandler.current === onChanged) changedHandler.current = null; remove.forEach(fn => fn()); };
  }, [api, refresh, selected?.id, selectMaterial]);
  async function operate(operation: () => Promise<MaterialDto>, clearCapture = false) {
    const current = ++opening.current;
    setBusy(true); setError(null); setNotice('');
    try {
      if (selected && !clearCapture && editorCanonicalFlush.current && await editorCanonicalFlush.current() === null) {
        if (current === opening.current) setError({ code: 'storage', message: 'Заметку не удалось надёжно сохранить. Операция отменена, текущая карточка остаётся открытой.' });
        return;
      }
      if (current !== opening.current) return;
      if (selected && editorFlush.current && !(await editorFlush.current())) {
        if (current === opening.current) setError({ code: 'storage', message: 'Черновик заметки не сохранён. Операция отменена, текущая карточка остаётся открытой.' });
        return;
      }
      if (current !== opening.current) return;
      mutationInFlight.current = true;
      mutationChangeEvents.current.clear();
      const material = await operation();
      // The operation result is canonical and the explicit refresh below covers
      // its material:changed event. Avoid a second full Vault refresh/getMaterial.
      if (current !== opening.current) return;
      if (selected && material.id === selected.id && !material.deletedAt && editorRebase.current && !(await editorRebase.current(material))) {
        if (current === opening.current) setError({ code: 'storage', message: 'Изменения сохранены, но редактор не смог обновить версию заметки. Закройте и снова откройте карточку перед дальнейшим редактированием.' });
      }
      if (current !== opening.current) return;
      const selectedAfterRebase = selectedRef.current;
      let acceptedMaterial = material;
      if (selected && selectedAfterRebase?.id === material.id && selectedAfterRebase.revision > material.revision) {
        if (!material.deletedAt && !selectedAfterRebase.deletedAt && sameMetadata(material.metadata, selectedAfterRebase.metadata)) {
          // The mutation succeeded and the editor rebase observed a newer
          // canonical revision with the same metadata. Keep that fresher DTO;
          // Detail can safely advance its metadata CAS base to this revision.
          acceptedMaterial = selectedAfterRebase;
        } else {
          setError({ code: 'conflict', message: 'Материал изменился во время сохранения. Загружена более новая версия; сверьте черновик перед повтором.' });
          return;
        }
      }
      selectMaterial(acceptedMaterial.deletedAt ? null : acceptedMaterial);
      if (clearCapture) setDraft({ title: '', body: '', url: '' });
      setNotice(acceptedMaterial.deletedAt ? 'Материал убран из списков.' : clearCapture ? 'Сохранено на устройстве. Можно добавить детали и подтвердить в памяти.' : 'Изменения сохранены на устройстве.');
      await refresh();
      mutationInFlight.current = false;
      const unaccountedEvents = [...mutationChangeEvents.current.values()].filter(event =>
        event.id !== material.id || event.revision > material.revision);
      mutationChangeEvents.current.clear();
      unaccountedEvents.forEach(event => changedHandler.current?.(event));
      return acceptedMaterial;
    } catch (e) {
      const issue = localError(e);
      if (mutationInFlight.current) {
        mutationInFlight.current = false;
        const events = [...mutationChangeEvents.current.values()];
        mutationChangeEvents.current.clear();
        events.forEach(event => changedHandler.current?.(event));
      }
      if (current === opening.current && issue.code !== 'cancelled') setError(issue);
    } finally {
      if (mutationInFlight.current) {
        mutationInFlight.current = false;
        const events = [...mutationChangeEvents.current.values()];
        events.forEach(event => changedHandler.current?.(event));
        mutationChangeEvents.current.clear();
      }
      if (current === opening.current) setBusy(false);
    }
  }
  async function open(id: string) {
    const current = ++opening.current;
    setError(null);
    setBusy(true);
    try {
      if (selected && selected.id !== id && editorFlush.current && !(await editorFlush.current())) {
        if (current === opening.current) setError({ code: 'storage', message: 'Черновик заметки не сохранён. Текущая карточка остаётся открытой.' });
        return;
      }
      if (current !== opening.current) return;
      const m = await api.getMaterial(id);
      if (current === opening.current) selectMaterial(m);
    } catch (e) { if (current === opening.current) setError(localError(e)); }
    finally { if (current === opening.current) setBusy(false); }
  }
  async function storageAction(command: 'check' | 'backup') {
    setStorageBusy(true); setStorageError('');
    try {
      const result = await api.storage(command);
      if (command === 'backup' && !result.backupName) return;
      setStorage(result);
      if (command === 'check') setNotice(result.healthy
        ? `Проверка завершена. Материалов: ${result.materials}. Хранилище в порядке.`
        : 'Найдены проблемы. Ваши материалы оставлены без изменений.');
      else setNotice(`Резервная копия «${result.backupName}» создана и проверена. Файлов: ${result.files ?? 0}.`);
    } catch (e) { setStorageError(localError(e).message); }
    finally { setStorageBusy(false); }
  }
  function capture(e: FormEvent) {
    e.preventDefault();
    const title = draft.title.trim() || (draft.url.trim() || draft.body.trim().split('\n')[0]).slice(0, 200);
    void operate(() => draft.url.trim()
      ? api.captureUrl({ metadata: metadata(title), url: draft.url.trim(), body: draft.body })
      : api.captureText({ metadata: metadata(title), body: draft.body }), true);
  }
  function submitSearch(e: FormEvent) {
    e.preventDefault();
    clearTimeout(searchTimer.current);
    searchTimer.current = undefined;
    void refresh();
  }
  const empty = view === 'Входящие' ? 'Всё разобрано. Новые материалы появятся здесь для подтверждения.' : view === 'Память' ? 'Здесь будет то, что вы подтвердили. Откройте материал во входящих и сохраните его в память.' : view === 'Поиск' ? query.trim() ? 'Совпадений нет. Попробуйте другое слово из текста, названия или тегов.' : 'Введите слово или фразу, которую хотите найти.' : 'Добавьте первый текст, ссылку или файл — он появится здесь.';
  return <div className="layout">
    <nav aria-label="Разделы"><div className="brand">Vemi<span>Личная память</span></div>
      {views.map((v, i) => <button key={v} disabled={busy} aria-current={view === v ? 'page' : undefined} onClick={() => navigate(v)}><span aria-hidden="true" className="nav-icon">{['⌂', '↓', '▤', '⌕', '⚙'][i]}</span>{v}</button>)}
      <small>На вашем устройстве<br />Без обязательного аккаунта</small>
    </nav>
    <main><header><h1>{view}</h1><span className="badge">Только на устройстве</span></header>
      {error && <div role="alert" className="error">{error.message}<button onClick={() => { setError(null); void refresh(); }}>Обновить список</button></div>}
      {notice && <p role="status" className="notice">{notice}</p>}
      {draftFailed && <p role="alert">Черновик пока хранится только в открытом окне. Скопируйте текст перед закрытием приложения.</p>}
      {view === 'Главная' && <>
        {!welcome.seen && <section className="welcome"><h2>Место для того, что важно</h2><p>Добавляйте текст, ссылки и файлы. Разбирайте входящие и находите нужное позже. Данные хранятся локально — аккаунт не нужен.</p><button onClick={() => setWelcome({ seen: true })}>Понятно, начнём</button></section>}
        <section className="capture"><h2>Что вы хотите запомнить?</h2><form onSubmit={capture}>
          <label>Текст<textarea aria-label="Текст" disabled={busy} required={!draft.url.trim()} maxLength={1024 * 1024} placeholder="Мысль, заметка, фрагмент статьи…" value={draft.body} onChange={e => setDraft({ ...draft, body: e.target.value })} /></label>
          <label>Ссылка (необязательно)<input disabled={busy} type="url" maxLength={4096} value={draft.url} onChange={e => setDraft({ ...draft, url: e.target.value })} placeholder="https://…" /></label>
          <label>Название (необязательно)<input disabled={busy} maxLength={200} placeholder="Или оставьте автоматическое" value={draft.title} onChange={e => setDraft({ ...draft, title: e.target.value })} /></label>
          <div className="actions"><button className="primary" disabled={busy || (!draft.body.trim() && !draft.url.trim())}>{busy ? 'Сохраняем…' : 'Сохранить локально'}</button><button type="button" disabled={busy} onClick={() => void operate(() => api.captureFile({ metadata: metadata(draft.title.trim() || 'Локальный файл') }))}>Добавить файл</button></div>
        </form><p className="hint">PDF, изображения и другие файлы до 32 МБ. Копия останется в Vemi. Ссылка сохраняется без загрузки страницы. Анализ не нужен для сохранения.</p></section>
      </>}
      {view === 'Поиск' && <section><form onSubmit={submitSearch}><label>Поиск по тексту, названию и тегам<input ref={searchInput} value={query} maxLength={200} onChange={e => { setQuery(e.target.value); setItems([]); }} placeholder="Что хотите найти?" /></label><button>Найти</button></form><p className="hint">Поиск слов и фраз на устройстве · Ctrl+K. Текстовый слой PDF индексируется локально; сканы без текстового слоя не распознаются (OCR нет).</p></section>}
      {view === 'Настройки' && <section><h2>Ваши данные</h2><p>Материалы и копии файлов хранятся на этом устройстве. Ничего не отправляется в облако.</p>
        <h3>Резервная копия</h3><p>Выберите папку, где Vemi создаст новую проверенную копию материалов и оригиналов.</p><button className="primary" disabled={storageBusy} onClick={() => void storageAction('backup')}>{storageBusy ? 'Выполняется…' : 'Создать резервную копию'}</button>
        <h3>Состояние хранилища</h3><p>Проверка ничего не меняет и не восстанавливает автоматически.</p><button disabled={storageBusy} onClick={() => void storageAction('check')}>{storageBusy ? 'Проверяем…' : 'Проверить хранилище'}</button>
        {storageError && <p role="alert" className="error">{storageError}</p>}
        {storage && !storage.backupName && <div role="status" className={storage.healthy ? 'storage-ok' : 'error'}><strong>{storage.healthy ? 'Хранилище в порядке' : 'Найдены проблемы'}</strong><p>Проверено материалов: {storage.materials}.</p>{storage.findings.map((f, i) => <p key={i}>{f.severity === 'ERROR' ? '⚠' : '•'} {f.category}</p>)}</div>}
        <h3>Искусственный интеллект</h3><p>Модель пока не подключена. Сохраняйте материалы, добавляйте теги и подтверждайте память вручную.</p><h3>О приложении</h3><p>Vemi Desktop · Alpha · {packageInfo.version}</p></section>}
      {view !== 'Настройки' && <section aria-label="Список материалов" aria-busy={loading}><h2>{view === 'Память' ? 'Сохранено в памяти' : view === 'Поиск' ? 'Результаты' : view === 'Входящие' ? 'Нужно разобрать' : 'Недавние материалы'}</h2>
        {loading && <p role="status">Загрузка материалов…</p>}
        {!loading && !listFailed && items.length === 0 && <div className="empty"><p>{empty}</p>{view === 'Память' ? <button onClick={() => navigate('Входящие')}>Разобрать входящие</button> : view !== 'Поиск' && <button onClick={() => navigate('Главная')}>Добавить материал</button>}</div>}
        <div className="materials">{items.map(m => <button className="card" disabled={busy} key={m.id} data-material-id={m.id} onClick={() => void open(m.id)}><span>{kinds[m.kind]} · {date(m.createdAt)}</span><strong><Highlight text={m.metadata.title} query={view === 'Поиск' ? query : ''} /></strong><span className="excerpt"><Highlight text={excerpt(m, view === 'Поиск' ? query : '')} query={view === 'Поиск' ? query : ''} /></span><span>{[m.metadata.project, m.metadata.category, ...m.metadata.tags.map(t => `#${t}`)].filter(Boolean).join(' · ')}</span><span className="card-action">{m.confirmed ? 'В памяти · Открыть' : 'Ждёт подтверждения · Разобрать →'}</span></button>)}</div>
        <div className="actions">{offset > 0 && <button disabled={loading} onClick={() => setOffset(Math.max(0, offset - 30))}>Назад</button>}{next !== null && view !== 'Поиск' && <button disabled={loading} onClick={() => setOffset(next)}>Следующая страница</button>}</div>
      </section>}
    </main>
    {selected && <Detail key={selected.id} material={selected} api={api} busy={busy} operate={operate} refreshed={refreshCanonicalMaterial}
      onEditorSavePending={editorSavePendingChanged}
      registerEditorFlush={registerEditorFlush}
      registerEditorCanonicalFlush={registerEditorCanonicalFlush}
      registerEditorRebase={registerEditorRebase}
      invalidatePendingOperation={invalidatePendingOperation}
      finishCloseAttempt={finishCloseAttempt}
      close={() => { opening.current++; setBusy(false); selectMaterial(null); }} report={e => setError(localError(e))} />}
  </div>;
}
