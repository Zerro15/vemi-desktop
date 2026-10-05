import { useEffect, useRef, useState } from 'react';
import type { VemiApi, MaterialDto, ActionInput } from './api';
import type { OriginalInfo } from '../../../bindings/types';
import { useDraft } from './drafts';
import { kinds, date } from './App';

export function Detail({ material: m, api, busy, operate, close, report, refreshed }: {
  material: MaterialDto; api: VemiApi; busy: boolean;
  operate: (fn: () => Promise<MaterialDto>) => Promise<MaterialDto | undefined>;
  close: () => void; report: (e: unknown) => void; refreshed: (m: MaterialDto) => void;
}) {
  const saved = () => ({ title: m.metadata.title, category: m.metadata.category, project: m.metadata.project,
    tags: m.metadata.tags.join(', '), memory: m.confirmed?.text ?? m.body,
    actionKind: 'task' as ActionInput['kind'], actionTitle: '', revision: m.revision });
  const [draft, setDraft, failed] = useDraft(`vemi.material.${m.id}`, saved());
  const [original, setOriginal] = useState<OriginalInfo | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [discarding, setDiscarding] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus(); }, []);
  const mutation = { id: m.id, expectedRevision: draft.revision };
  const metadata = { title: draft.title, category: draft.category, project: draft.project, tags: draft.tags.split(',').map(s => s.trim()).filter(Boolean) };
  const pdfTextStatus = {
    not_applicable: '', pending: 'Текст PDF ещё не обработан.', extracted: 'Текст PDF добавлен в локальный поиск.',
    no_text: 'В PDF не найден текстовый слой. Сканированные страницы без OCR не ищутся.',
    skipped_large: 'PDF слишком велик для локального извлечения текста; оригинал сохранён.',
    failed: 'Не удалось извлечь текст PDF; оригинал сохранён.',
  }[m.pdfTextStatus];
  async function save(confirm = false) {
    const result = await operate(() => confirm
      ? api.confirmMaterial({ ...mutation, text: draft.memory, metadata, actions: [...m.actions.map(a => ({ kind: a.kind, title: a.title })), ...(draft.actionTitle.trim() ? [{ kind: draft.actionKind, title: draft.actionTitle.trim() }] : [])] })
      : api.updateMaterial({ ...mutation, metadata }));
    if (result) setDraft({ ...draft, revision: result.revision, actionTitle: confirm ? '' : draft.actionTitle });
  }
  async function inspect() { try { setOriginal(await api.inspectOriginal(m.id)); } catch (e) { report(e); } }
  async function discard() {
    try {
      const fresh = await api.getMaterial(m.id);
      refreshed(fresh);
      setDraft({ title: fresh.metadata.title, category: fresh.metadata.category, project: fresh.metadata.project,
        tags: fresh.metadata.tags.join(', '), memory: fresh.confirmed?.text ?? fresh.body,
        actionKind: 'task', actionTitle: '', revision: fresh.revision });
      setDiscarding(false);
    } catch (e) { report(e); }
  }
  return <aside aria-label="Материал" data-material-id={m.id} data-revision={m.revision}>
    <button className="close-detail" onClick={close}>Закрыть карточку</button>
    <p className="eyebrow">{kinds[m.kind]} · {date(m.createdAt)} · На устройстве</p>
    <h2 ref={heading} tabIndex={-1}>{m.metadata.title}</h2>
    {m.kind === 'pdf' && <p role="status" className="hint">{pdfTextStatus}</p>}
    {failed && <p role="alert">Не удалось сохранить черновик на устройстве. Скопируйте правки перед закрытием.</p>}
    {draft.revision !== m.revision && <p role="alert">Материал изменился. Ваш черновик сохранён. Скопируйте нужные правки и загрузите сохранённую версию.</p>}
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
      {m.actions.map(a => <p key={a.id}>{ { task: 'Задача', event: 'Событие', note: 'Заметка' }[a.kind] }: {a.title}</p>)}
      <details><summary>Добавить задачу, событие или заметку</summary><label>Тип действия<select value={draft.actionKind} onChange={e => setDraft({ ...draft, actionKind: e.target.value as ActionInput['kind'] })}><option value="task">Задача</option><option value="event">Событие</option><option value="note">Заметка</option></select></label><label>Название действия (необязательно)<input maxLength={200} value={draft.actionTitle} onChange={e => setDraft({ ...draft, actionTitle: e.target.value })} /></label></details>
      <button className="primary" disabled={!draft.title.trim()} onClick={() => void save(true)}>{m.confirmed ? 'Обновить память' : 'Подтвердить в памяти'}</button>
    </fieldset>
    <h3>Предложения Vemi</h3>
    {m.analysis.summary ? <><p>{m.analysis.summary}</p><p className="hint">Предложение не изменяет вашу подтверждённую память.</p></> : <p className="hint">AI пока не подключён. Организуйте материал вручную — он уже сохранён.</p>}
    <p className="hint">Черновик правок сохраняется на этом устройстве. Данные не отправляются в облако.</p>
    <details><summary>Другие действия</summary><button disabled={busy} onClick={() => setDiscarding(true)}>Загрузить сохранённую версию</button>
      {discarding && <div className="notice"><p>Заменить черновик последней сохранённой версией? Скопируйте нужные правки перед продолжением.</p><button onClick={() => void discard()}>Заменить черновик</button><button onClick={() => setDiscarding(false)}>Оставить черновик</button></div>}
      <button className="danger" disabled={busy} onClick={() => setDeleting(true)}>Убрать материал</button>
      {deleting && <div className="notice"><p>Убрать материал из входящих, памяти и поиска? Исходные файлы останутся на устройстве.</p><button className="danger" disabled={busy} onClick={() => void operate(() => api.deleteMaterial(mutation))}>Да, убрать</button><button onClick={() => setDeleting(false)}>Отмена</button></div>}
    </details>
  </aside>;
}
