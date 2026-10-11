import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { EditorRecoveryDraftDto, MaterialDto } from '../../../../bindings/types';
import type { VemiApi } from '../api';
import { MarkdownNoteEditor } from '../MarkdownNoteEditor';

const id = '00000000-0000-7000-8000-000000000001';
function fixture(): MaterialDto {
  return {
    id, kind: 'text', revision: 1, createdAt: '2026-10-10T00:00:00Z', updatedAt: '2026-10-10T00:00:00Z', deletedAt: null,
    metadata: { title: 'Test note', category: '', project: '', tags: [] }, body: 'initial body', pdfTextStatus: 'not_applicable',
    url: null, originalRef: null, originalName: null,
    analysis: { provider: 'noop', summary: '', suggestedMetadata: null, entities: [], relations: [], suggestedActions: [] },
    confirmed: null, actions: [], policy: { syncAllowed: false, cloudAiAllowed: false }, syncState: 'local', remoteEtag: null,
  };
}
function setup(overrides: { body?: string; draft?: EditorRecoveryDraftDto | null } = {}) {
  const material = fixture();
  if (overrides.body !== undefined) material.body = overrides.body;
  const drafts = new Map<string, EditorRecoveryDraftDto>();
  if (overrides.draft) drafts.set(id, overrides.draft);
  const api = {
    openEditorDocument: vi.fn(async () => ({ material, sourceToken: `${material.revision}`.padStart(64, '0'), sourceDocumentFormat: 1 })),
    getEditorRecoveryDraft: vi.fn(async () => drafts.get(id) ?? null),
    saveEditorRecoveryDraft: vi.fn(async (r: { id: string; body: string; baseRevision: number; baseSourceToken: string; editSequence: number }) => {
      const saved: EditorRecoveryDraftDto = { materialId: r.id, body: r.body, baseRevision: r.baseRevision, baseSourceToken: r.baseSourceToken, editSequence: r.editSequence, modifiedAt: '2026-10-10T00:00:01Z', draftToken: `${r.editSequence}`.padStart(64, '0') };
      drafts.set(id, saved); return saved;
    }),
    deleteEditorRecoveryDraft: vi.fn(async (_id: string, sequence: number, token: string) => {
      const current = drafts.get(id); if (current?.editSequence !== sequence || current.draftToken !== token) return false;
      drafts.delete(id); return true;
    }),
    saveEditorDocument: vi.fn(async (r: { body: string; editSequence: number }) => {
      material.body = r.body; material.revision++;
      return { id, revision: material.revision, sourceToken: `${material.revision}`.padStart(64, '0'), editSequence: r.editSequence, sourceDocumentFormat: 1 };
    }),
    openExternal: vi.fn(async () => {}),
  } as unknown as VemiApi;
  return { api, material, drafts };
}
function recovery(body: string, revision = 1, token = '1'.padStart(64, '0'), sequence = 4): EditorRecoveryDraftDto {
  return { materialId: id, body, baseRevision: revision, baseSourceToken: token, editSequence: sequence, modifiedAt: '2026-10-10T00:00:01Z', draftToken: `${sequence}`.padStart(64, '0') };
}

