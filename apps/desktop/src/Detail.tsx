import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { VemiApi, MaterialDto, ActionInput } from './api';
import type { OriginalInfo } from '../../../bindings/types';
import { useDraft } from './drafts';
import { kinds, date } from './App';
import { MarkdownNoteEditor } from './MarkdownNoteEditor';

type ActionWithDates = Pick<ActionInput, 'kind' | 'title' | 'due' | 'start' | 'end' | 'confidence' | 'evidence'>;
const MAX_ACTIONS = 100;
type SuggestionDraft = { choices: Record<string, boolean> };

function actionKey(action: ActionWithDates) {
  return [action.kind, action.title.normalize('NFKC').trim().replace(/\s+/g, ' ').toLowerCase(),
    action.due ?? '', action.start ?? '', action.end ?? ''].join('\u0000');
}

function selectActions(existing: ActionWithDates[], suggestions: ActionWithDates[], choices: Record<string, boolean>, manual?: ActionInput) {
  const actions: ActionInput[] = [];
  const seen = new Set(existing.map(actionKey));
  const selectedKeys = new Set<string>();
  existing.forEach(action => actions.push(toActionInput(action)));
  const append = (action: ActionInput) => {
    const key = actionKey(action);
    if (seen.has(key)) return false;
    seen.add(key);
    actions.push(action);
    return true;
  };
  const existingKeys = new Set(existing.map(actionKey));
  const uniqueSuggestions = new Map<string, ActionWithDates>();
  suggestions.forEach(action => {
    const key = actionKey(action);
    if (!uniqueSuggestions.has(key)) uniqueSuggestions.set(key, action);
  });

  for (const [key, action] of uniqueSuggestions) {
    if (choices[key] === true) {
      selectedKeys.add(key);
      append(toActionInput(action));
    }
  }
  if (manual?.title.trim()) append(manual);

  for (const [key, action] of uniqueSuggestions) {
    if (choices[key] === false || selectedKeys.has(key) || (action.confidence ?? 0) < 70) continue;
    if (seen.has(key)) {
      selectedKeys.add(key);
      continue;
    }
    if (actions.length >= MAX_ACTIONS) continue;
    append(toActionInput(action));
    selectedKeys.add(key);
  }
  return { actions, selectedKeys, existingKeys };
}

function actionDate(action: ActionWithDates) {
  if (action.kind === 'task' && action.due) {
    const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(action.due);
    return match ? `до ${match[3]}.${match[2]}.${match[1]}` : `до ${action.due}`;
  }
  if (action.kind !== 'event' || !action.start) return '';
  const format = (value: string) => new Intl.DateTimeFormat('ru-RU', {
    dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC',
  }).format(new Date(value));
  return action.end ? `${format(action.start)} – ${format(action.end)}` : format(action.start);
}

function confidenceLabel(confidence: number) {
  if (confidence >= 80) return 'Высокая уверенность';
  if (confidence >= 60) return 'Средняя уверенность';
  return 'Низкая уверенность';
}

function toActionInput(action: ActionWithDates): ActionInput {
  return { kind: action.kind, title: action.title, due: action.due, start: action.start,
    end: action.end, confidence: action.confidence, evidence: action.evidence };
}

function sameMetadata(left: MaterialDto['metadata'], right: MaterialDto['metadata']) {
  return left.title === right.title && left.category === right.category && left.project === right.project
    && left.tags.length === right.tags.length && left.tags.every((tag, index) => tag === right.tags[index]);
}

