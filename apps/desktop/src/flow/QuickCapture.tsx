import { useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { localError, type VemiApi } from '../api';
import { automaticTitle, captureIssue, DRAFT_KEY, emptySession, readSession, urlCandidate, type CaptureSession } from './capture';
import { FlowDialog } from './FlowDialog';
import './flow.css';

export function QuickCapture({ api, onClose, onReviewInbox, draftKey = DRAFT_KEY }: {
  api: Pick<VemiApi, 'captureText' | 'captureUrl'>;
  onClose: () => void; onReviewInbox: () => void; draftKey?: string;
}) {
  const [initial] = useState(() => readSession(draftKey));
  const [session, setSession] = useState(initial.session);
  const [warning, setWarning] = useState(initial.warning);
  const [error, setError] = useState('');
  const [checked, setChecked] = useState(false);
  const sending = useRef(false);
  const mounted = useRef(true);
  const content = useRef<HTMLTextAreaElement>(null);
  const success = useRef<HTMLHeadingElement>(null);
  const uncertain = useRef<HTMLHeadingElement>(null);
  const titleId = useId();
  const busy = session.phase === 'pending';
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => {
    if (session.phase === 'pending') content.current?.focus();
    if (session.phase === 'saved') success.current?.focus();
    if (session.phase === 'uncertain') uncertain.current?.focus();
  }, [session.phase]);
  function remember(next: CaptureSession): boolean {
    if (mounted.current) setSession(next);
    // Preserve an unreadable stored draft; do not replace unknown bytes with an
    // empty session merely because the user opened this prototype.
    if (initial.warning) return false;
    try {
      localStorage.setItem(draftKey, JSON.stringify(next));
      if (mounted.current) setWarning('');
      return true;
    } catch {
      if (mounted.current) setWarning('Черновик не записан на этом устройстве. Скопируйте текст перед закрытием. Отправка заблокирована до восстановления локального черновика.');
      return false;
    }
  }
  function edit(change: Partial<CaptureSession['draft']>) {
    if (sending.current || session.phase !== 'editing') return;
    setError('');
    remember({ ...session, draft: { ...session.draft, ...change } });
  }
  function finish(attempted: CaptureSession, next: CaptureSession) {
    try {
      const stored = JSON.parse(localStorage.getItem(draftKey) ?? 'null') as CaptureSession | null;
      // A remounted panel may have verified, edited or started another attempt.
      // Late completion of this attempt must never replace that newer draft.
      if (stored?.attemptId === attempted.attemptId && ['pending', 'uncertain'].includes(stored.phase)) {
        remember(next); return;
      }
    } catch { /* Unknown ownership: preserve storage bytes and the pending intent. */ }
    if (mounted.current) {
      setSession({ ...attempted, phase: 'uncertain' });
      setWarning('Состояние локального черновика изменилось. Результат этой попытки нельзя подтвердить в панели; проверьте входящие. Новые данные черновика не перезаписаны.');
    }
  }
  async function save(event?: FormEvent) {
    event?.preventDefault();
    if (sending.current || session.phase !== 'editing') return;
    const issue = captureIssue(session.draft);
    if (issue) { setError(issue); return; }
    sending.current = true;
    const attempted: CaptureSession = { ...session, phase: 'pending', attemptId: crypto.randomUUID() };
    // Intent must survive a remount/restart before any call can publish Markdown.
    if (!remember(attempted)) {
      setSession(session); sending.current = false; return;
    }
    setError('');
    const metadata = { title: session.draft.title || automaticTitle(session.draft.content), category: '', project: '', tags: [] };
    try {
      const result = session.draft.kind === 'url'
        ? await api.captureUrl({ metadata, url: urlCandidate(session.draft.content)!, body: '' })
        : await api.captureText({ metadata, body: session.draft.content });
      finish(attempted, { ...attempted, phase: 'saved', receipt: { id: result.id, title: result.metadata.title } });
    } catch (failure) {
      // App::capture may throw after canonical publication. Any IPC error is
      // conservatively ambiguous; never retry or erase the draft automatically.
      finish(attempted, { ...attempted, phase: 'uncertain' });
      if (mounted.current) setError(localError(failure).message);
    } finally { sending.current = false; }
  }
  const candidate = urlCandidate(session.draft.content);
  return <FlowDialog titleId={titleId} onClose={onClose} busy={busy}>
    <header className="flow-heading"><div><span className="flow-eyebrow">VEMI · БЫСТРЫЙ ЗАХВАТ</span><h2 id={titleId}>Сохранить мысль</h2></div><button type="button" onClick={onClose} disabled={busy} aria-label="Закрыть быстрый захват">×</button></header>
    {session.phase === 'saved' ? <section>
      <h3 ref={success} tabIndex={-1}>Сохранено во входящие</h3>
      <p role="status">«{session.receipt?.title}» — на этом устройстве.</p>
      <p className="flow-muted">Текст сохранён. Подтверждение в памяти и разбор можно сделать позже.</p>
      <div className="flow-actions"><button onClick={onReviewInbox}>Открыть входящие</button><button className="flow-primary" onClick={() => { remember(emptySession()); setError(''); setTimeout(() => content.current?.focus(), 0); }}>Ещё мысль</button></div>
    </section> : <form onSubmit={event => { void save(event); }}>
      <label className="flow-label">Мысль или ссылка<textarea ref={content} data-initial-focus aria-describedby={`${titleId}-hint`} readOnly={session.phase !== 'editing'} value={session.draft.content} placeholder="Что важно не потерять?" onChange={event => edit({ content: event.target.value })} onKeyDown={event => {
        if ((event.ctrlKey || event.metaKey) && event.key === 'Enter' && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) {
          event.preventDefault(); event.stopPropagation(); if (!event.repeat) void save();
        }
      }} /></label>
      <p id={`${titleId}-hint`} className="flow-muted">Enter — новая строка · Ctrl/⌘+Enter — сохранить · Esc — закрыть с черновиком</p>
      <fieldset disabled={session.phase !== 'editing'} className="flow-types"><legend>Сохранить как</legend>
        <label><input type="radio" name={titleId} checked={session.draft.kind === 'text'} onChange={() => edit({ kind: 'text' })} /> Текст</label>
        <label><input type="radio" name={titleId} disabled={!candidate} checked={session.draft.kind === 'url'} onChange={() => edit({ kind: 'url' })} /> Ссылка</label>
      </fieldset>
      {candidate && <p className="flow-muted">Похоже на ссылку. Выберите «Ссылка», если хотите сохранить URL. Сайт не открывается.</p>}
      <p className="flow-title-preview">Название: <strong>{session.draft.title || automaticTitle(session.draft.content)}</strong></p>
      <details><summary>Изменить название</summary><label className="flow-label">Название<input readOnly={session.phase !== 'editing'} value={session.draft.title} onChange={event => edit({ title: event.target.value })} placeholder="Автоматически из первой строки" /></label></details>
      {busy && <p role="status">Сохраняем на устройстве…</p>}
      {error && <p role="alert" className="flow-error">{error}</p>}
      {session.phase === 'uncertain' ? <section className="flow-uncertain" aria-label="Неизвестный результат сохранения">
        <h3 ref={uncertain} tabIndex={-1}>Материал мог сохраниться</h3><p>Черновик оставлен. Проверьте входящие и поиск перед повтором, чтобы не создать дубликат.</p>
        <button type="button" onClick={onReviewInbox}>Проверить входящие</button>
        <label><input type="checkbox" checked={checked} onChange={event => setChecked(event.target.checked)} /> Я проверил: записи нет</label>
        <button type="button" disabled={!checked} onClick={() => { remember({ ...session, phase: 'editing', attemptId: null }); setChecked(false); setError('Новая попытка разрешена после вашей проверки. Нажмите «Сохранить» явно.'); }}>Разрешить новую попытку</button>
      </section> : <div className="flow-actions"><span className="flow-muted">Локально · без облака</span><button className="flow-primary" disabled={busy || !session.draft.content.trim()}>{busy ? 'Сохраняем…' : `Сохранить ${session.draft.kind === 'url' ? 'ссылку' : 'текст'}`}</button></div>}
    </form>}
    {warning && <p role="alert" className="flow-error">{warning}</p>}
  </FlowDialog>;
}
