import { useCallback, useEffect, useRef, useState } from 'react';
import type { EditorDocumentDto, EditorRecoveryDraftDto } from '../../../bindings/types';
import type { VemiApi } from './api';
import { MarkdownCodeEditor } from './MarkdownCodeEditor';
import { SafeMarkdownPreview } from './SafeMarkdownPreview';

type Canonical = { body: string; revision: number; sourceToken: string };
type Conflict = { current: Canonical; localBody: string; editSequence: number };
type SaveState = 'loading' | 'saved' | 'dirty' | 'saving' | 'error' | 'conflict' | 'recovery' | 'recovery-required';

function canonical(document: EditorDocumentDto): Canonical {
  return { body: document.material.body, revision: document.material.revision, sourceToken: document.sourceToken };
}
function isErrorCode(error: unknown, code: string) {
  return typeof error === 'object' && error !== null && 'code' in error && error.code === code;
}

export function MarkdownNoteEditor({ id, api, registerFlush, registerCanonicalFlush, registerRebase, registerDiscard, onCanonicalSave, onCanonicalMaterial, onSavePending, readOnly = false }: {
  id: string;
  api: VemiApi;
  registerFlush?: (flush: () => Promise<boolean>) => void;
  registerCanonicalFlush?: (flush: (() => Promise<number | null>) | null) => void;
  registerRebase?: (rebase: ((material: EditorDocumentDto['material']) => Promise<boolean>) | null) => void;
  registerDiscard?: (discard: (() => Promise<boolean>) | null) => void;
  onCanonicalSave?: (previousRevision: number, revision: number, body: string) => void;
  onCanonicalMaterial?: (previousRevision: number, material: EditorDocumentDto['material']) => void;
  onSavePending?: (id: string, pending: boolean) => void;
  readOnly?: boolean;
}) {
  const [loaded, setLoaded] = useState(false);
  const [buffer, setBuffer] = useState('');
  const [saveState, setSaveState] = useState<SaveState>('loading');
  const [recovery, setRecovery] = useState<EditorRecoveryDraftDto | null>(null);
  const [recoveryPrompt, setRecoveryPrompt] = useState(false);
  const [conflict, setConflict] = useState<Conflict | null>(null);
  const [draftError, setDraftError] = useState(false);
  const [bodyTooLarge, setBodyTooLarge] = useState(false);
  const [nulRejected, setNulRejected] = useState(false);
  const [smallScreen, setSmallScreen] = useState(false);
  const [mode, setMode] = useState<'edit' | 'preview' | 'split'>('split');
  const [mobileMode, setMobileMode] = useState<'edit' | 'preview'>('edit');
  const [loadError, setLoadError] = useState(false);
  const [resolutionInProgress, setResolutionInProgress] = useState(false);
  const [resolutionError, setResolutionError] = useState(false);
  const [editorGeneration, setEditorGeneration] = useState(0);

  const mounted = useRef(false);
  const mountGeneration = useRef(0);
  const sequence = useRef(0);
  const canonicalRef = useRef<Canonical | null>(null);
  const draftBaseRef = useRef<Canonical | null>(null);
  const bufferRef = useRef('');
  const recoveryRef = useRef<EditorRecoveryDraftDto | null>(null);
  const conflictRef = useRef<Conflict | null>(null);
  const resolutionLock = useRef(false);
  const dirty = useRef(false);
  const drafts = useRef(new Map<number, EditorRecoveryDraftDto>());
  const queue = useRef<Promise<void>>(Promise.resolve());
  const draftTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const retryTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const retryCount = useRef(0);
  const onCanonicalSaveRef = useRef(onCanonicalSave);
  onCanonicalSaveRef.current = onCanonicalSave;
  const onCanonicalMaterialRef = useRef(onCanonicalMaterial);
  onCanonicalMaterialRef.current = onCanonicalMaterial;
  const onSavePendingRef = useRef(onSavePending);
  onSavePendingRef.current = onSavePending;

  const showState = useCallback((state: SaveState) => { if (mounted.current) setSaveState(state); }, []);
  const applyCanonical = useCallback((value: Canonical) => {
    canonicalRef.current = value;
  }, []);

  useEffect(() => {
    const generation = ++mountGeneration.current;
    mounted.current = true;
    let active = true;
    void (async () => {
      try {
        const [document, savedDraft] = await Promise.all([
          api.openEditorDocument(id),
          api.getEditorRecoveryDraft(id),
        ]);
        if (!active) return;
        const current = canonical(document);
        applyCanonical(current);
        draftBaseRef.current = current;
        bufferRef.current = current.body;
        setBuffer(current.body);
        if (savedDraft) {
          bufferRef.current = savedDraft.body;
          setBuffer(savedDraft.body);
          sequence.current = savedDraft.editSequence;
          recoveryRef.current = savedDraft;
          setRecovery(savedDraft);
          setRecoveryPrompt(true);
          draftBaseRef.current = {
            body: current.body,
            revision: savedDraft.baseRevision,
            sourceToken: savedDraft.baseSourceToken,
          };
          drafts.current.set(savedDraft.editSequence, savedDraft);
          const hasConflict = savedDraft.baseRevision !== current.revision || savedDraft.baseSourceToken !== current.sourceToken;
          if (hasConflict) {
            const nextConflict = { current, localBody: savedDraft.body, editSequence: savedDraft.editSequence };
            conflictRef.current = nextConflict;
            setConflict(nextConflict);
            showState('conflict');
          } else {
            showState('recovery');
          }
        } else {
          showState('saved');
        }
        setLoaded(true);
      } catch {
        if (!active) return;
        setLoadError(true);
        showState('error');
      }
    })();
    return () => {
      active = false;
      mounted.current = false;
      mountGeneration.current = generation + 1;
      if (draftTimer.current) clearTimeout(draftTimer.current);
      if (saveTimer.current) clearTimeout(saveTimer.current);
      if (retryTimer.current) clearTimeout(retryTimer.current);
      const current = canonicalRef.current;
      const text = bufferRef.current;
      const editSequence = sequence.current;
      if (current && dirty.current) {
        void api.saveEditorRecoveryDraft({
          id, body: text, baseRevision: draftBaseRef.current?.revision ?? current.revision,
          baseSourceToken: draftBaseRef.current?.sourceToken ?? current.sourceToken, editSequence,
        }).catch(() => {});
      }
    };
  }, [api, id, applyCanonical, showState]);

  useEffect(() => {
    const query = window.matchMedia('(max-width: 760px)');
    const update = () => setSmallScreen(query.matches);
    update();
    query.addEventListener?.('change', update);
    return () => query.removeEventListener?.('change', update);
  }, []);

  const persistRecovery = useCallback(async (editSequence: number, body: string) => {
    if (editSequence !== sequence.current) return null;
    const base = draftBaseRef.current;
    if (!base) return null;
    try {
      const saved = await api.saveEditorRecoveryDraft({
        id, body, baseRevision: base.revision, baseSourceToken: base.sourceToken, editSequence,
      });
      if (editSequence !== sequence.current || resolutionLock.current) {
        await api.deleteEditorRecoveryDraft(id, saved.editSequence, saved.draftToken).catch(() => false);
        return null;
      }
      drafts.current.set(editSequence, saved);
      recoveryRef.current = saved;
      if (mounted.current && editSequence === sequence.current) {
        setRecovery(saved);
        setDraftError(false);
      }
      return saved;
    } catch {
      if (mounted.current && editSequence === sequence.current) {
        setDraftError(true);
      }
      return null;
    }
  }, [api, id]);

  const enqueue = useCallback(<T,>(operation: () => Promise<T>): Promise<T> => {
    const next = queue.current.then(operation, operation);
    queue.current = next.then(() => {}, () => {});
    return next;
  }, []);

  const removeDraft = useCallback(async (saved: EditorRecoveryDraftDto | null) => {
    if (!saved) return;
    try {
      const deleted = await api.deleteEditorRecoveryDraft(id, saved.editSequence, saved.draftToken);
      if (deleted) {
        drafts.current.delete(saved.editSequence);
        if (recoveryRef.current?.draftToken === saved.draftToken) {
          recoveryRef.current = null;
          if (mounted.current) setRecovery(null);
        }
      }
    } catch {
      if (mounted.current) setDraftError(true);
    }
  }, [api, id]);

  const persistAndSave = useCallback(async (editSequence: number, body: string) => {
    if (editSequence !== sequence.current || conflictRef.current) return;
    showState('saving');
    let draft = drafts.current.get(editSequence) ?? null;
    if (!draft) draft = await persistRecovery(editSequence, body);
    const base = canonicalRef.current;
    if (!base || editSequence !== sequence.current || conflictRef.current) return;
    onSavePendingRef.current?.(id, true);
    try {
      const saved = await api.saveEditorDocument({
        id, body, expectedRevision: base.revision,
        expectedSourceToken: base.sourceToken, editSequence,
      });
      applyCanonical({ body, revision: saved.revision, sourceToken: saved.sourceToken });
      onCanonicalSaveRef.current?.(base.revision, saved.revision, body);
      draftBaseRef.current = { body, revision: saved.revision, sourceToken: saved.sourceToken };
      if (editSequence === sequence.current && body === bufferRef.current) {
        dirty.current = false;
        retryCount.current = 0;
        if (retryTimer.current) clearTimeout(retryTimer.current);
        setDraftError(false);
        showState('saved');
        const obsoleteDraft = draft ?? recoveryRef.current;
        if (obsoleteDraft && obsoleteDraft.editSequence <= editSequence) {
          await removeDraft(obsoleteDraft);
        }
      } else if (mounted.current) {
        showState('dirty');
      }
    } catch (error) {
      if (isErrorCode(error, 'conflict') || isErrorCode(error, 'recovery_required')) {
        try {
          // A successful open rereads the canonical source after Rust has refreshed
          // the rebuildable SQLite/FTS index. Do not report recovered/saved until it
          // completes, and do not publish a late result after this editor closes.
          const generation = mountGeneration.current;
          const latestDocument = await api.openEditorDocument(id);
          if (!mounted.current || generation !== mountGeneration.current) return;
          const latest = canonical(latestDocument);
          applyCanonical(latest);
          if (latest.body === body && isErrorCode(error, 'recovery_required')) {
            onCanonicalMaterialRef.current?.(base.revision, latestDocument.material);
            draftBaseRef.current = latest;
            if (editSequence === sequence.current && body === bufferRef.current) {
              dirty.current = false;
              setDraftError(false);
              showState('saved');
              const obsoleteDraft = draft ?? recoveryRef.current;
              if (obsoleteDraft && obsoleteDraft.editSequence <= editSequence) {
                await removeDraft(obsoleteDraft);
              }
            } else if (mounted.current) {
              showState('dirty');
            }
            return;
          }
          const nextConflict = { current: latest, localBody: bufferRef.current, editSequence: sequence.current };
          conflictRef.current = nextConflict;
          if (mounted.current) setConflict(nextConflict);
          showState('conflict');
        } catch {
          showState(isErrorCode(error, 'recovery_required') ? 'recovery-required' : 'error');
        }
      } else {
        showState('error');
        const retryDelays = [1_000, 3_000, 8_000];
        if (editSequence === sequence.current && retryCount.current < retryDelays.length && !retryTimer.current) {
          const delay = retryDelays[retryCount.current++];
          retryTimer.current = setTimeout(() => {
            retryTimer.current = null;
            void enqueue(() => persistAndSave(editSequence, body));
          }, delay);
        }
      }
    } finally {
      onSavePendingRef.current?.(id, false);
    }
  }, [api, applyCanonical, enqueue, id, persistRecovery, removeDraft, showState]);

  const scheduleDraftAndSave = useCallback((editSequence: number, body: string) => {
    if (draftTimer.current) clearTimeout(draftTimer.current);
    if (saveTimer.current) clearTimeout(saveTimer.current);
    draftTimer.current = setTimeout(() => {
      void enqueue(() => persistRecovery(editSequence, body).then(() => {}));
    }, 160);
    saveTimer.current = setTimeout(() => {
      void enqueue(() => persistAndSave(editSequence, body));
    }, 500);
  }, [enqueue, persistAndSave, persistRecovery]);

  const changeBuffer = useCallback((value: string) => {
    if (resolutionLock.current) return;
    bufferRef.current = value;
    setBuffer(value);
    dirty.current = true;
    const nextSequence = sequence.current + 1;
    if (!Number.isSafeInteger(nextSequence) || nextSequence > 0xffff_ffff) {
      showState('error');
      return;
    }
    sequence.current = nextSequence;
    retryCount.current = 0;
    if (retryTimer.current) { clearTimeout(retryTimer.current); retryTimer.current = null; }
    setBodyTooLarge(false);
    setNulRejected(false);
    showState(conflictRef.current ? 'conflict' : 'dirty');
    scheduleDraftAndSave(nextSequence, value);
  }, [scheduleDraftAndSave, showState]);

  const flushRecovery = useCallback(async () => {
    while (dirty.current) {
      const text = bufferRef.current;
      const editSequence = sequence.current;
      if (draftTimer.current) clearTimeout(draftTimer.current);
      if (saveTimer.current) clearTimeout(saveTimer.current);
      let result: EditorRecoveryDraftDto | null = null;
      await enqueue(async () => {
        if (!dirty.current || editSequence !== sequence.current || text !== bufferRef.current) return;
        result = await persistRecovery(editSequence, text);
      });
      if (!dirty.current) return true;
      if (editSequence === sequence.current && text === bufferRef.current) return result !== null;
    }
    // A clean buffer means canonical save or an explicit user choice already
    // made the visible text safe. Failure to delete an obsolete recovery file
    // must not prevent closing a clean editor.
    return true;
  }, [enqueue, persistRecovery]);

  const flushCanonical = useCallback(async (): Promise<number | null> => {
    if (conflictRef.current || (!dirty.current && recoveryRef.current && recoveryRef.current.body !== canonicalRef.current?.body)) return null;
    while (dirty.current) {
      const text = bufferRef.current;
      const editSequence = sequence.current;
      if (draftTimer.current) clearTimeout(draftTimer.current);
      if (saveTimer.current) clearTimeout(saveTimer.current);
      if (retryTimer.current) { clearTimeout(retryTimer.current); retryTimer.current = null; }
      retryCount.current = 0;
      await enqueue(() => persistAndSave(editSequence, text));
      if (conflictRef.current) return null;
      if (!dirty.current) return canonicalRef.current?.revision ?? null;
      if (editSequence === sequence.current && text === bufferRef.current) return null;
    }
    return canonicalRef.current?.revision ?? null;
  }, [enqueue, persistAndSave]);

  const rebaseCanonical = useCallback(async (expected: EditorDocumentDto['material']): Promise<boolean> => {
    if (!mounted.current || dirty.current || conflictRef.current) return false;
    try {
      const document = await api.openEditorDocument(id);
      const fresh = canonical(document);
      if (!mounted.current || dirty.current || conflictRef.current || fresh.revision < expected.revision) return false;
      const previous = canonicalRef.current;
      applyCanonical(fresh);
      draftBaseRef.current = fresh;
      if (bufferRef.current !== fresh.body) {
        bufferRef.current = fresh.body;
        setBuffer(fresh.body);
        setEditorGeneration(generation => generation + 1);
      }
      if (previous && fresh.revision !== previous.revision) onCanonicalMaterialRef.current?.(previous.revision, document.material);
      showState('saved');
      return true;
    } catch {
      if (mounted.current) {
        setLoadError(true);
        showState('recovery-required');
      }
      return false;
    }
  }, [api, applyCanonical, id, showState]);

  useEffect(() => {
    registerFlush?.(flushRecovery);
    return () => registerFlush?.(async () => true);
  }, [flushRecovery, registerFlush]);

  useEffect(() => {
    registerCanonicalFlush?.(flushCanonical);
    return () => registerCanonicalFlush?.(null);
  }, [flushCanonical, registerCanonicalFlush]);

  useEffect(() => {
    registerRebase?.(rebaseCanonical);
    return () => registerRebase?.(null);
  }, [rebaseCanonical, registerRebase]);

  const saveNow = useCallback(() => {
    if (!dirty.current || conflictRef.current) return;
    const editSequence = sequence.current;
    const text = bufferRef.current;
    if (draftTimer.current) clearTimeout(draftTimer.current);
    if (saveTimer.current) clearTimeout(saveTimer.current);
    if (retryTimer.current) { clearTimeout(retryTimer.current); retryTimer.current = null; }
    retryCount.current = 0;
    void enqueue(() => persistAndSave(editSequence, text));
  }, [enqueue, persistAndSave]);

  const clearDraftChoice = useCallback(async () => {
    if (resolutionLock.current) return false;
    const activeConflict = conflictRef.current;
    if (draftTimer.current) clearTimeout(draftTimer.current);
    if (saveTimer.current) clearTimeout(saveTimer.current);
    if (retryTimer.current) { clearTimeout(retryTimer.current); retryTimer.current = null; }
    const nextSequence = Math.max(sequence.current, activeConflict?.editSequence ?? 0) + 1;
    if (nextSequence > 0xffff_ffff) { setResolutionError(true); return false; }
    sequence.current = nextSequence;
    resolutionLock.current = true;
    setResolutionInProgress(true);
    setResolutionError(false);
    const reread: { material?: EditorDocumentDto['material']; previousRevision?: number } = {};
    try {
      const cleared = await enqueue(async () => {
        const currentDocument = await api.openEditorDocument(id);
        const current = canonical(currentDocument);
        const latestDraft = await api.getEditorRecoveryDraft(id);
        if (latestDraft) {
          const deleted = await api.deleteEditorRecoveryDraft(id, latestDraft.editSequence, latestDraft.draftToken);
          if (!deleted) return false;
        }
        reread.material = currentDocument.material;
        reread.previousRevision = canonicalRef.current?.revision ?? current.revision;
        applyCanonical(current);
        draftBaseRef.current = current;
        bufferRef.current = current.body;
        setBuffer(current.body);
        setEditorGeneration(generation => generation + 1);
        recoveryRef.current = null;
        drafts.current.clear();
        setRecovery(null);
        setConflict(null);
        conflictRef.current = null;
        setRecoveryPrompt(false);
        dirty.current = false;
        return true;
      });
      if (!cleared) setResolutionError(true);
      else if (mounted.current && reread.material) {
        const previousRevision = reread.previousRevision ?? reread.material.revision;
        onCanonicalMaterialRef.current?.(previousRevision, reread.material);
        showState('saved');
      }
      return cleared;
    } catch {
      setResolutionError(true);
      return false;
    } finally {
      resolutionLock.current = false;
      setResolutionInProgress(false);
    }
  }, [api, applyCanonical, enqueue, id, showState]);

  useEffect(() => {
    registerDiscard?.(clearDraftChoice);
    return () => registerDiscard?.(null);
  }, [clearDraftChoice, registerDiscard]);

  const restoreDraft = useCallback((saved: EditorRecoveryDraftDto | null) => {
    if (!saved) return;
    const current = canonicalRef.current;
    if (!current) return;
    const nextSequence = Math.max(sequence.current, saved.editSequence) + 1;
    if (nextSequence > 0xffff_ffff) { showState('error'); return; }
    if (conflictRef.current) {
      conflictRef.current = null;
      setConflict(null);
    }
    recoveryRef.current = saved;
    setRecovery(saved);
    setRecoveryPrompt(false);
    setDraftError(false);
    draftBaseRef.current = current;
    sequence.current = nextSequence;
    bufferRef.current = saved.body;
    setBuffer(saved.body);
    dirty.current = true;
    showState('dirty');
    scheduleDraftAndSave(nextSequence, saved.body);
  }, [scheduleDraftAndSave, showState]);

  const chooseCurrentVersion = useCallback(() => { void clearDraftChoice(); }, [clearDraftChoice]);

  const useLocalVersion = useCallback(() => {
    const activeConflict = conflictRef.current;
    if (!activeConflict) return;
    applyCanonical(activeConflict.current);
    draftBaseRef.current = activeConflict.current;
    conflictRef.current = null;
    setConflict(null);
    const nextSequence = Math.max(sequence.current, activeConflict.editSequence) + 1;
    const localBody = bufferRef.current;
    sequence.current = nextSequence;
    bufferRef.current = localBody;
    setBuffer(localBody);
    dirty.current = true;
    setRecoveryPrompt(false);
    showState('dirty');
    if (draftTimer.current) clearTimeout(draftTimer.current);
    if (saveTimer.current) clearTimeout(saveTimer.current);
    void enqueue(() => persistAndSave(nextSequence, localBody));
  }, [applyCanonical, enqueue, persistAndSave, showState]);

  const stateLabel = {
    loading: 'Загружается', saved: 'Сохранено', dirty: 'Есть изменения', saving: 'Сохраняется',
    error: 'Ошибка сохранения', conflict: 'Конфликт версий', recovery: 'Найден черновик восстановления',
    'recovery-required': 'Требуется восстановление',
  }[saveState];

  if (loadError) return <section className="note-editor" aria-label="Редактор заметки"><p role="alert">Не удалось открыть Markdown-документ. Ваш материал не изменён.</p></section>;
  const recovered = recovery;
  const previewVisible = smallScreen ? mobileMode === 'preview' : mode !== 'edit';
  return <section className="note-editor" aria-label="Редактор заметки">
    <div className="note-editor-toolbar">
      <h3>Заметка</h3>
      <div className="note-editor-status" role="status" aria-live="polite">{stateLabel}</div>
      <div className="note-editor-controls" aria-label="Режим Markdown">
        <button type="button" aria-pressed={mobileMode === 'edit'} onClick={() => { setMode('edit'); setMobileMode('edit'); }}>Редактировать</button>
        <button type="button" aria-pressed={mobileMode === 'preview'} onClick={() => { setMode('preview'); setMobileMode('preview'); }}>Предпросмотр</button>
        {!smallScreen && <button type="button" aria-pressed={mode === 'split'} onClick={() => setMode('split')}>Разделить</button>}
        <button type="button" onClick={saveNow} disabled={!loaded || !dirty.current || !!conflict || readOnly}>Сохранить · Ctrl+S</button>
      </div>
    </div>
    {draftError && <p className="error" role="alert">Черновик восстановления не удалось записать. Текст остаётся в редакторе; проверьте доступность хранилища и нажмите «Сохранить».</p>}
    {resolutionError && <p className="error" role="alert">Не удалось перечитать сохранённую заметку или удалить локальный черновик. Ничего не отброшено; повторите выбор.</p>}
    {bodyTooLarge && <p className="error" role="alert">Текст не добавлен: размер заметки не может превышать 1 МиБ в UTF-8.</p>}
    {nulRejected && <p className="error" role="alert">Текст не добавлен: заметка не может содержать нулевой символ.</p>}
    {saveState === 'recovery-required' && <p className="error" role="alert">Состояние сохранения не удалось проверить. Локальный черновик сохранён; не повторяйте запись до перечитывания материала.</p>}
    {recoveryPrompt && recovered && !conflict && <div className="notice" role="alert">
      <p>Найден локальный черновик от {new Date(recovered.modifiedAt).toLocaleString()}. Он ещё не применён к заметке.</p>
      <button type="button" disabled={resolutionInProgress} onClick={() => restoreDraft(recovered)}>Восстановить черновик</button>
      <button type="button" disabled={resolutionInProgress} onClick={() => void clearDraftChoice()}>Оставить сохранённую версию</button>
    </div>}
    {conflict && <div className="editor-conflict" role="alert" aria-label="Конфликт версий">
      <h4>Сохранённая заметка изменилась</h4>
      <p>Сравните обе версии. Выбор локального текста явно заменит текущую версию после новой CAS-проверки.</p>
      <div className="editor-conflict-versions">
        <div><strong>Сейчас сохранено</strong><pre>{conflict.current.body}</pre></div>
        <div><strong>Ваш черновик</strong><pre>{conflict.localBody}</pre></div>
      </div>
      <button type="button" disabled={resolutionInProgress} onClick={() => void chooseCurrentVersion()}>Оставить текущую версию</button>
      <button type="button" className="primary" disabled={resolutionInProgress} onClick={useLocalVersion}>Подтвердить и использовать локальные изменения</button>
    </div>}
    <div className={`note-editor-panes mode-${mode}${smallScreen ? ' narrow' : ''}`}>
      <div className="note-editor-pane editor-pane" hidden={smallScreen && mobileMode !== 'edit'}>
        <MarkdownCodeEditor key={editorGeneration} value={buffer} onChange={changeBuffer} onSave={saveNow} onLimitExceeded={() => setBodyTooLarge(true)} onNulDetected={() => setNulRejected(true)} readOnly={!loaded || recoveryPrompt || resolutionInProgress || !!loadError || readOnly} />
      </div>
      <div className="note-editor-pane preview-pane" hidden={smallScreen && mobileMode !== 'preview'}>
        {previewVisible && <SafeMarkdownPreview source={buffer} api={api} />}
      </div>
    </div>
    {draftError && <p className="hint">Не закрывайте карточку, пока не скопируете текст или не появится «Сохранено».</p>}
    {saveState === 'error' && <p className="error" role="alert">Автосохранение не удалось после повторных попыток. Черновик восстановления сохранён, если хранилище доступно; нажмите «Сохранить» для повтора.</p>}
  </section>;
}
