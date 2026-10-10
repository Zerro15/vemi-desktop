import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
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
  changed: () => void = () => {};
  async captureText(r: CaptureTextRequest) { const id = this.items.length === 0 ? materialId : materialId.replace(/1$/, String(this.items.length + 1)); const m = fixture(r, id); m.analysis.suggestedActions = this.suggestions.map(a => ({ ...a, materialId: id })); m.actions = this.initialActions.map(a => ({ ...a, materialId: id })); this.items.push(m); return m; }
  async captureUrl(r: CaptureUrlRequest) { const m = await this.captureText(r); m.kind = 'url'; m.url = r.url; return m; }
  async captureFile(r: CaptureFileRequest) { const m = await this.captureText({ ...r, body: '' }); m.kind = 'pdf'; m.pdfTextStatus = 'no_text'; m.originalRef = 'originals/id/source.pdf'; m.originalName = 'fixture.pdf'; return m; }
  async getMaterial(id: string) { return this.items.find(m => m.id === id)!; }
  async listMaterials(r: ListRequest): Promise<MaterialPage> { return { items: this.items.filter(m => !m.deletedAt && (!r.memoryOnly || m.confirmed) && (!r.inboxOnly || !m.confirmed)), nextOffset: null }; }
  async updateMaterial(r: UpdateRequest) { const m = await this.getMaterial(r.id); m.metadata = r.metadata; m.revision++; return { ...m }; }
  async deleteMaterial(r: MutationRequest) { const m = await this.getMaterial(r.id); m.deletedAt = '2026-10-02T00:00:01Z'; return { ...m }; }
  async confirmMaterial(r: ConfirmRequest) {
    const m = await this.getMaterial(r.id); this.confirmRequests.push(structuredClone(r));
    m.metadata = r.metadata; m.confirmed = { text: r.text, metadata: r.metadata, confirmedAt: '2026-10-02T00:00:01Z' };
    const previous = m.actions; const retained = new Set<string>();
    m.actions = r.actions.map((a, index) => {
      const match = previous.find(old => !retained.has(old.id) && old.kind === a.kind && (a.id
        ? old.id === a.id
        : old.title === a.title && old.due === (a.due ?? null) && old.start === (a.start ?? null) && old.end === (a.end ?? null)));
      if (match) retained.add(match.id);
      return { id: match?.id ?? `confirmed-${index + 1}`, materialId: m.id, kind: a.kind,
        status: match?.status ?? 'open', title: a.title, due: a.due ?? null, start: a.start ?? null,
        end: a.end ?? null, confidence: a.confidence ?? 0, evidence: a.evidence ?? '' };
    });
    m.revision++; return { ...m };
  }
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
function existingActions(count: number) {
  return Array.from({ length: count }, (_, index) => action({
    id: `existing-${index + 1}`, title: `Существующее действие ${index + 1}`, due: null,
    confidence: index % 100, evidence: `evidence-${index + 1}`,
  }));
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
  it('refreshes task source metadata and revision after editing its Material', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Old source', category: '', project: 'Old project', tags: ['old'] }, body: 'Edit task' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
    m.actions = [action({ id: 'source-edit', materialId: m.id, title: 'Edit task', due: null })]; api.items.push(m);
    const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    await user.click(await screen.findByRole('button', { name: 'Old source' }));
    await user.clear(screen.getByLabelText('Название материала')); await user.type(screen.getByLabelText('Название материала'), 'New source');
    await user.clear(screen.getByLabelText('Проект')); await user.type(screen.getByLabelText('Проект'), 'New project');
    await user.clear(screen.getByLabelText('Теги через запятую')); await user.type(screen.getByLabelText('Теги через запятую'), 'new');
    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));
    expect(await screen.findByRole('button', { name: 'New source' })).toBeTruthy();
    expect(screen.getByText(/New project · #new/)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('checkbox', { name: 'Выполнить задачу' }));
    await screen.findByRole('checkbox', { name: 'Вернуть задачу' });
    expect(m.revision).toBe(3); expect(screen.queryByText('stale')).toBeNull();
  });
  it('keeps task controls disabled until the post-mutation reload supplies a fresh revision', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source', category: '', project: '', tags: [] }, body: 'Two changes' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
    m.actions = [action({ id: 'two-changes', materialId: m.id, title: 'Two changes', due: null })]; api.items.push(m);
    const list = api.listTasks.bind(api); let delay = false; let release: (() => void) | undefined;
    const listSpy = vi.spyOn(api, 'listTasks').mockImplementation(async () => {
      if (delay) await new Promise<void>(resolve => { release = resolve; });
      return list();
    });
    const mutateSpy = vi.spyOn(api, 'mutateTask');
    const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    const card = (await screen.findByText('Two changes')).closest('article')!;
    delay = true; await user.click(within(card).getByRole('button', { name: 'Завтра' }));
    await waitFor(() => expect(listSpy).toHaveBeenCalledTimes(2));
    const todayButton = within(card).getByRole('button', { name: 'Сегодня' }) as HTMLButtonElement;
    expect(todayButton.disabled).toBe(true);
    fireEvent.click(todayButton); expect(mutateSpy).toHaveBeenCalledTimes(1);
    delay = false; release?.();
    await waitFor(() => expect((screen.getByRole('button', { name: 'Сегодня' }) as HTMLButtonElement).disabled).toBe(false));
    await user.click(screen.getByRole('button', { name: 'Сегодня' }));
    await waitFor(() => expect(mutateSpy).toHaveBeenCalledTimes(2));
    expect(screen.queryByText('stale')).toBeNull();
  });
  it('keeps task mutations locked while its source Detail is open', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source', category: '', project: '', tags: [] }, body: 'Open source' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
    m.actions = [action({ id: 'open-source-task', materialId: m.id, title: 'Task', due: null })]; api.items.push(m);
    const mutateSpy = vi.spyOn(api, 'mutateTask');
    const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    await user.click(await screen.findByRole('button', { name: 'Source' }));
    expect(screen.getByRole('complementary', { name: 'Материал' })).toBeTruthy();
    const checkbox = screen.getByRole('checkbox', { name: 'Выполнить задачу' }) as HTMLInputElement;
    expect(checkbox.disabled).toBe(true);
    fireEvent.click(checkbox); expect(mutateSpy).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Закрыть карточку' }));
    await user.click(screen.getByRole('checkbox', { name: 'Выполнить задачу' }));
    await screen.findByRole('checkbox', { name: 'Вернуть задачу' });
    expect(mutateSpy).toHaveBeenCalledTimes(1);
  });
  it('locks task mutations while the source Material is still opening', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source', category: '', project: '', tags: [] }, body: 'Opening source' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
    m.actions = [action({ id: 'opening-task', materialId: m.id, title: 'Task', due: null })]; api.items.push(m);
    const get = api.getMaterial.bind(api); let release: (() => void) | undefined;
    vi.spyOn(api, 'getMaterial').mockImplementation(async id => {
      await new Promise<void>(resolve => { release = resolve; }); return get(id);
    });
    const mutateSpy = vi.spyOn(api, 'mutateTask');
    const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    await user.click(await screen.findByRole('button', { name: 'Source' }));
    const checkbox = screen.getByRole('checkbox', { name: 'Выполнить задачу' }) as HTMLInputElement;
    expect(checkbox.disabled).toBe(true);
    fireEvent.click(checkbox); expect(mutateSpy).not.toHaveBeenCalled();
    release?.();
    await screen.findByRole('complementary', { name: 'Материал' });
    expect(m.revision).toBe(1);
    expect((screen.getByRole('checkbox', { name: 'Выполнить задачу' }) as HTMLInputElement).disabled).toBe(true);
  });
  it('locks sibling cards sharing a Material before the first mutation returns', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source', category: '', project: '', tags: [] }, body: 'Shared source' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
    m.actions = [action({ id: 'first', materialId: m.id, title: 'First task', due: null }),
      action({ id: 'second', materialId: m.id, title: 'Second task', due: null })]; api.items.push(m);
    const mutate = api.mutateTask.bind(api); let release: (() => void) | undefined;
    const mutateSpy = vi.spyOn(api, 'mutateTask').mockImplementation(async request => {
      if (request.actionId === 'first') await new Promise<void>(resolve => { release = resolve; });
      return mutate(request);
    });
    const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    const first = (await screen.findByText('First task')).closest('article')!;
    const second = screen.getByText('Second task').closest('article')!;
    await user.click(within(first).getByRole('checkbox', { name: 'Выполнить задачу' }));
    expect((within(second).getByRole('checkbox', { name: 'Выполнить задачу' }) as HTMLInputElement).disabled).toBe(true);
    fireEvent.click(within(second).getByRole('checkbox', { name: 'Выполнить задачу' }));
    expect(mutateSpy).toHaveBeenCalledTimes(1);
    release?.();
    await waitFor(() => expect((within(second).getByRole('checkbox', { name: 'Выполнить задачу' }) as HTMLInputElement).disabled).toBe(false));
    await user.click(within(second).getByRole('checkbox', { name: 'Выполнить задачу' }));
    await waitFor(() => expect(mutateSpy).toHaveBeenCalledTimes(2));
    expect(screen.queryByText('stale')).toBeNull();
  });
  it('keeps Tasks mounted during a pending mutation and reload', async () => {
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source', category: '', project: '', tags: [] }, body: 'Navigate' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
    m.actions = [action({ id: 'navigate-task', materialId: m.id, title: 'Task', due: null })]; api.items.push(m);
    const mutate = api.mutateTask.bind(api); let release: (() => void) | undefined;
    vi.spyOn(api, 'mutateTask').mockImplementation(async request => {
      await new Promise<void>(resolve => { release = resolve; }); return mutate(request);
    });
    const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    await user.click(await screen.findByRole('checkbox', { name: 'Выполнить задачу' }));
    expect((screen.getByRole('button', { name: 'Поиск' }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.keyDown(window, { key: 'k', code: 'KeyK', ctrlKey: true });
    expect(screen.getByRole('heading', { name: 'Задачи', level: 1 })).toBeTruthy();
    release?.();
    await screen.findByRole('checkbox', { name: 'Вернуть задачу' });
    await waitFor(() => expect((screen.getByRole('button', { name: 'Поиск' }) as HTMLButtonElement).disabled).toBe(false));
    await user.click(screen.getByRole('button', { name: 'Поиск' }));
    await user.click(screen.getByRole('button', { name: 'Задачи' }));
    await screen.findByRole('checkbox', { name: 'Вернуть задачу' });
    expect(screen.queryByText('stale')).toBeNull();
  });
  it('regroups tasks at local midnight and after waking on a later day', async () => {
    vi.useFakeTimers(); vi.setSystemTime(new Date(2026, 9, 8, 23, 59, 58));
    const api = new FakeApi(); const m = fixture({ metadata: { title: 'Source', category: '', project: '', tags: [] }, body: 'Dates' });
    m.confirmed = { text: m.body, metadata: m.metadata, confirmedAt: m.createdAt };
    m.actions = [action({ id: 'due-now', title: 'Due now', due: '2026-10-08' }),
      action({ id: 'due-later', title: 'Due later', due: '2026-10-10' })]; api.items.push(m);
    const rendered = render(<App api={api} />);
    try {
      await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Задачи' })); await Promise.resolve(); });
      expect(within(screen.getByRole('heading', { name: 'Сегодня' }).closest('section')!).getByText('Due now')).toBeTruthy();
      await act(async () => { await vi.advanceTimersByTimeAsync(2500); });
      expect(within(screen.getByRole('heading', { name: 'Просрочено' }).closest('section')!).getByText('Due now')).toBeTruthy();
      expect(within(screen.getByRole('heading', { name: 'Предстоящие' }).closest('section')!).getByText('Due later')).toBeTruthy();
      vi.setSystemTime(new Date(2026, 9, 11, 9));
      await act(async () => { window.dispatchEvent(new Event('focus')); });
      expect(within(screen.getByRole('heading', { name: 'Просрочено' }).closest('section')!).getByText('Due later')).toBeTruthy();
      expect(screen.queryByRole('heading', { name: 'Предстоящие' })).toBeNull();
    } finally { rendered.unmount(); vi.useRealTimers(); }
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