export function Detail({ material: m, api, busy, operate, close, report, refreshed, onEditorSavePending, registerEditorFlush, registerEditorCanonicalFlush, registerEditorRebase, invalidatePendingOperation, finishCloseAttempt }: {
  material: MaterialDto; api: VemiApi; busy: boolean;
  operate: (fn: () => Promise<MaterialDto>) => Promise<MaterialDto | undefined>;
  close: () => void; report: (e: unknown) => void; refreshed: (m: MaterialDto) => void;
  onEditorSavePending?: (id: string, pending: boolean) => void;
  invalidatePendingOperation?: () => number;
  finishCloseAttempt?: (generation: number) => void;
  registerEditorFlush?: (flush: () => Promise<boolean>) => void;
  registerEditorCanonicalFlush?: (flush: (() => Promise<number | null>) | null) => void;
  registerEditorRebase?: (rebase: ((material: MaterialDto) => Promise<boolean>) | null) => void;
}) {
  const saved = () => ({ title: m.metadata.title, category: m.metadata.category, project: m.metadata.project,
    tags: m.metadata.tags.join(', '), memory: m.confirmed?.text ?? m.body,
    actionKind: 'task' as ActionInput['kind'], actionTitle: '', revision: m.revision });
  const [draft, setDraft, failed] = useDraft(`vemi.material.${m.id}`, saved());
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const metadataBaseRef = useRef<MaterialDto['metadata']>({ ...m.metadata, tags: [...m.metadata.tags] });
  const pendingMetadataSaveRef = useRef<MaterialDto['metadata'] | null>(null);
  const [suggestionDraft, setSuggestionDraft, suggestionDraftFailed] = useDraft<SuggestionDraft>(`vemi.material.${m.id}.suggestions.v1`, { choices: {} });
  const [original, setOriginal] = useState<OriginalInfo | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [discarding, setDiscarding] = useState(false);
  const [discardError, setDiscardError] = useState(false);
  const [closeBlocked, setCloseBlocked] = useState(false);
  const editorFlush = useRef<(() => Promise<boolean>) | null>(null);
  const editorDiscard = useRef<(() => Promise<boolean>) | null>(null);
  const registerFlush = useCallback((flush: () => Promise<boolean>) => {
    editorFlush.current = flush;
    registerEditorFlush?.(flush);
  }, [registerEditorFlush]);
  const registerDiscard = useCallback((discard: (() => Promise<boolean>) | null) => {
    editorDiscard.current = discard;
  }, []);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus(); }, []);
  const mutation = () => ({ id: m.id, expectedRevision: draftRef.current.revision });
  const advanceMetadataRevision = useCallback((previousRevision: number, revision: number) => {
    if (draftRef.current.revision === previousRevision) {
      const nextDraft = { ...draftRef.current, revision };
      draftRef.current = nextDraft;
      setDraft(nextDraft);
    }
  }, [setDraft]);
  const editorCanonicalSaved = useCallback((previousRevision: number, revision: number, body: string) => {
    advanceMetadataRevision(previousRevision, revision);
    if (revision >= m.revision) refreshed({ ...m, body, revision });
  }, [advanceMetadataRevision, m, refreshed]);
  const editorCanonicalRefreshed = useCallback((previousRevision: number, material: MaterialDto) => {
    // A refreshed Material may contain another writer's metadata. Keep the
    // metadata draft on its old CAS revision unless canonical fields are still
    // the ones this draft was based on, or match the metadata mutation currently
    // being completed by the editor rebase.
    const pendingMetadata = pendingMetadataSaveRef.current;
    if (sameMetadata(metadataBaseRef.current, material.metadata)
      || (pendingMetadata && sameMetadata(pendingMetadata, material.metadata))) {
      metadataBaseRef.current = { ...material.metadata, tags: [...material.metadata.tags] };
      advanceMetadataRevision(previousRevision, material.revision);
    }
    refreshed(material);
  }, [advanceMetadataRevision, refreshed]);
  const metadata = { title: draft.title, category: draft.category, project: draft.project, tags: draft.tags.split(',').map(s => s.trim()).filter(Boolean) };
  const suggestions = m.analysis.suggestedActions;
  const choices = useMemo(() => suggestionDraft.choices && typeof suggestionDraft.choices === 'object' && !Array.isArray(suggestionDraft.choices)
    ? suggestionDraft.choices : {}, [suggestionDraft.choices]);
  useEffect(() => {
    const currentKeys = new Set(suggestions.map(actionKey));
    const next = Object.fromEntries(Object.entries(choices).filter(([key, value]) => currentKeys.has(key) && typeof value === 'boolean'));
    if (Object.keys(next).length !== Object.keys(choices).length) setSuggestionDraft({ choices: next });
  }, [suggestions, choices, setSuggestionDraft]);
  const manualAction: ActionInput | undefined = draft.actionTitle.trim()
    ? { kind: draft.actionKind, title: draft.actionTitle.trim() } : undefined;
  const selection = selectActions(m.actions, suggestions, choices, manualAction);
  const actionLimitExceeded = selection.actions.length > MAX_ACTIONS;
  const actionLimitReached = selection.actions.length === MAX_ACTIONS;
  const pdfTextStatus = {
    not_applicable: '', pending: 'Текст PDF ещё не обработан.', extracted: 'Текст PDF добавлен в локальный поиск.',
    no_text: 'В PDF не найден текстовый слой. Сканированные страницы без OCR не ищутся.',
    skipped_large: 'PDF слишком велик для локального извлечения текста; оригинал сохранён.',
    failed: 'Не удалось извлечь текст PDF; оригинал сохранён.',
  }[m.pdfTextStatus];
  async function save(confirm = false) {
    if (confirm && actionLimitExceeded) return;
    const pendingMetadata = { ...metadata, tags: [...metadata.tags] };
    pendingMetadataSaveRef.current = pendingMetadata;
    const result = await operate(() => confirm
      ? api.confirmMaterial({ ...mutation(), text: draft.memory, metadata, actions: selection.actions })
      : api.updateMaterial({ ...mutation(), metadata }));
    if (pendingMetadataSaveRef.current === pendingMetadata) pendingMetadataSaveRef.current = null;
    if (result) {
      metadataBaseRef.current = { ...result.metadata, tags: [...result.metadata.tags] };
      const nextDraft = { ...draftRef.current, revision: Math.max(draftRef.current.revision, result.revision), actionTitle: confirm ? '' : draftRef.current.actionTitle };
      draftRef.current = nextDraft;
      setDraft(nextDraft);
    }
  }
  async function inspect() { try { setOriginal(await api.inspectOriginal(m.id)); } catch (e) { report(e); } }
  async function requestClose() {
    const generation = invalidatePendingOperation?.() ?? 0;
    let stored = false;
    try { stored = await editorFlush.current?.() ?? true; }
    catch (e) { report(e); }
    finally { finishCloseAttempt?.(generation); }
    if (stored) close();
    else setCloseBlocked(true);
  }
  async function discard() {
    try {
      if (editorDiscard.current && !(await editorDiscard.current())) {
        setDiscardError(true);
        return;
      }
      const fresh = await api.getMaterial(m.id);
      metadataBaseRef.current = { ...fresh.metadata, tags: [...fresh.metadata.tags] };
      refreshed(fresh);
      setDraft({ title: fresh.metadata.title, category: fresh.metadata.category, project: fresh.metadata.project,
        tags: fresh.metadata.tags.join(', '), memory: fresh.confirmed?.text ?? fresh.body,
        actionKind: 'task', actionTitle: '', revision: fresh.revision });
      setDiscardError(false);
      setSuggestionDraft({ choices: {} });
      setDiscarding(false);
    } catch (e) { setDiscardError(true); report(e); }
  }
  return <aside aria-label="Материал" data-material-id={m.id} data-revision={m.revision}>
    <button className="close-detail" onClick={() => void requestClose()}>Закрыть карточку</button>
    {closeBlocked && <p role="alert" className="error">Черновик заметки не удалось надёжно сохранить. Скопируйте текст перед закрытием карточки.</p>}
    {discardError && <p role="alert" className="error">Не удалось загрузить сохранённую версию. Текст заметки не изменён; повторите попытку.</p>}
    <p className="eyebrow">{kinds[m.kind]} · {date(m.createdAt)} · На устройстве</p>
    <h2 ref={heading} tabIndex={-1}>{m.metadata.title}</h2>
    {m.kind === 'pdf' && <p role="status" className="hint">{pdfTextStatus}</p>}
    {failed && <p role="alert">Не удалось сохранить черновик на устройстве. Скопируйте правки перед закрытием.</p>}
    {suggestionDraftFailed && <p role="alert">Не удалось сохранить выбор предложений на устройстве. Подтвердите память, чтобы не потерять решение.</p>}
    {draft.revision !== m.revision && <p role="alert">Материал изменился. Ваш черновик сохранён. Скопируйте нужные правки и загрузите сохранённую версию.</p>}
    {(m.kind === 'text' || m.kind === 'url') && <MarkdownNoteEditor id={m.id} api={api} registerFlush={registerFlush} registerCanonicalFlush={registerEditorCanonicalFlush} registerRebase={registerEditorRebase} registerDiscard={registerDiscard} onCanonicalSave={editorCanonicalSaved} onCanonicalMaterial={editorCanonicalRefreshed} onSavePending={onEditorSavePending} readOnly={busy} />}
    <details><summary>Исходный материал</summary>{m.url && <p className="source">{m.url}</p>}<pre className="source">{m.body || (m.originalName ? `Оригинал: ${m.originalName}` : 'Текст отсутствует')}</pre></details>
    {m.originalRef && <><button disabled={busy} onClick={() => void inspect()}>Просмотреть сведения о файле</button>{original && <div data-testid="original-info"><p>{original.name} · {Math.ceil(original.sizeBytes / 1024)} КБ</p>{original.preview ? <pre>{original.preview}</pre> : <p className="hint">Предпросмотр этого формата пока недоступен. Оригинал сохранён на устройстве.</p>}</div>}</>}
    <h3>Название и организация</h3>
    <fieldset disabled={busy}>
      <label>Название материала<input maxLength={200} value={draft.title} onChange={e => setDraft({ ...draft, title: e.target.value })} /></label>
      <label>Категория<input maxLength={100} value={draft.category} onChange={e => setDraft({ ...draft, category: e.target.value })} /></label>
      <label>Проект<input maxLength={100} value={draft.project} onChange={e => setDraft({ ...draft, project: e.target.value })} /></label>
      <label>Теги через запятую<input value={draft.tags} onChange={e => setDraft({ ...draft, tags: e.target.value })} /></label>
      <button disabled={!draft.title.trim()} onClick={() => void save()}>Сохранить описание</button>
      <h3>{m.confirmed ? 'Сохранено в памяти' : 'Что сохранить в памяти?'}</h3>
      <p className="hint">Вы решаете, что запомнить. Текст и теги можно уточнить перед подтверждением.</p>
      <label>Текст памяти<textarea aria-label="Текст памяти" maxLength={1024 * 1024} value={draft.memory} onChange={e => setDraft({ ...draft, memory: e.target.value })} /></label>
      {m.actions.map(a => <p key={a.id}>{ { task: 'Задача', event: 'Событие', note: 'Заметка' }[a.kind] }: {a.title}{actionDate(a) && <> · {actionDate(a)}</>}</p>)}
      {suggestions.length > 0 && <section aria-label="Предложенные действия">
        <h4>Предложенные действия</h4>
        <ul>{suggestions.map((action, index) => {
          const key = actionKey(action);
          const type = { task: 'Задача', event: 'Событие', note: 'Заметка' }[action.kind];
          const formattedDate = actionDate(action);
          return <li key={`${key}-${index}`}>
            <strong>{type}: {action.title}</strong>
            {formattedDate && <span> · {formattedDate}</span>}
            <p className="hint">{confidenceLabel(action.confidence)}</p>
            {(() => {
              const checked = selection.existingKeys.has(key) || selection.selectedKeys.has(key);
              const alreadyStored = selection.existingKeys.has(key);
              const disabled = busy || alreadyStored || (!checked && selection.actions.length >= MAX_ACTIONS);
              return <label><input type="checkbox" checked={checked} disabled={disabled}
                onChange={event => setSuggestionDraft({ choices: { ...choices, [key]: event.target.checked } })} /> {alreadyStored ? 'Уже добавлено' : 'Добавить'}</label>;
            })()}
            {action.evidence && <details><summary>Почему Vemi предложила это</summary><p>{action.evidence}</p></details>}
          </li>;
        })}</ul>
      </section>}
      <details><summary>Добавить задачу, событие или заметку</summary><label>Тип действия<select value={draft.actionKind} onChange={e => setDraft({ ...draft, actionKind: e.target.value as ActionInput['kind'] })}><option value="task">Задача</option><option value="event">Событие</option><option value="note">Заметка</option></select></label><label>Название действия (необязательно)<input maxLength={200} value={draft.actionTitle} onChange={e => setDraft({ ...draft, actionTitle: e.target.value })} /></label></details>
      {actionLimitExceeded && <p role="alert">Выбор черновика превышает лимит 100 действий. Снимите часть выбранных предложений или уберите ручное действие перед подтверждением.</p>}
      {actionLimitReached && !actionLimitExceeded && <p role="status">Достигнут лимит 100 действий. Новые действия недоступны, пока не освободится место.</p>}
      <button className="primary" disabled={!draft.title.trim() || actionLimitExceeded} onClick={() => void save(true)}>{m.confirmed ? 'Обновить память' : 'Подтвердить в памяти'}</button>
    </fieldset>
    <h3>Предложения Vemi</h3>
    {m.analysis.summary ? <><p>{m.analysis.summary}</p><p className="hint">Предложение не изменяет вашу подтверждённую память.</p></> : <p className="hint">{/^(rules|local)/i.test(m.analysis.provider) ? 'Vemi анализирует материал локально. Вы сами решаете, что сохранить.' : 'AI пока не подключён. Организуйте материал вручную — он уже сохранён.'}</p>}
    <p className="hint">Черновик правок сохраняется на этом устройстве. Данные не отправляются в облако.</p>
    <details><summary>Другие действия</summary><button disabled={busy} onClick={() => setDiscarding(true)}>Загрузить сохранённую версию</button>
      {discarding && <div className="notice"><p>Заменить черновик последней сохранённой версией? Скопируйте нужные правки перед продолжением.</p><button onClick={() => void discard()}>Заменить черновик</button><button onClick={() => setDiscarding(false)}>Оставить черновик</button></div>}
      <button className="danger" disabled={busy} onClick={() => setDeleting(true)}>Убрать материал</button>
      {deleting && <div className="notice"><p>Убрать материал из входящих, памяти и поиска? Исходные файлы останутся на устройстве.</p><button className="danger" disabled={busy} onClick={() => void operate(() => api.deleteMaterial(mutation()))}>Да, убрать</button><button onClick={() => setDeleting(false)}>Отмена</button></div>}
    </details>
  </aside>;
}
