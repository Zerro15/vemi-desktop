import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, it, expect, vi } from 'vitest';
import { App } from '../App';
import type { VemiApi, MaterialDto } from '../api';
import type { ActionDto, CaptureTextRequest, CaptureUrlRequest, CaptureFileRequest, ListRequest, UpdateRequest, ConfirmRequest, MutationRequest, SearchRequest, PolicyRequest, AiRequest, MaterialPage, EditorRecoveryDraftDto, SaveEditorDocumentRequest, SaveEditorRecoveryDraftRequest, MaterialChanged } from '../../../../bindings/types';
const materialId = '00000000-0000-7000-8000-000000000001';
function action(overrides: Partial<ActionDto> = {}): ActionDto {
  return { id: 'action-1', materialId, kind: 'task', title: 'Скинь отчёт', due: '2026-10-09', start: null, end: null,
    confidence: 90, evidence: 'скинь отчёт до пятницы', ...overrides };
}
function fixture(r: CaptureTextRequest, id = materialId): MaterialDto {
  return { id, kind: 'text', revision: 1, createdAt: '2026-10-02T00:00:00Z', updatedAt: '2026-10-02T00:00:00Z', deletedAt: null, metadata: r.metadata, body: r.body, pdfTextStatus: 'not_applicable', url: null, originalRef: null, originalName: null, analysis: { provider: 'rules: local (no model)', summary: '', suggestedMetadata: null, entities: [], relations: [], suggestedActions: [] }, confirmed: null, actions: [], policy: { syncAllowed: false, cloudAiAllowed: false }, syncState: 'local', remoteEtag: null };
}
// UI-only test double. Native smoke separately exercises real IPC/Rust/files/SQLite.
class FakeApi implements VemiApi {
  constructor(private suggestions: ActionDto[] = [], private initialActions: ActionDto[] = []) {}
  async storage(command: 'check' | 'backup') { return command === 'check'
    ? { healthy: true, materials: 2, findings: [], backupName: null, files: null }
    : { healthy: true, materials: 0, findings: [], backupName: 'Vemi backup test', files: 3 }; }
  items: MaterialDto[] = [];
  confirmRequests: ConfirmRequest[] = [];
  removed = vi.fn();
  changed: (event?: MaterialChanged) => void = () => {};
  closeRequested: (() => Promise<boolean>) | null = null;
  async captureText(r: CaptureTextRequest) { const id = this.items.length === 0 ? materialId : materialId.replace(/1$/, String(this.items.length + 1)); const m = fixture(r, id); m.analysis.suggestedActions = this.suggestions.map(a => ({ ...a, materialId: id })); m.actions = this.initialActions.map(a => ({ ...a, materialId: id })); this.items.push(m); return m; }
  async captureUrl(r: CaptureUrlRequest) { const m = await this.captureText(r); m.kind = 'url'; m.url = r.url; return m; }
  async captureFile(r: CaptureFileRequest) { const m = await this.captureText({ ...r, body: '' }); m.kind = 'pdf'; m.pdfTextStatus = 'no_text'; m.originalRef = 'originals/id/source.pdf'; m.originalName = 'fixture.pdf'; return m; }
  async getMaterial(id: string) { return this.items.find(m => m.id === id)!; }
  async listMaterials(r: ListRequest): Promise<MaterialPage> { return { items: this.items.filter(m => !m.deletedAt && (!r.memoryOnly || m.confirmed) && (!r.inboxOnly || !m.confirmed)), nextOffset: null }; }
  async updateMaterial(r: UpdateRequest) { const m = await this.getMaterial(r.id); if (m.revision !== r.expectedRevision) throw { code: 'conflict', message: 'conflict' }; m.metadata = r.metadata; m.revision++; return { ...m }; }
  async deleteMaterial(r: MutationRequest) { const m = await this.getMaterial(r.id); m.deletedAt = '2026-10-02T00:00:01Z'; return { ...m }; }
  async confirmMaterial(r: ConfirmRequest) { const m = await this.getMaterial(r.id); this.confirmRequests.push(structuredClone(r)); m.metadata = r.metadata; m.confirmed = { text: r.text, metadata: r.metadata, confirmedAt: '2026-10-02T00:00:01Z' }; const previous = m.actions; const retained = new Set<string>(); m.actions = r.actions.map((a, index) => { const match = previous.find(old => !retained.has(old.id) && old.kind === a.kind && old.title === a.title && old.due === (a.due ?? null) && old.start === (a.start ?? null) && old.end === (a.end ?? null)); if (match) retained.add(match.id); return { id: match?.id ?? `confirmed-${index + 1}`, materialId: m.id, kind: a.kind, title: a.title, due: a.due ?? null, start: a.start ?? null, end: a.end ?? null, confidence: a.confidence ?? 0, evidence: a.evidence ?? '' }; }); m.revision++; return { ...m }; }
  async reanalyzeMaterial(r: MutationRequest) { const m = await this.getMaterial(r.id); m.analysis.provider = 'noop: no model'; m.revision++; return { ...m }; }
  async searchMaterials(r: SearchRequest) { return { items: this.items.filter(m => !m.deletedAt && m.body.includes(r.query)), nextOffset: null }; }
  async getStoragePolicy(id: string) { const m = await this.getMaterial(id); return { id, revision: m.revision, policy: m.policy }; }
  async setStoragePolicy(r: PolicyRequest) { const m = await this.getMaterial(r.id); m.policy = r.policy; m.revision++; return { ...m }; }
  async requestAiProcessing(r: AiRequest) { return this.reanalyzeMaterial(r); }
  async inspectOriginal() { return { name: 'fixture.txt', sizeBytes: 16, preview: 'original fixture' }; }
  recovery = new Map<string, EditorRecoveryDraftDto>();
  async openEditorDocument(id: string) { const m = await this.getMaterial(id); return { material: m, sourceToken: `${m.revision}`.padStart(64, '0'), sourceDocumentFormat: 1 }; }
  async saveEditorDocument(r: SaveEditorDocumentRequest) { const m = await this.getMaterial(r.id); if (m.revision !== r.expectedRevision || `${m.revision}`.padStart(64, '0') !== r.expectedSourceToken) throw { code: 'conflict', message: 'conflict' }; m.body = r.body; m.revision++; return { id: m.id, revision: m.revision, sourceToken: `${m.revision}`.padStart(64, '0'), editSequence: r.editSequence, sourceDocumentFormat: 1 }; }
  async getEditorRecoveryDraft(id: string) { return this.recovery.get(id) ?? null; }
  async saveEditorRecoveryDraft(r: SaveEditorRecoveryDraftRequest) { const draft: EditorRecoveryDraftDto = { materialId: r.id, body: r.body, baseRevision: r.baseRevision, baseSourceToken: r.baseSourceToken, editSequence: r.editSequence, modifiedAt: '2026-10-10T00:00:00Z', draftToken: `${r.editSequence}`.padStart(64, '0') }; this.recovery.set(r.id, draft); return draft; }
  async deleteEditorRecoveryDraft(id: string, editSequence: number, draftToken: string) { const current = this.recovery.get(id); if (current?.editSequence !== editSequence || current.draftToken !== draftToken) return false; this.recovery.delete(id); return true; }
  async openExternal() {}
  async onCloseRequested(handler: () => Promise<boolean>) { this.closeRequested = handler; return this.removed; }
  async requestClose() { return this.closeRequested ? !(await this.closeRequested()) : false; }
  async status() { return { contractVersion: 1, offline: true, syncSupported: false, cloudAiSupported: false, localAiProvider: 'noop: no model' }; }
  async subscribe(changed: (event: MaterialChanged) => void) { this.changed = (event = { id: materialId, revision: (this.items[0]?.revision ?? 1) + 1 }) => changed(event); return [this.removed]; }
}
async function captured(suggestions: ActionDto[] = [], actions: ActionDto[] = []) {
  const api = new FakeApi(suggestions, actions); const user = userEvent.setup(); const rendered = render(<App api={api} />);
  await user.type(screen.getByLabelText('Текст', { exact: true }), 'offline needle');
  await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
  await screen.findByRole('complementary', { name: 'Материал' });
  return { api, user, ...rendered };
}
function existingActions(count: number) {
  return Array.from({ length: count }, (_, index) => action({
    id: `existing-${index + 1}`, title: `Существующее действие ${index + 1}`, due: null,
    confidence: index % 100, evidence: `evidence-${index + 1}`,
  }));
}
describe('Alpha local desktop UI', () => {
  it('uses the mutation refresh for its material:changed event instead of refreshing the Vault twice', async () => {
    const api = new FakeApi();
    const user = userEvent.setup();
    render(<App api={api} />);
    await waitFor(() => expect(screen.getByRole('heading', { name: 'Главная' })).toBeTruthy());
    const list = vi.spyOn(api, 'listMaterials');
    list.mockClear();
    const capture = api.captureText.bind(api);
    api.captureText = async request => {
      const material = await capture(request);
      api.changed({ id: material.id, revision: material.revision });
      return material;
    };

    await user.type(screen.getByLabelText('Текст', { exact: true }), 'new local material');
    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    await screen.findByRole('complementary', { name: 'Материал' });
    await waitFor(() => expect(screen.getByRole('region', { name: 'Список материалов' }).getAttribute('aria-busy')).toBe('false'));

    expect(list).toHaveBeenCalledTimes(1);
  });

  it('applies a canonical editor save to the parent and list without a second Vault read', async () => {
    const { api, user } = await captured();
    const list = vi.spyOn(api, 'listMaterials');
    list.mockClear();
    const save = api.saveEditorDocument.bind(api);
    api.saveEditorDocument = async request => {
      const result = await save(request);
      api.changed({ id: request.id, revision: result.revision });
      return result;
    };
    const editor = screen.getByTestId('markdown-editor');
    await user.click(editor);
    await user.keyboard('{Control>}a{/Control}');
    await user.paste('canonical editor performance body');
    await waitFor(() => expect(screen.getByText('Сохранено', { selector: '.note-editor-status' })).toBeTruthy(), { timeout: 5000 });
    await waitFor(() => expect(screen.getByRole('complementary').getAttribute('data-revision')).toBe('2'));

    expect(api.items[0].body).toBe('canonical editor performance body');
    expect(screen.getByRole('button', { name: /canonical editor performance body/ })).toBeTruthy();
    expect(list).not.toHaveBeenCalled();
  });

  it('replays a suppressed material:changed event when the mutation response fails', async () => {
    const api = new FakeApi();
    const user = userEvent.setup();
    render(<App api={api} />);
    const capture = api.captureText.bind(api);
    api.captureText = async request => {
      await capture(request);
      api.changed();
      throw new Error('response lost after commit');
    };

    await user.type(screen.getByLabelText('Текст', { exact: true }), 'committed synthetic material');
    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Vemi Desktop'));
    await waitFor(() => expect(screen.getByRole('button', { name: /committed synthetic material/ })).toBeTruthy());

    expect(api.items).toHaveLength(1);
  });

  it('ignores an older material:changed fetch that resolves after a newer revision', async () => {
    const { api, user } = await captured();
    const editor = screen.getByTestId('markdown-editor');
    await user.click(editor);
    await user.keyboard('{Control>}a{/Control}');
    await user.paste('unsaved editor buffer');
    fireEvent.change(screen.getByLabelText('Название материала'), { target: { value: 'unsaved metadata draft' } });

    const older = structuredClone(api.items[0]);
    older.revision = 2;
    older.metadata.title = 'older canonical title';
    older.body = 'older canonical body';
    const newer = structuredClone(api.items[0]);
    newer.revision = 3;
    newer.metadata.title = 'newer canonical title';
    newer.body = 'newer canonical body';
    const pending: Array<{ id: string; resolve: (material: MaterialDto) => void }> = [];
    api.getMaterial = vi.fn((id: string) => new Promise<MaterialDto>(resolve => pending.push({ id, resolve })));

    act(() => { api.changed(); api.changed(); });
    await waitFor(() => expect(pending).toHaveLength(2));
    expect(pending.map(request => request.id)).toEqual([materialId, materialId]);
    await act(async () => { pending[1].resolve(newer); await Promise.resolve(); });
    await waitFor(() => expect(screen.getByRole('complementary').getAttribute('data-revision')).toBe('3'));
    await act(async () => { pending[0].resolve(older); await Promise.resolve(); });

    expect(screen.getByRole('complementary').getAttribute('data-revision')).toBe('3');
    expect(screen.getByRole('heading', { name: 'newer canonical title' })).toBeTruthy();
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('unsaved metadata draft');
    expect(screen.getByTestId('markdown-editor').textContent).toContain('unsaved editor buffer');
  });
  it('keeps a newer Material read during editor rebase instead of restoring the mutation response', async () => {
    const { api, user } = await captured();
    await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    const update = vi.spyOn(api, 'updateMaterial');
    api.openEditorDocument = vi.fn(async id => {
      const fresh = structuredClone(await api.getMaterial(id));
      fresh.revision = 3;
      fresh.metadata.title = 'External concurrent title';
      api.items[0] = fresh;
      return { material: fresh, sourceToken: '3'.padStart(64, '0'), sourceDocumentFormat: 1 };
    }) as never;

    fireEvent.change(screen.getByLabelText('Название материала'), { target: { value: 'Mutation title' } });
    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));

    await waitFor(() => expect(screen.getByRole('complementary').getAttribute('data-revision')).toBe('3'));
    expect(screen.getByRole('heading', { name: 'External concurrent title' })).toBeTruthy();
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Mutation title');
    expect(screen.getAllByText(/Материал изменился/).length).toBeGreaterThan(0);

    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));
    await waitFor(() => expect(update).toHaveBeenCalledTimes(2));
    expect(update.mock.calls.map(([request]) => request.expectedRevision)).toEqual([1, 1]);
    expect(api.items[0].metadata.title).toBe('External concurrent title');
  });
  it('advances the metadata draft when a newer rebase includes the successful metadata mutation', async () => {
    const { api, user } = await captured();
    await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    const update = vi.spyOn(api, 'updateMaterial');
    let addConcurrentBodyRevision = true;
    api.openEditorDocument = vi.fn(async id => {
      const fresh = structuredClone(await api.getMaterial(id));
      if (addConcurrentBodyRevision) {
        addConcurrentBodyRevision = false;
        fresh.revision = 3;
        api.items[0] = structuredClone(fresh);
      }
      return { material: fresh, sourceToken: `${fresh.revision}`.padStart(64, '0'), sourceDocumentFormat: 1 };
    }) as never;

    fireEvent.change(screen.getByLabelText('Название материала'), { target: { value: 'Mutation title' } });
    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));

    await waitFor(() => expect(screen.getByRole('complementary').getAttribute('data-revision')).toBe('3'));
    expect(screen.getByRole('heading', { name: 'Mutation title' })).toBeTruthy();
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Mutation title');
    expect(screen.queryByText(/Материал изменился/)).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));
    await waitFor(() => expect(update).toHaveBeenCalledTimes(2));
    expect(update.mock.calls.map(([request]) => request.expectedRevision)).toEqual([1, 3]);
    expect(api.items[0].metadata.title).toBe('Mutation title');
    expect(api.items[0].revision).toBe(4);
  });
  it('refreshes the parent and list after recovery_required without replacing user drafts', async () => {
    const { api, user } = await captured();
    const editor = await screen.findByTestId('markdown-editor');
    const canonical = api.items[0];
    fireEvent.change(screen.getByLabelText('Название материала'), { target: { value: 'unsaved metadata draft' } });
    let resolveRecovery: ((document: { material: MaterialDto; sourceToken: string; sourceDocumentFormat: number }) => void) | undefined;
    api.openEditorDocument = vi.fn(() => new Promise(resolve => { resolveRecovery = resolve; })) as never;
    api.saveEditorDocument = vi.fn(async (request: SaveEditorDocumentRequest) => {
      canonical.body = request.body;
      canonical.revision = 2;
      canonical.metadata.title = 'canonical title after recovery';
      throw { code: 'recovery_required', message: 'index recovery required' };
    }) as never;

    await user.click(editor);
    await user.keyboard('{Control>}a{/Control}');
    await user.paste('canonical recovered body');
    await waitFor(() => expect(resolveRecovery).toBeDefined(), { timeout: 2500 });

    expect(screen.getByRole('complementary').getAttribute('data-revision')).toBe('1');
    expect(screen.getByRole('heading', { name: 'offline needle' })).toBeTruthy();
    expect(screen.getByText('Сохраняется')).toBeTruthy();
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('unsaved metadata draft');

    resolveRecovery?.({ material: structuredClone(canonical), sourceToken: '2'.padStart(64, '0'), sourceDocumentFormat: 1 });
    await waitFor(() => expect(screen.getByRole('complementary').getAttribute('data-revision')).toBe('2'));
    await waitFor(() => expect(screen.getByRole('button', { name: /canonical title after recovery/ })).toBeTruthy());
    expect(screen.getByRole('heading', { name: 'canonical title after recovery' })).toBeTruthy();
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('unsaved metadata draft');
    expect(screen.getByTestId('markdown-editor').textContent).toContain('canonical recovered body');
    expect(screen.getByText('Сохранено')).toBeTruthy();
  });
  it('canonically saves the current editor body before a same-card metadata mutation', async () => {
    const { api, user } = await captured();
    const editor = await screen.findByTestId('markdown-editor');
    const saveBody = vi.spyOn(api, 'saveEditorDocument');
    const saveMetadata = vi.spyOn(api, 'updateMaterial');
    await user.click(editor);
    await user.keyboard('{Control>}a{/Control}');
    await user.paste('body saved before metadata');
    const title = screen.getByLabelText('Название материала');
    fireEvent.change(title, { target: { value: 'metadata saved after body' } });
    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));

    await waitFor(() => expect(api.items[0].metadata.title).toBe('metadata saved after body'));
    expect(saveBody).toHaveBeenCalledWith(expect.objectContaining({ body: 'body saved before metadata' }));
    expect(saveBody.mock.invocationCallOrder[0]).toBeLessThan(saveMetadata.mock.invocationCallOrder[0]);
    expect(api.items[0].body).toBe('body saved before metadata');
    expect(api.items[0].revision).toBe(3);
    expect(screen.queryByRole('alert', { name: 'Конфликт версий' })).toBeNull();

    await waitFor(() => expect(screen.getByRole('complementary', { name: 'Материал' }).getAttribute('data-revision')).toBe('3'));
    await user.click(editor);
    await user.keyboard('{Control>}a{/Control}');
    await user.paste('edit after metadata rebase');
    await waitFor(() => expect(saveBody).toHaveBeenCalledTimes(2), { timeout: 2500 });
    await waitFor(() => expect(api.items[0].body).toBe('edit after metadata rebase'));
    expect(api.items[0].revision).toBe(4);
    expect(screen.queryByRole('alert', { name: 'Конфликт версий' })).toBeNull();
  });

  it('discards the CodeMirror buffer and cancels its pending autosave', async () => {
    const { api, user } = await captured();
    const editor = await screen.findByTestId('markdown-editor');
    const saveBody = vi.spyOn(api, 'saveEditorDocument');
    const deleteRecovery = vi.spyOn(api, 'deleteEditorRecoveryDraft');
    await user.click(editor);
    await user.keyboard('{Control>}a{/Control}');
    await user.paste('text the user chose to discard');
    await waitFor(() => expect(api.recovery.has(materialId)).toBe(true), { timeout: 2500 });

    fireEvent.click(screen.getByText('Другие действия'));
    fireEvent.click(screen.getByRole('button', { name: 'Загрузить сохранённую версию' }));
    fireEvent.click(screen.getByRole('button', { name: 'Заменить черновик' }));

    await waitFor(() => expect(deleteRecovery).toHaveBeenCalledWith(materialId, expect.any(Number), expect.any(String)));
    expect(screen.getByRole('complementary', { name: 'Материал' })).toBeTruthy();
    await waitFor(() => expect(screen.getByTestId('markdown-editor').textContent).toBe('offline needle'));
    expect(api.recovery.has(materialId)).toBe(false);
    const resetEditor = screen.getByTestId('markdown-editor');
    await user.click(resetEditor);
    await user.keyboard('{Control>}z{/Control}');
    expect(resetEditor.textContent).toBe('offline needle');
    await new Promise(resolve => setTimeout(resolve, 600));
    expect(saveBody).not.toHaveBeenCalled();
    expect(api.items[0].body).toBe('offline needle');
  });

  it('keeps an existing Detail metadata draft usable after the editor saves only the body', async () => {
    const { api, user } = await captured();
    const editor = await screen.findByTestId('markdown-editor');
    await user.click(editor);
    await user.paste('changed body');
    await waitFor(() => expect(screen.getByText('Сохранено', { exact: true })).toBeTruthy());
    const title = screen.getByLabelText('Название материала');
    await user.clear(title);
    await user.type(title, 'updated metadata title');
    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));
    await waitFor(() => expect(api.items[0].metadata.title).toBe('updated metadata title'));
    expect(api.items[0].revision).toBe(3);
  });
  it('prevents app close when the recovery draft cannot be persisted', async () => {
    const { api, user } = await captured();
    const editor = await screen.findByTestId('markdown-editor');
    api.saveEditorRecoveryDraft = async () => { throw { code: 'storage', message: 'disk unavailable' }; };
    await user.click(editor);
    await user.paste('unsaved note');
    await waitFor(() => expect(screen.getByText('Есть изменения', { exact: true })).toBeTruthy());
    expect(await api.requestClose()).toBe(true);
    await waitFor(() => expect(screen.getAllByRole('alert').some(alert => alert.textContent?.includes('Приложение остаётся открытым.'))).toBe(true));
  });
  it('makes the old note read-only while a newly selected card is loading', async () => {
    const { api, user } = await captured();
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.type(screen.getByLabelText('Текст', { exact: true }), 'second note');
    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    await screen.findByRole('complementary', { name: 'Материал' });
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('button', { name: 'Входящие' }));

    const cards = await screen.findAllByRole('button', { name: /Ждёт подтверждения/ });
    const secondId = api.items[1].id;
    const originalGet = api.getMaterial.bind(api);
    let resolveSecond!: (material: MaterialDto) => void;
    api.getMaterial = vi.fn((id: string) => id === secondId
      ? new Promise<MaterialDto>(resolve => { resolveSecond = resolve; })
      : originalGet(id));
    await user.click(cards[0]);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(cards[1]);
    await waitFor(() => expect(editor.getAttribute('contenteditable')).toBe('false'));
    const preservedText = editor.textContent;
    await user.paste('late change must not enter the old card');
    expect(editor.textContent).toBe(preservedText);
    await act(async () => { resolveSecond(api.items[1]); });
    await screen.findByRole('heading', { level: 2, name: 'second note' });
  });
  it('shows a suggested task with localized due date and selects high confidence by default', async () => {
    await captured([action()]);
    expect(screen.getByRole('region', { name: 'Предложенные действия' })).toBeTruthy();
    expect(screen.getByText('Задача: Скинь отчёт')).toBeTruthy();
    expect(screen.getByText(/до 09\.10\.2026/)).toBeTruthy();
    expect(screen.getByText('Высокая уверенность')).toBeTruthy();
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(true);
  });
  it('shows a suggested event using localized start and end times', async () => {
    const start = '2026-10-10T15:00:00Z'; const end = '2026-10-10T16:30:00Z';
    await captured([action({ kind: 'event', title: 'Созвон', due: null, start, end, evidence: 'созвон завтра в 19:00' })]);
    const format = (value: string) => new Intl.DateTimeFormat('ru-RU', { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' }).format(new Date(value));
    expect(screen.getByText('Событие: Созвон')).toBeTruthy();
    expect(screen.getByText(new RegExp(`${format(start)} – ${format(end)}`))).toBeTruthy();
    expect(screen.getByText(new RegExp(`${format(start)} – ${format(end)}`)).textContent).toContain('15:00');
    expect(screen.getByText(new RegExp(`${format(start)} – ${format(end)}`)).textContent).toContain('16:30');
  });
  it('does not select a low confidence suggestion by default', async () => {
    await captured([action({ confidence: 40 })]);
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(false);
    expect(screen.getByText('Низкая уверенность')).toBeTruthy();
  });
  it('lets the user explicitly select a low confidence suggestion', async () => {
    const { api, user } = await captured([action({ confidence: 40 })]);
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(1);
    expect(api.confirmRequests[0].actions[0]).toMatchObject({ title: 'Скинь отчёт', confidence: 40 });
  });
  it('does not save a suggestion after the user unchecks it', async () => {
    const { api, user } = await captured([action()]);
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toEqual([]);
    expect(api.items[0].actions).toEqual([]);
  });
  it('persists explicit suggestion exclusion through close, navigation and app restart', async () => {
    const { api, user, unmount } = await captured([action()]);
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('button', { name: 'Память' }));
    await screen.findByText(/Здесь будет то, что вы подтвердили/);
    await user.click(screen.getByRole('button', { name: 'Входящие' }));
    await user.click(await screen.findByRole('button', { name: /Ждёт подтверждения/ }));
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(false);
    unmount(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Входящие' }));
    await user.click(await screen.findByRole('button', { name: /Ждёт подтверждения/ }));
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(false);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toEqual([]);
  });
  it('persists an explicit selection and does not reuse a choice for a changed suggestion', async () => {
    const { api, user, unmount } = await captured([action({ confidence: 40 })]);
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    unmount(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Входящие' }));
    await user.click(await screen.findByRole('button', { name: /Ждёт подтверждения/ }));
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    api.items[0].analysis.suggestedActions = [action({ title: 'Другая задача', confidence: 40 })];
    await user.click(screen.getByRole('button', { name: /Ждёт подтверждения/ }));
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(false);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toEqual([]);
  });
  it('clears explicit suggestion choices when the saved material draft is restored', async () => {
    const { api, user } = await captured([action({ confidence: 40 })]);
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    await user.click(screen.getByText('Другие действия'));
    await user.click(screen.getByRole('button', { name: 'Загрузить сохранённую версию' }));
    await user.click(screen.getByRole('button', { name: 'Заменить черновик' }));
    await waitFor(() => expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(false));
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toEqual([]);
  });
  it('keeps suggestion choices isolated between materials', async () => {
    const { api, user } = await captured([action()]);
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('button', { name: 'Главная' }));
    await user.type(screen.getByLabelText('Текст', { exact: true }), 'second material');
    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    await screen.findByRole('complementary', { name: 'Материал' });
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(true);
    expect(api.items[0].id).not.toBe(api.items[1].id);
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('button', { name: 'Входящие' }));
    const firstCard = await screen.findByRole('button', { name: /offline needle/ });
    await user.click(firstCard);
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(false);
  });
  it('saves selected suggestion fields through FakeApi', async () => {
    const suggestion = action({ kind: 'event', title: 'Встреча', due: null,
      start: '2026-10-10T16:30:00Z', end: '2026-10-10T17:30:00Z', confidence: 85, evidence: 'Встреча завтра вечером' });
    const { api, user } = await captured([suggestion]);
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toEqual([{
      kind: 'event', title: 'Встреча', due: null, start: suggestion.start, end: suggestion.end,
      confidence: 85, evidence: 'Встреча завтра вечером',
    }]);
    expect(api.items[0].actions[0]).toMatchObject({ kind: 'event', title: 'Встреча', start: suggestion.start, end: suggestion.end, confidence: 85, evidence: suggestion.evidence });
  });
  it('preserves dates on existing actions when confirming again', async () => {
    const existing = [action(), action({ id: 'action-2', kind: 'event', title: 'Ужин', due: null,
      start: '2026-10-10T16:30:00Z', end: '2026-10-10T18:00:00Z' })];
    const { api, user } = await captured([], existing);
    expect(screen.getByText(/Скинь отчёт · до 09\.10\.2026/)).toBeTruthy();
    expect(screen.getByText(/Ужин ·/)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(2);
    expect(api.confirmRequests[0].actions[0]).toMatchObject({ due: '2026-10-09', title: 'Скинь отчёт' });
    expect(api.confirmRequests[0].actions[1]).toMatchObject({ start: existing[1].start, end: existing[1].end, title: 'Ужин' });
    expect(api.items[0].actions.map(a => [a.due, a.start, a.end])).toEqual([
      ['2026-10-09', null, null], [null, existing[1].start, existing[1].end],
    ]);
  });
  it('deduplicates a selected suggestion already stored as an action', async () => {
    const stored = action(); const suggested = action({ id: 'suggested-1' });
    const { api, user } = await captured([suggested], [stored]);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(1);
    expect(api.confirmRequests[0].actions[0]).toMatchObject({ kind: 'task', title: 'Скинь отчёт', due: '2026-10-09' });
  });
  it('allows 99 existing actions plus one selected suggestion and preserves existing IDs and fields', async () => {
    const existing = existingActions(99); existing[1] = { ...existing[0], id: 'existing-duplicate' };
    const suggestion = action({ title: 'Сто первая задача', due: null, confidence: 87, evidence: 'source quote' });
    const { api, user } = await captured([suggestion], existing);
    expect((screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement).checked).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(100);
    expect(api.confirmRequests[0].actions[99]).toMatchObject({ title: 'Сто первая задача', confidence: 87, evidence: 'source quote' });
    expect(api.items[0].actions.slice(0, 99).map(a => a.id)).toEqual(existing.map(a => a.id));
    expect(api.items[0].actions[0]).toMatchObject({ title: existing[0].title, confidence: existing[0].confidence, evidence: existing[0].evidence });
  });
  it('disables new suggestions at 100 existing actions', async () => {
    const { api, user } = await captured([action({ title: 'Новая задача' })], existingActions(100));
    const checkbox = screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement;
    expect(checkbox.checked).toBe(false);
    expect(checkbox.disabled).toBe(true);
    expect(screen.getByText(/Достигнут лимит 100 действий/)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(100);
  });
  it('limits automatic defaults to available slots when 95 existing actions meet 10 suggestions', async () => {
    const suggestions = Array.from({ length: 10 }, (_, index) => action({ title: `Предложение ${index + 1}`, due: null }));
    const { api, user } = await captured(suggestions, existingActions(95));
    const checkboxes = screen.getAllByRole('checkbox') as HTMLInputElement[];
    expect(checkboxes.filter(checkbox => checkbox.checked)).toHaveLength(5);
    expect(checkboxes.filter(checkbox => checkbox.disabled && !checkbox.checked)).toHaveLength(5);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(100);
  });
  it('uses the same action limit for manual actions and automatic suggestions', async () => {
    const { api, user } = await captured([action({ title: 'Автоматическая задача' })], existingActions(99));
    await user.click(screen.getByText('Добавить задачу, событие или заметку'));
    await user.type(screen.getByLabelText('Название действия (необязательно)'), 'Ручная задача');
    const checkbox = screen.getByRole('checkbox', { name: 'Добавить' }) as HTMLInputElement;
    expect(checkbox.checked).toBe(false);
    expect(checkbox.disabled).toBe(true);
    expect(screen.getByText(/Достигнут лимит 100 действий/)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(100);
    expect(api.confirmRequests[0].actions[99]).toMatchObject({ title: 'Ручная задача' });
  });
  it('frees a slot when a suggestion is unchecked and lets another be selected', async () => {
    const suggestions = [action({ title: 'Автоматическая задача' }), action({ title: 'Выбранная вручную', confidence: 20 })];
    const { api, user } = await captured(suggestions, existingActions(99));
    const checkboxes = screen.getAllByRole('checkbox') as HTMLInputElement[];
    expect(checkboxes[0].checked).toBe(true);
    expect(checkboxes[1].disabled).toBe(true);
    await user.click(checkboxes[0]);
    expect(checkboxes[1].disabled).toBe(false);
    await user.click(checkboxes[1]);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(100);
    expect(api.confirmRequests[0].actions[99].title).toBe('Выбранная вручную');
  });
  it('blocks confirmation when a persisted explicit choice no longer fits after remount', async () => {
    const { api, user, unmount } = await captured([action({ title: 'Низкая уверенность', confidence: 30 })], existingActions(99));
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    unmount();
    api.items[0].actions = existingActions(100).map(a => ({ ...a, materialId: api.items[0].id }));
    render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Входящие' }));
    await user.click(await screen.findByRole('button', { name: /Ждёт подтверждения/ }));
    expect(screen.getByRole('alert').textContent).toMatch(/превышает лимит 100 действий/);
    expect((screen.getByRole('button', { name: 'Подтвердить в памяти' }) as HTMLButtonElement).disabled).toBe(true);
    expect(api.confirmRequests).toHaveLength(0);
    await user.click(screen.getByRole('checkbox', { name: 'Добавить' }));
    expect(screen.queryByRole('alert')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(100);
  });
  it('does not charge an existing duplicate against the 100-action limit', async () => {
    const existing = existingActions(100);
    const { api, user } = await captured([existing[0]], existing);
    const checkbox = screen.getByRole('checkbox', { name: 'Уже добавлено' }) as HTMLInputElement;
    expect(checkbox.checked).toBe(true);
    expect(checkbox.disabled).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toHaveLength(100);
    expect(api.items[0].actions.map(a => a.id)).toEqual(existing.map(a => a.id));
  });
  it('keeps manual confirmation working when there are no suggestions and shows honest local analysis copy', async () => {
    const { api, user } = await captured();
    expect(screen.queryByRole('region', { name: 'Предложенные действия' })).toBeNull();
    expect(screen.getByText('Vemi анализирует материал локально. Вы сами решаете, что сохранить.')).toBeTruthy();
    await user.click(screen.getByText('Добавить задачу, событие или заметку'));
    await user.type(screen.getByLabelText('Название действия (необязательно)'), 'Ручная задача');
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.confirmRequests).toHaveLength(1));
    expect(api.confirmRequests[0].actions).toEqual([{ kind: 'task', title: 'Ручная задача' }]);
  });
  it('captures with automatic title and confirms memory, excluding it from inbox', async () => {
    const { api, user } = await captured();
    expect(api.items[0].metadata.title).toBe('offline needle');
    await user.clear(screen.getByLabelText('Текст памяти')); await user.type(screen.getByLabelText('Текст памяти'), 'user correction');
    await user.type(screen.getByLabelText('Теги через запятую'), 'one, two');
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await waitFor(() => expect(api.items[0].confirmed?.text).toBe('user correction'));
    expect(api.items[0].metadata.tags).toEqual(['one', 'two']);
    await user.click(screen.getByRole('button', { name: 'Входящие' }));
    await screen.findByText(/Всё разобрано/);
    await user.click(screen.getByRole('button', { name: 'Память' }));
    await screen.findByRole('button', { name: /В памяти · Открыть/ });
    expect(screen.queryByRole('complementary')).toBeNull();
  });
  it('persists metadata and memory drafts through closing, navigation and remount', async () => {
    const { api, user, unmount } = await captured();
    await user.clear(screen.getByLabelText('Название материала')); await user.type(screen.getByLabelText('Название материала'), 'Unsaved');
    await user.clear(screen.getByLabelText('Текст памяти')); await user.type(screen.getByLabelText('Текст памяти'), 'Draft memory');
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(await screen.findByRole('button', { name: /Ждёт подтверждения/ }));
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Unsaved');
    unmount(); render(<App api={api} />);
    await user.click(await screen.findByRole('button', { name: /Ждёт подтверждения/ }));
    expect((screen.getByLabelText('Текст памяти') as HTMLInputElement).value).toBe('Draft memory');
    expect(api.items[0].metadata.title).toBe('offline needle');
  });
  it('retains capture draft after IPC failure and restart', async () => {
    const api = new FakeApi(); api.captureText = vi.fn().mockRejectedValue({ code: 'storage', message: 'SQLITE_BUSY C:/private' });
    const user = userEvent.setup(); const { unmount } = render(<App api={api} />);
    await user.type(screen.getByLabelText('Текст', { exact: true }), 'Keep me');
    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    const error = await screen.findByRole('alert'); expect(error.textContent).not.toContain('SQLITE');
    unmount(); render(<App api={api} />);
    expect((screen.getByLabelText('Текст', { exact: true }) as HTMLInputElement).value).toBe('Keep me');
  });
  it('keeps the text draft when a file is captured', async () => {
    const api = new FakeApi(); const user = userEvent.setup(); render(<App api={api} />);
    await user.type(screen.getByLabelText('Текст', { exact: true }), 'separate thought');
    await user.click(screen.getByRole('button', { name: 'Добавить файл' }));
    await screen.findByRole('complementary');
    expect(screen.getByText(/Сканированные страницы без OCR не ищутся/)).toBeTruthy();
    expect((screen.getByLabelText('Текст', { exact: true }) as HTMLInputElement).value).toBe('separate thought');
  });
  it('aborts a new capture if the open note cannot flush its recovery draft', async () => {
    const { api, user } = await captured();
    const captureText = vi.fn(api.captureText.bind(api));
    api.captureText = captureText;
    await user.type(screen.getByLabelText('Текст', { exact: true }), 'another material');
    const editor = await screen.findByTestId('markdown-editor');
    await user.click(editor);
    await user.paste('unsaved note edit');
    await waitFor(() => expect(screen.getByText('Есть изменения', { exact: true })).toBeTruthy());
    api.saveEditorRecoveryDraft = async () => { throw { code: 'storage', message: 'disk unavailable' }; };

    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    await waitFor(() => expect(screen.getAllByRole('alert').some(alert => alert.textContent?.includes('Операция отменена'))).toBe(true));
    expect(captureText).not.toHaveBeenCalled();
    expect(screen.getByRole('complementary', { name: 'Материал' })).toBeTruthy();
    expect(api.items).toHaveLength(1);
    expect(api.items[0].body).toBe('offline needle');
  });
  it('keeps the editor locked while a card switch waits for recovery flush', async () => {
    const { api, user } = await captured();
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.type(screen.getByLabelText('Текст', { exact: true }), 'second material');
    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    await screen.findByRole('complementary', { name: 'Материал' });
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('button', { name: 'Входящие' }));
    const cards = await screen.findAllByRole('button', { name: /Ждёт подтверждения/ });
    expect(cards).toHaveLength(2);
    await user.click(cards[0]);
    await screen.findByRole('complementary', { name: 'Материал' });

    let finishRecovery!: () => void;
    api.saveEditorRecoveryDraft = request => new Promise(resolve => {
      finishRecovery = () => {
        const saved: EditorRecoveryDraftDto = { materialId: request.id, body: request.body, baseRevision: request.baseRevision, baseSourceToken: request.baseSourceToken, editSequence: request.editSequence, modifiedAt: '2026-10-10T00:00:01Z', draftToken: `${request.editSequence}`.padStart(64, '0') };
        api.recovery.set(request.id, saved);
        resolve(saved);
      };
    });
    const editor = screen.getByTestId('markdown-editor');
    await user.click(editor);
    await user.paste('pending recovery before switch');
    await waitFor(() => expect(screen.getByText('Есть изменения', { exact: true })).toBeTruthy());
    await user.click(cards[1]);
    await waitFor(() => expect(cards[1].hasAttribute('disabled')).toBe(true));
    expect(editor.getAttribute('contenteditable')).toBe('false');
    await act(async () => { finishRecovery(); });
    await waitFor(() => expect(screen.getByRole('complementary').getAttribute('data-material-id')).not.toBe(materialId));
  });
  it('does not let a close during mutation flush reopen the card afterward', async () => {
    const { api, user } = await captured();
    let finishRecovery!: () => void;
    api.saveEditorRecoveryDraft = request => new Promise(resolve => {
      finishRecovery = () => {
        const saved: EditorRecoveryDraftDto = { materialId: request.id, body: request.body, baseRevision: request.baseRevision, baseSourceToken: request.baseSourceToken, editSequence: request.editSequence, modifiedAt: '2026-10-10T00:00:01Z', draftToken: `${request.editSequence}`.padStart(64, '0') };
        api.recovery.set(request.id, saved);
        resolve(saved);
      };
    });
    const update = vi.spyOn(api, 'updateMaterial');
    await user.click(screen.getByTestId('markdown-editor'));
    await user.paste('pending recovery before mutation');
    await waitFor(() => expect(screen.getByText('Есть изменения', { exact: true })).toBeTruthy());
    await user.clear(screen.getByLabelText('Название материала'));
    await user.type(screen.getByLabelText('Название материала'), 'changed title');
    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));
    await waitFor(() => expect(finishRecovery).toBeDefined());
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    expect(screen.getByTestId('markdown-editor').getAttribute('contenteditable')).toBe('false');
    await act(async () => { finishRecovery(); });
    await waitFor(() => expect(screen.queryByRole('complementary', { name: 'Материал' })).toBeNull());
    expect(update).not.toHaveBeenCalled();
  });
  it('keeps an open note mounted when its latest recovery write is still in flight during capture', async () => {
    const { api, user } = await captured();
    const captureText = vi.fn(api.captureText.bind(api));
    api.captureText = captureText;
    await user.type(screen.getByLabelText('Текст', { exact: true }), 'another material');
    const editor = await screen.findByTestId('markdown-editor');
    await user.click(editor);
    await user.paste('unsaved note edit');
    await waitFor(() => expect(screen.getByText('Есть изменения', { exact: true })).toBeTruthy());
    let finishRecovery!: () => void;
    let heldFirstWrite = false;
    api.saveEditorRecoveryDraft = request => {
      const saved: EditorRecoveryDraftDto = { materialId: request.id, body: request.body, baseRevision: request.baseRevision, baseSourceToken: request.baseSourceToken, editSequence: request.editSequence, modifiedAt: '2026-10-10T00:00:01Z', draftToken: `${request.editSequence}`.padStart(64, '0') };
      if (!heldFirstWrite) {
        heldFirstWrite = true;
        return new Promise(resolve => {
          finishRecovery = () => { api.recovery.set(request.id, saved); resolve(saved); };
        });
      }
      api.recovery.set(request.id, saved);
      return Promise.resolve(saved);
    };

    await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
    await waitFor(() => expect(finishRecovery).toBeDefined());
    expect(editor.getAttribute('contenteditable')).toBe('false');
    await act(async () => { finishRecovery(); });
    await waitFor(() => expect(captureText).toHaveBeenCalledOnce());
    expect(api.recovery.get(materialId)?.body).toContain('unsaved note edit');
    expect(api.items).toHaveLength(2);
    expect(screen.getByRole('complementary', { name: 'Материал' })).toBeTruthy();
  });
  it('does not expose internal analysis details or future cloud controls', async () => {
    const { api } = await captured();
    expect(screen.queryByText(/rules: local|revision|UUID|90%/i)).toBeNull();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(api.items[0].policy).toEqual({ syncAllowed: false, cloudAiAllowed: false });
    expect(screen.getByText('Vemi анализирует материал локально. Вы сами решаете, что сохранить.')).toBeTruthy();
  });
  it('checks local storage and explains a successful backup', async () => {
    const api = new FakeApi(); const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Настройки' }));
    expect(screen.getByText('Vemi Desktop · Alpha · 0.1.0-1')).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Проверить хранилище' }));
    await screen.findByText('Хранилище в порядке');
    expect(screen.getByText(/Материалов: 2/)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Создать резервную копию' }));
    await screen.findByText(/создана и проверена/);
    expect(screen.queryByText(/index\.sqlite|Vemi backup .*\\/)).toBeNull();
  });
  it('preserves a draft on conflict, and requires an explicit discard', async () => {
    const { api, user } = await captured();
    api.updateMaterial = vi.fn().mockRejectedValue({ code: 'conflict', message: 'CASMismatch' });
    await user.clear(screen.getByLabelText('Название материала')); await user.type(screen.getByLabelText('Название материала'), 'Unsaved');
    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));
    expect((await screen.findByRole('alert')).textContent).not.toContain('CASMismatch');
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Unsaved');
    await user.click(screen.getByText('Другие действия'));
    await user.click(screen.getByRole('button', { name: 'Загрузить сохранённую версию' }));
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Unsaved');
    await user.click(screen.getByRole('button', { name: 'Заменить черновик' }));
    await waitFor(() => expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('offline needle'));
  });
  it('finds text with keyboard shortcut and meaningful empty results', async () => {
    const { user } = await captured();
    await user.keyboard('{Control>}k{/Control}');
    const search = screen.getByLabelText('Поиск по тексту, названию и тегам');
    await waitFor(() => expect(document.activeElement).toBe(search));
    await user.type(search, 'needle'); await screen.findByRole('button', { name: /Ждёт подтверждения/ });
    await user.clear(search); await user.type(search, 'absent'); await screen.findByText(/Совпадений нет/);
  });
  it('runs an explicitly submitted search immediately without repeating the pending debounce', async () => {
    const { api, user } = await captured();
    await user.click(screen.getByRole('button', { name: 'Поиск' }));
    const search = screen.getByLabelText('Поиск по тексту, названию и тегам');
    const request = vi.spyOn(api, 'searchMaterials');
    vi.useFakeTimers();
    try {
      fireEvent.change(search, { target: { value: 'needle' } });
      const submit = screen.getByRole('button', { name: 'Найти' });
      await act(async () => { fireEvent.click(submit); });
      expect(request.mock.calls).toEqual([[{ query: 'needle', limit: 100 }]]);
      expect(screen.getByRole('button', { name: /Ждёт подтверждения/ })).toBeTruthy();

      await act(async () => vi.advanceTimersByTimeAsync(201));
      expect(request).toHaveBeenCalledTimes(1);

      // Submitting again after the debounce is an explicit freshness check.
      await act(async () => { fireEvent.click(submit); });
      expect(request).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
  it('cleans up subscriptions', async () => {
    const { api, unmount } = await captured(); unmount(); expect(api.removed).toHaveBeenCalled();
  });
});
