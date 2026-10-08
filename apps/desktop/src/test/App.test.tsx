import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, it, expect, vi } from 'vitest';
import { App } from '../App';
import type { VemiApi, MaterialDto } from '../api';
import type { ActionDto, CaptureTextRequest, CaptureUrlRequest, CaptureFileRequest, ListRequest, UpdateRequest, ConfirmRequest, MutationRequest, SearchRequest, PolicyRequest, AiRequest, MaterialPage, TaskItemDto, TaskMutationRequest, CreateTaskRequest } from '../../../../bindings/types';
const materialId = '00000000-0000-7000-8000-000000000001';
function action(overrides: Partial<ActionDto> = {}): ActionDto {
  return { id: 'action-1', materialId, kind: 'task', status: 'open', title: 'Скинь отчёт', due: '2026-10-09', start: null, end: null,
    confidence: 90, evidence: 'скинь отчёт до пятницы', ...overrides };
}
function fixture(r: CaptureTextRequest): MaterialDto {
  return { id: materialId, kind: 'text', revision: 1, createdAt: '2026-10-02T00:00:00Z', updatedAt: '2026-10-02T00:00:00Z', deletedAt: null, metadata: r.metadata, body: r.body, pdfTextStatus: 'not_applicable', url: null, originalRef: null, originalName: null, analysis: { provider: 'rules: local (no model)', summary: '', suggestedMetadata: null, entities: [], relations: [], suggestedActions: [] }, confirmed: null, actions: [], policy: { syncAllowed: false, cloudAiAllowed: false }, syncState: 'local', remoteEtag: null };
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
  changed: () => void = () => {};
  async captureText(r: CaptureTextRequest) { const m = fixture(r); m.analysis.suggestedActions = [...this.suggestions]; m.actions = [...this.initialActions]; this.items.push(m); return m; }
  async captureUrl(r: CaptureUrlRequest) { const m = await this.captureText(r); m.kind = 'url'; m.url = r.url; return m; }
  async captureFile(r: CaptureFileRequest) { const m = await this.captureText({ ...r, body: '' }); m.kind = 'pdf'; m.pdfTextStatus = 'no_text'; m.originalRef = 'originals/id/source.pdf'; m.originalName = 'fixture.pdf'; return m; }
  async getMaterial(id: string) { return this.items.find(m => m.id === id)!; }
  async listMaterials(r: ListRequest): Promise<MaterialPage> { return { items: this.items.filter(m => !m.deletedAt && (!r.memoryOnly || m.confirmed) && (!r.inboxOnly || !m.confirmed)), nextOffset: null }; }
  async updateMaterial(r: UpdateRequest) { const m = await this.getMaterial(r.id); m.metadata = r.metadata; m.revision++; return { ...m }; }
  async deleteMaterial(r: MutationRequest) { const m = await this.getMaterial(r.id); m.deletedAt = '2026-10-02T00:00:01Z'; return { ...m }; }
  async confirmMaterial(r: ConfirmRequest) { const m = await this.getMaterial(r.id); this.confirmRequests.push(structuredClone(r)); m.metadata = r.metadata; m.confirmed = { text: r.text, metadata: r.metadata, confirmedAt: '2026-10-02T00:00:01Z' }; m.actions = r.actions.map((a, index) => ({ id: a.id ?? `confirmed-${index + 1}`, materialId: m.id, kind: a.kind, status: m.actions.find(previous => previous.id === a.id)?.status ?? 'open', title: a.title, due: a.due ?? null, start: a.start ?? null, end: a.end ?? null, confidence: a.confidence ?? 0, evidence: a.evidence ?? '' })); m.revision++; return { ...m }; }
  async reanalyzeMaterial(r: MutationRequest) { const m = await this.getMaterial(r.id); m.analysis.provider = 'noop: no model'; m.revision++; return { ...m }; }
  async searchMaterials(r: SearchRequest) { return { items: this.items.filter(m => !m.deletedAt && m.body.includes(r.query)), nextOffset: null }; }
  async listTasks(): Promise<TaskItemDto[]> { return this.items.filter(m => !m.deletedAt && m.confirmed).flatMap(m => m.actions.filter(a => a.kind === 'task').map(action => ({ action, source: { materialId: m.id, title: m.metadata.title, project: m.metadata.project, tags: m.metadata.tags, revision: m.revision } }))); }
  async mutateTask(r: TaskMutationRequest) { const m = await this.getMaterial(r.materialId); if (m.revision !== r.expectedRevision) throw { code: 'conflict', message: 'stale' }; const action = m.actions.find(a => a.id === r.actionId)!; if (r.status) action.status = r.status; if (r.due !== undefined && r.due !== null) action.due = r.due || null; m.revision++; return { ...m }; }
  async createTask(r: CreateTaskRequest) { const m = fixture({ metadata: { title: r.title, category: '', project: '', tags: [] }, body: r.title }); m.confirmed = { text: r.title, metadata: m.metadata, confirmedAt: m.createdAt }; m.actions = [action({ id: `manual-${this.items.length}`, materialId: m.id, title: r.title, due: r.due ?? null })]; this.items.push(m); return { ...m }; }
  async getStoragePolicy(id: string) { const m = await this.getMaterial(id); return { id, revision: m.revision, policy: m.policy }; }
  async setStoragePolicy(r: PolicyRequest) { const m = await this.getMaterial(r.id); m.policy = r.policy; m.revision++; return { ...m }; }
  async requestAiProcessing(r: AiRequest) { return this.reanalyzeMaterial(r); }
  async inspectOriginal() { return { name: 'fixture.txt', sizeBytes: 16, preview: 'original fixture' }; }
  async status() { return { contractVersion: 2, offline: true, syncSupported: false, cloudAiSupported: false, localAiProvider: 'noop: no model' }; }
  async subscribe(changed: () => void) { this.changed = changed; return [this.removed]; }
}
async function captured(suggestions: ActionDto[] = [], actions: ActionDto[] = []) {
  const api = new FakeApi(suggestions, actions); const user = userEvent.setup(); const rendered = render(<App api={api} />);
  await user.type(screen.getByLabelText('Текст', { exact: true }), 'offline needle');
  await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
  await screen.findByRole('complementary', { name: 'Материал' });
  return { api, user, ...rendered };
}
describe('Alpha local desktop UI', () => {
  it('shows overdue, today, upcoming, undated, and completed tasks from confirmed source materials', async () => {
    const api = new FakeApi(); const user = userEvent.setup();
    const day = (offset: number) => { const d = new Date(); d.setHours(12, 0, 0, 0); d.setDate(d.getDate() + offset); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; };
    const fixtures: Array<[string, string | null, 'open' | 'done']> = [
      ['Overdue', day(-1), 'open'], ['Today task', day(0), 'open'], ['Upcoming', day(1), 'open'],
      ['No date', null, 'open'], ['Completed', day(1), 'done'],
    ];
    for (const [index, [title, due, status]] of fixtures.entries()) {
      const m = fixture({ metadata: { title: `Source ${index}`, category: '', project: 'Work', tags: ['alpha'] }, body: title });
      m.id = `00000000-0000-7000-8000-${String(index + 2).padStart(12, '0')}`;
      m.confirmed = { text: title, metadata: m.metadata, confirmedAt: m.createdAt };
      m.actions = [action({ id: `task-${index}`, materialId: m.id, title, due, status }),
        ...(index === 0 ? [action({ id: 'hidden-event', materialId: m.id, kind: 'event', title: 'Hidden event' }),
          action({ id: 'hidden-note', materialId: m.id, kind: 'note', title: 'Hidden note' })] : [])]; api.items.push(m);
    }
    render(<App api={api} />); await user.click(screen.getByRole('button', { name: 'Задачи' }));
    expect(await screen.findByRole('heading', { name: 'Просрочено' })).toBeTruthy();
    expect(screen.getByText('Overdue')).toBeTruthy(); expect(screen.getByText('Today task')).toBeTruthy();
    expect(screen.getByText('Upcoming')).toBeTruthy(); expect(screen.getByText('No date')).toBeTruthy();
    expect(screen.getByText('Completed')).toBeTruthy(); expect(screen.getAllByRole('button', { name: /^Source/ })).toHaveLength(5);
    expect(screen.getAllByText(/Work · #alpha/)).toHaveLength(5);
    expect(screen.queryByText('Hidden event')).toBeNull(); expect(screen.queryByText('Hidden note')).toBeNull();
  });
  it('persists complete and reopen through the task mutation API', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source', category: '', project: '', tags: [] }, body: 'Finish report' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt }; m.actions = [action({ id: 'persisted', materialId: m.id, title: 'Finish report', due: null })]; api.items.push(m);
    const user = userEvent.setup(); render(<App api={api} />); await user.click(screen.getByRole('button', { name: 'Задачи' }));
    const checkbox = await screen.findByRole('checkbox', { name: 'Выполнить задачу' }); await user.click(checkbox);
    await screen.findByRole('checkbox', { name: 'Вернуть задачу' }); expect(m.actions[0].status).toBe('done');
    await user.click(screen.getByRole('checkbox', { name: 'Вернуть задачу' }));
    await screen.findByRole('checkbox', { name: 'Выполнить задачу' }); expect(m.actions[0].status).toBe('open');
  });
  it('reschedules, clears due, and opens the source Material', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source title', category: '', project: '', tags: [] }, body: 'Write draft' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt }; m.actions = [action({ id: 'resched', materialId: m.id, title: 'Write draft', due: null })]; api.items.push(m);
    const user = userEvent.setup(); render(<App api={api} />); await user.click(screen.getByRole('button', { name: 'Задачи' }));
    const card = await screen.findByText('Write draft').then(node => node.closest('article')!);
    await user.click(within(card).getByRole('button', { name: 'Завтра' }));
    await waitFor(() => expect(m.actions[0].due).toMatch(/^\d{4}-\d{2}-\d{2}$/));
    await user.click(await screen.findByRole('button', { name: 'Без даты' })); await waitFor(() => expect(m.actions[0].due).toBeNull());
    await user.click(await screen.findByRole('button', { name: 'Source title' }));
    expect(await screen.findByRole('complementary', { name: 'Материал' })).toBeTruthy();
  });
  it('creates a source Material and confirmed task from the Tasks screen', async () => {
    const api = new FakeApi(); const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Задачи' })); await screen.findByText('Задач пока нет');
    await user.type(screen.getByLabelText('Название задачи'), 'Manual task');
    await user.click(screen.getByRole('button', { name: 'Создать задачу' }));
    expect(await screen.findAllByText('Manual task')).toHaveLength(2);
    expect(api.items).toHaveLength(1); expect(api.items[0].confirmed).not.toBeNull();
    expect(api.items[0].actions).toHaveLength(1); expect(api.items[0].actions[0].kind).toBe('task');
    expect(api.confirmRequests).toHaveLength(0);
  });
  it('filters tasks by title only', async () => {
    const api = new FakeApi();
    for (const [index, title] of ['Alpha task', 'Beta task'].entries()) {
      const m = fixture({ metadata: { title: `${title} source`, category: '', project: '', tags: [] }, body: title });
      m.id = `00000000-0000-7000-8000-${String(index + 2).padStart(12, '0')}`;
      m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
      m.actions = [action({ id: title, materialId: m.id, title, due: null })]; api.items.push(m);
    }
    const user = userEvent.setup(); render(<App api={api} />); await user.click(screen.getByRole('button', { name: 'Задачи' }));
    expect(await screen.findByText('Alpha task')).toBeTruthy(); await user.type(screen.getByRole('textbox', { name: 'Поиск задач' }), 'Beta');
    expect(screen.getByText('Beta task')).toBeTruthy(); expect(screen.queryByText('Alpha task')).toBeNull();
  });
  it('shows a confirmed suggested task in Workspace without creating another source', async () => {
    const { api, user } = await captured([action({ title: 'Suggested task' })]);
    await user.click(screen.getByRole('button', { name: 'Подтвердить в памяти' }));
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    expect(await screen.findByText('Suggested task')).toBeTruthy(); expect(api.items).toHaveLength(1);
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
  it('cleans up subscriptions', async () => {
    const { api, unmount } = await captured(); unmount(); expect(api.removed).toHaveBeenCalled();
  });
});