describe('Markdown note editor autosave and recovery', () => {
  it('writes a recovery generation before canonical save and keeps current input', async () => {
    const { api } = setup({ body: '' });
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('# Новая заметка 📝\nвторая строка');
    await waitFor(() => expect(api.saveEditorDocument).toHaveBeenCalled(), { timeout: 2500 });
    const recoveryCalls = (api.saveEditorRecoveryDraft as unknown as ReturnType<typeof vi.fn>).mock.invocationCallOrder;
    const canonicalCalls = (api.saveEditorDocument as unknown as ReturnType<typeof vi.fn>).mock.invocationCallOrder;
    expect(recoveryCalls[0]).toBeLessThan(canonicalCalls[0]);
    expect(api.saveEditorDocument).toHaveBeenLastCalledWith(expect.objectContaining({ body: '# Новая заметка 📝\nвторая строка', expectedRevision: 1, editSequence: expect.any(Number) }));
    await screen.findByText('Сохранено');
    expect(api.deleteEditorRecoveryDraft).toHaveBeenCalledOnce();
  });

  it('unmounts the Markdown preview while the user is in editor-only mode', async () => {
    const { api } = setup();
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    expect(screen.getByTestId('markdown-preview')).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Редактировать' }));
    expect(screen.queryByTestId('markdown-preview')).toBeNull();
  });

  it('serializes canonical saves and does not let an older acknowledgement replace newer text', async () => {
    const { api, material } = setup({ body: '' });
    const pending: Array<{ request: { body: string; editSequence: number }; resolve: (value: { id: string; revision: number; sourceToken: string; editSequence: number; sourceDocumentFormat: number }) => void }> = [];
    api.saveEditorDocument = vi.fn((request: { body: string; editSequence: number }) => new Promise(resolve => pending.push({ request, resolve }))) as never;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('first generation');
    await waitFor(() => expect(pending).toHaveLength(1), { timeout: 2500 });
    await user.paste(' + newer generation');
    pending[0].resolve({ id, revision: 2, sourceToken: '2'.padStart(64, '0'), editSequence: pending[0].request.editSequence, sourceDocumentFormat: 1 });
    material.revision = 2;
    await waitFor(() => expect(pending).toHaveLength(2), { timeout: 2500 });
    expect(pending[1].request.body).toBe('first generation + newer generation');
    expect(pending[1].request.editSequence).toBeGreaterThan(pending[0].request.editSequence);
    expect(editor.textContent).toContain('first generation + newer generation');
    expect(pending[1].request.body).toContain('first generation + newer generation');
    pending[1].resolve({ id, revision: 3, sourceToken: '3'.padStart(64, '0'), editSequence: pending[1].request.editSequence, sourceDocumentFormat: 1 });
    await screen.findByText('Сохранено');
  });

  it('offers an explicit restore after restart and never restores a stale draft silently', async () => {
    const draft = recovery('unsaved note');
    const { api } = setup({ draft });
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    expect((await screen.findByText(/Найден локальный черновик/)).textContent).toContain('Найден локальный черновик');
    expect(api.saveEditorDocument).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Восстановить черновик' }));
    await waitFor(() => expect(api.saveEditorDocument).toHaveBeenCalledWith(expect.objectContaining({ body: 'unsaved note' })) , { timeout: 2500 });

    const stale = recovery('other unsaved note', 1, 'f'.repeat(64));
    const second = setup({ body: 'new canonical', draft: stale });
    render(<MarkdownNoteEditor id={id} api={second.api} />);
    expect(await screen.findByRole('alert', { name: 'Конфликт версий' })).toBeTruthy();
    expect(screen.getAllByText('new canonical').length).toBeGreaterThan(0);
    expect(screen.getAllByText('other unsaved note').length).toBeGreaterThan(0);
    expect(second.api.saveEditorDocument).not.toHaveBeenCalled();
  });

  it('uses the current canonical version only after an explicit conflict choice', async () => {
    const draft = recovery('stale local', 1, 'f'.repeat(64));
    const { api, drafts } = setup({ body: 'latest server-free local', draft });
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    await user.click(await screen.findByRole('button', { name: 'Оставить текущую версию' }));
    await waitFor(() => expect(api.deleteEditorRecoveryDraft).toHaveBeenCalled());
    expect(api.saveEditorDocument).not.toHaveBeenCalled();
    expect(drafts.size).toBe(0);
  });

  it('keeps the same CodeMirror session when switching edit and preview modes', async () => {
    const { api } = setup();
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(screen.getByRole('button', { name: 'Предпросмотр' }));
    expect(editor.isConnected).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Редактировать' }));
    expect(screen.getByRole('textbox', { name: 'Редактор Markdown' })).toBe(editor);
  });

  it('retries a transient canonical save failure without losing the recovery draft', async () => {
    const { api, material, drafts } = setup({ body: '' });
    const retry = vi.fn(async (request: { body: string; editSequence: number }) => {
      material.body = request.body;
      material.revision++;
      return { id, revision: material.revision, sourceToken: `${material.revision}`.padStart(64, '0'), editSequence: request.editSequence, sourceDocumentFormat: 1 };
    });
    api.saveEditorDocument = vi.fn().mockRejectedValueOnce(new Error('temporary filesystem error')).mockImplementation(retry) as typeof api.saveEditorDocument;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('recoverable body');

    await waitFor(() => expect(api.saveEditorDocument).toHaveBeenCalledTimes(2), { timeout: 5000 });
    await screen.findByText('Сохранено');
    expect(material.body).toBe('recoverable body');
    expect(drafts.size).toBe(0);
  });

  it('publishes a recovered canonical material only after reread confirms index recovery', async () => {
    const { api, material } = setup({ body: '' });
    let resolveRecovery: ((document: { material: MaterialDto; sourceToken: string; sourceDocumentFormat: number }) => void) | undefined;
    let openCount = 0;
    api.openEditorDocument = vi.fn(() => {
      openCount++;
      if (openCount === 1) return Promise.resolve({ material: structuredClone(material), sourceToken: '1'.padStart(64, '0'), sourceDocumentFormat: 1 });
      return new Promise(resolve => { resolveRecovery = resolve; });
    }) as never;
    api.saveEditorDocument = vi.fn(async (request: { body: string }) => {
      material.body = request.body;
      material.metadata.title = 'Canonical title after recovery';
      material.revision = 2;
      throw { code: 'recovery_required', message: 'index recovery required' };
    }) as never;
    const onCanonicalRecovery = vi.fn();
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} onCanonicalMaterial={onCanonicalRecovery} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('recovered body');
    await waitFor(() => expect(resolveRecovery).toBeDefined(), { timeout: 2500 });

    expect(onCanonicalRecovery).not.toHaveBeenCalled();
    expect(screen.getByText('Сохраняется')).toBeTruthy();
    const canonical = structuredClone(material);
    resolveRecovery?.({ material: canonical, sourceToken: '2'.padStart(64, '0'), sourceDocumentFormat: 1 });

    await screen.findByText('Сохранено');
    expect(onCanonicalRecovery).toHaveBeenCalledOnce();
    expect(onCanonicalRecovery).toHaveBeenCalledWith(1, expect.objectContaining({
      id, revision: 2, body: 'recovered body', metadata: expect.objectContaining({ title: 'Canonical title after recovery' }),
    }));
    expect(editor.textContent).toContain('recovered body');
  });

  it('ignores a late recovery reread after the editor closes', async () => {
    const { api, material } = setup({ body: '' });
    let resolveRecovery: ((document: { material: MaterialDto; sourceToken: string; sourceDocumentFormat: number }) => void) | undefined;
    let openCount = 0;
    api.openEditorDocument = vi.fn(() => {
      openCount++;
      if (openCount === 1) return Promise.resolve({ material: structuredClone(material), sourceToken: '1'.padStart(64, '0'), sourceDocumentFormat: 1 });
      return new Promise(resolve => { resolveRecovery = resolve; });
    }) as never;
    api.saveEditorDocument = vi.fn(async (request: { body: string }) => {
      material.body = request.body;
      material.revision = 2;
      throw { code: 'recovery_required', message: 'index recovery required' };
    }) as never;
    const onCanonicalRecovery = vi.fn();
    const user = userEvent.setup();
    const rendered = render(<MarkdownNoteEditor id={id} api={api} onCanonicalMaterial={onCanonicalRecovery} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('recovered body');
    await waitFor(() => expect(resolveRecovery).toBeDefined(), { timeout: 2500 });
    rendered.unmount();
    resolveRecovery?.({ material: structuredClone(material), sourceToken: '2'.padStart(64, '0'), sourceDocumentFormat: 1 });
    await act(async () => { await Promise.resolve(); });
    expect(onCanonicalRecovery).not.toHaveBeenCalled();
  });

  it('publishes the latest full Material after discarding a conflicted draft', async () => {
    const stale = recovery('local recovery text', 0, '0'.repeat(64));
    const { api, material } = setup({ draft: stale });
    const latest = structuredClone(material);
    latest.body = 'external canonical body';
    latest.metadata.title = 'external canonical title';
    latest.revision = 2;
    const onCanonicalMaterial = vi.fn();
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} onCanonicalMaterial={onCanonicalMaterial} />);
    await screen.findByRole('alert', { name: 'Конфликт версий' });
    api.openEditorDocument = vi.fn(async () => ({ material: latest, sourceToken: '2'.padStart(64, '0'), sourceDocumentFormat: 1 })) as never;

    await user.click(screen.getByRole('button', { name: 'Оставить текущую версию' }));
    await screen.findByText('Сохранено');
    expect(onCanonicalMaterial).toHaveBeenCalledOnce();
    expect(onCanonicalMaterial).toHaveBeenCalledWith(1, expect.objectContaining({
      id, revision: 2, body: 'external canonical body', metadata: expect.objectContaining({ title: 'external canonical title' }),
    }));
    expect(screen.getByRole('textbox', { name: 'Редактор Markdown' }).textContent).toContain('external canonical body');
  });

  it('flushes the newest edit generation if text changes during recovery persistence', async () => {
    const { api } = setup({ body: '' });
    const pending: Array<{ body: string; resolve: () => void }> = [];
    api.saveEditorRecoveryDraft = vi.fn((request: { id: string; body: string; baseRevision: number; baseSourceToken: string; editSequence: number }) => new Promise(resolve => {
      pending.push({ body: request.body, resolve: () => resolve({ materialId: request.id, body: request.body, baseRevision: request.baseRevision, baseSourceToken: request.baseSourceToken, editSequence: request.editSequence, modifiedAt: '2026-10-10T00:00:01Z', draftToken: `${request.editSequence}`.padStart(64, '0') }) });
    })) as never;
    let flush: (() => Promise<boolean>) | undefined;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} registerFlush={callback => { flush = callback; }} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('first generation');
    await waitFor(() => expect(flush).toBeDefined());

    let flushing!: Promise<boolean>;
    act(() => { flushing = flush!(); });
    await waitFor(() => expect(pending).toHaveLength(1));
    await user.paste(' + newer generation');
    pending[0].resolve();
    await waitFor(() => expect(pending).toHaveLength(2));
    expect(pending[1].body).toBe('first generation + newer generation');
    pending[1].resolve();

    await expect(flushing).resolves.toBe(true);
  });

  it('allows closing a clean canonical save when obsolete recovery cleanup fails', async () => {
    const { api } = setup({ body: '' });
    api.deleteEditorRecoveryDraft = vi.fn().mockRejectedValue(new Error('temporary cleanup error')) as never;
    let flush: (() => Promise<boolean>) | undefined;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} registerFlush={callback => { flush = callback; }} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('canonically saved');
    await screen.findByText('Сохранено');
    await waitFor(() => expect(api.deleteEditorRecoveryDraft).toHaveBeenCalled());
    expect(await flush?.()).toBe(true);
    expect(api.saveEditorDocument).toHaveBeenCalledOnce();
  });

  it('keeps edits made after a runtime conflict when choosing the local version', async () => {
    const { api, material } = setup({ body: '' });
    const successfulSave = vi.fn(async (request: { body: string; editSequence: number }) => {
      material.body = request.body;
      material.revision++;
      return { id, revision: material.revision, sourceToken: `${material.revision}`.padStart(64, '0'), editSequence: request.editSequence, sourceDocumentFormat: 1 };
    });
    api.saveEditorDocument = vi.fn().mockRejectedValueOnce({ code: 'conflict', message: 'conflict' }).mockImplementation(successfulSave) as typeof api.saveEditorDocument;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('local version');
    await screen.findByRole('alert', { name: 'Конфликт версий' });
    await user.paste(' with newer edits');
    await user.click(screen.getByRole('button', { name: 'Подтвердить и использовать локальные изменения' }));

    await waitFor(() => expect(successfulSave).toHaveBeenCalled());
    expect(successfulSave).toHaveBeenLastCalledWith(expect.objectContaining({ body: 'local version with newer edits' }));
    expect(material.body).toBe('local version with newer edits');
  });

  it('locks the editor until a conflict draft is discarded', async () => {
    const { api } = setup({ body: 'canonical body' });
    api.saveEditorDocument = vi.fn().mockRejectedValue({ code: 'conflict', message: 'conflict' }) as never;
    let finishDelete!: () => void;
    api.deleteEditorRecoveryDraft = vi.fn(async () => {
      await new Promise<void>(resolve => { finishDelete = resolve; });
      return true;
    }) as never;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('local body');
    await screen.findByRole('alert', { name: 'Конфликт версий' });
    await user.click(screen.getByRole('button', { name: 'Оставить текущую версию' }));
    await waitFor(() => expect(finishDelete).toBeDefined());

    expect(editor.getAttribute('contenteditable')).toBe('false');
    await user.type(editor, 'late edit');
    expect(editor.textContent).not.toContain('late edit');
    await act(async () => { finishDelete(); });
    await screen.findByText('Сохранено');
    expect(screen.getByRole('textbox', { name: 'Редактор Markdown' }).textContent).toContain('canonical body');
  });

  it('serializes conflict discard behind an in-flight recovery write', async () => {
    const { api, drafts } = setup({ body: 'canonical body' });
    api.saveEditorDocument = vi.fn().mockRejectedValueOnce({ code: 'conflict', message: 'conflict' }) as never;
    const originalSaveRecovery = api.saveEditorRecoveryDraft as unknown as (request: { id: string; body: string; baseRevision: number; baseSourceToken: string; editSequence: number }) => Promise<EditorRecoveryDraftDto>;
    let finishSecondWrite!: () => void;
    api.saveEditorRecoveryDraft = vi.fn((request: { id: string; body: string; baseRevision: number; baseSourceToken: string; editSequence: number }) => {
      if (request.editSequence === 2) {
        return new Promise<EditorRecoveryDraftDto>(resolve => {
          finishSecondWrite = () => {
            const saved = recovery(request.body, request.baseRevision, request.baseSourceToken, request.editSequence);
            drafts.set(id, saved);
            resolve(saved);
          };
        });
      }
      return originalSaveRecovery(request);
    }) as never;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('local body');
    await screen.findByRole('alert', { name: 'Конфликт версий' });
    await user.paste(' newer local text');
    await waitFor(() => expect(finishSecondWrite).toBeDefined(), { timeout: 2500 });
    await user.click(screen.getByRole('button', { name: 'Оставить текущую версию' }));
    expect(editor.getAttribute('contenteditable')).toBe('false');
    await act(async () => { finishSecondWrite(); });

    await screen.findByText('Сохранено');
    expect(drafts.size).toBe(0);
    expect(screen.getByRole('textbox', { name: 'Редактор Markdown' }).textContent).toContain('canonical body');
  });

  it('re-reads canonical Markdown before discarding a conflict draft', async () => {
    const { api, material } = setup({ body: 'first external version' });
    api.saveEditorDocument = vi.fn().mockRejectedValueOnce({ code: 'conflict', message: 'conflict' }) as never;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('local body');
    await screen.findByRole('alert', { name: 'Конфликт версий' });
    material.body = 'newer external version';
    material.revision++;
    await user.click(screen.getByRole('button', { name: 'Оставить текущую версию' }));

    await screen.findByText('Сохранено');
    const refreshedEditor = screen.getByRole('textbox', { name: 'Редактор Markdown' });
    expect(refreshedEditor.textContent).toContain('newer external version');
    expect(refreshedEditor.textContent).not.toContain('first external version');
  });

  it('retains the recovery draft if canonical re-read fails during conflict discard', async () => {
    const { api, drafts } = setup({ body: 'canonical body' });
    api.saveEditorDocument = vi.fn().mockRejectedValueOnce({ code: 'conflict', message: 'conflict' }) as never;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('local recovery body');
    await screen.findByRole('alert', { name: 'Конфликт версий' });
    api.openEditorDocument = vi.fn().mockRejectedValueOnce({ code: 'storage', message: 'unavailable' }) as never;

    await user.click(screen.getByRole('button', { name: 'Оставить текущую версию' }));
    await screen.findByText(/Не удалось перечитать сохранённую заметку/);
    expect(screen.getByRole('alert', { name: 'Конфликт версий' })).toBeTruthy();
    expect(drafts.size).toBe(1);
    expect(api.deleteEditorRecoveryDraft).not.toHaveBeenCalled();
  });

  it('removes the last known older recovery draft after a newer canonical save', async () => {
    const { api, material, drafts } = setup({ body: '' });
    const originalSaveRecovery = api.saveEditorRecoveryDraft as unknown as (request: { id: string; body: string; baseRevision: number; baseSourceToken: string; editSequence: number }) => Promise<EditorRecoveryDraftDto>;
    api.saveEditorRecoveryDraft = vi.fn(async (request: { id: string; body: string; baseRevision: number; baseSourceToken: string; editSequence: number }) => {
      if (request.editSequence > 1) throw new Error('temporary recovery write failure');
      return originalSaveRecovery(request);
    }) as never;
    let finishFirstSave!: (result: { id: string; revision: number; sourceToken: string; editSequence: number; sourceDocumentFormat: number }) => void;
    api.saveEditorDocument = vi.fn((request: { body: string; editSequence: number }) => {
      if (request.editSequence === 1) {
        return new Promise(resolve => { finishFirstSave = resolve; });
      }
      material.body = request.body;
      material.revision++;
      return Promise.resolve({ id, revision: material.revision, sourceToken: `${material.revision}`.padStart(64, '0'), editSequence: request.editSequence, sourceDocumentFormat: 1 });
    }) as never;
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('older generation');
    await waitFor(() => expect(api.saveEditorRecoveryDraft).toHaveBeenCalledTimes(1), { timeout: 2500 });
    await waitFor(() => expect(finishFirstSave).toBeDefined(), { timeout: 2500 });
    await user.paste(' + newest generation');
    await act(async () => {
      finishFirstSave({ id, revision: 2, sourceToken: '2'.padStart(64, '0'), editSequence: 1, sourceDocumentFormat: 1 });
    });

    await waitFor(() => expect(api.saveEditorDocument).toHaveBeenCalledTimes(2), { timeout: 3000 });
    await screen.findByText('Сохранено');
    expect(api.saveEditorDocument).toHaveBeenLastCalledWith(expect.objectContaining({ body: 'older generation + newest generation' }));
    expect(api.deleteEditorRecoveryDraft).toHaveBeenCalledWith(id, 1, '1'.padStart(64, '0'));
    expect(drafts.size).toBe(0);
  });

  it('does not overwrite a newer recovery generation while explicitly resolving a conflict', async () => {
    const draft = recovery('stale recovery body', 0, '0'.repeat(64));
    const { api } = setup({ body: 'new canonical body', draft });
    const user = userEvent.setup();
    render(<MarkdownNoteEditor id={id} api={api} />);
    await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(screen.getByRole('button', { name: 'Подтвердить и использовать локальные изменения' }));
    await waitFor(() => expect(api.saveEditorDocument).toHaveBeenCalled());
    expect(api.saveEditorDocument).toHaveBeenLastCalledWith(expect.objectContaining({ body: 'stale recovery body' }));
  });
});
