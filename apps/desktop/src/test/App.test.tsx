import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, it, expect, vi } from 'vitest';
import { App } from '../App';
import type { VemiApi, MaterialDto } from '../api';
import type { CaptureTextRequest, CaptureUrlRequest, CaptureFileRequest, ListRequest, UpdateRequest, ConfirmRequest, MutationRequest, SearchRequest, PolicyRequest, AiRequest, MaterialPage } from '../../../../bindings/types';
function fixture(r: CaptureTextRequest): MaterialDto {
  return { id: '00000000-0000-7000-8000-000000000001', kind: 'text', revision: 1, createdAt: '2026-10-02T00:00:00Z', updatedAt: '2026-10-02T00:00:00Z', deletedAt: null, metadata: r.metadata, body: r.body, pdfTextStatus: 'not_applicable', url: null, originalRef: null, originalName: null, analysis: { provider: '', summary: '', suggestedMetadata: null, entities: [], relations: [], suggestedActions: [] }, confirmed: null, actions: [], policy: { syncAllowed: false, cloudAiAllowed: false }, syncState: 'local', remoteEtag: null };
}
// UI-only test double. Native smoke separately exercises real IPC/Rust/files/SQLite.
class FakeApi implements VemiApi {
  async storage(command: 'check' | 'backup') { return command === 'check'
    ? { healthy: true, materials: 2, findings: [], backupName: null, files: null }
    : { healthy: true, materials: 0, findings: [], backupName: 'Vemi backup test', files: 3 }; }
  items: MaterialDto[] = [];
  removed = vi.fn();
  changed: () => void = () => {};
  async captureText(r: CaptureTextRequest) { const m = fixture(r); this.items.push(m); return m; }
  async captureUrl(r: CaptureUrlRequest) { const m = await this.captureText(r); m.kind = 'url'; m.url = r.url; return m; }
  async captureFile(r: CaptureFileRequest) { const m = await this.captureText({ ...r, body: '' }); m.kind = 'pdf'; m.pdfTextStatus = 'no_text'; m.originalRef = 'originals/id/source.pdf'; m.originalName = 'fixture.pdf'; return m; }
  async getMaterial(id: string) { return this.items.find(m => m.id === id)!; }
  async listMaterials(r: ListRequest): Promise<MaterialPage> { return { items: this.items.filter(m => !m.deletedAt && (!r.memoryOnly || m.confirmed) && (!r.inboxOnly || !m.confirmed)), nextOffset: null }; }
  async updateMaterial(r: UpdateRequest) { const m = await this.getMaterial(r.id); m.metadata = r.metadata; m.revision++; return { ...m }; }
  async deleteMaterial(r: MutationRequest) { const m = await this.getMaterial(r.id); m.deletedAt = '2026-10-02T00:00:01Z'; return { ...m }; }
  async confirmMaterial(r: ConfirmRequest) { const m = await this.getMaterial(r.id); m.metadata = r.metadata; m.confirmed = { text: r.text, metadata: r.metadata, confirmedAt: '2026-10-02T00:00:01Z' }; m.revision++; return { ...m }; }
  async reanalyzeMaterial(r: MutationRequest) { const m = await this.getMaterial(r.id); m.analysis.provider = 'noop: no model'; m.revision++; return { ...m }; }
  async searchMaterials(r: SearchRequest) { return { items: this.items.filter(m => !m.deletedAt && m.body.includes(r.query)), nextOffset: null }; }
  async getStoragePolicy(id: string) { const m = await this.getMaterial(id); return { id, revision: m.revision, policy: m.policy }; }
  async setStoragePolicy(r: PolicyRequest) { const m = await this.getMaterial(r.id); m.policy = r.policy; m.revision++; return { ...m }; }
  async requestAiProcessing(r: AiRequest) { return this.reanalyzeMaterial(r); }
  async inspectOriginal() { return { name: 'fixture.txt', sizeBytes: 16, preview: 'original fixture' }; }
  async status() { return { contractVersion: 1, offline: true, syncSupported: false, cloudAiSupported: false, localAiProvider: 'noop: no model' }; }
  async subscribe(changed: () => void) { this.changed = changed; return [this.removed]; }
}
async function captured() {
  const api = new FakeApi(); const user = userEvent.setup(); const rendered = render(<App api={api} />);
  await user.type(screen.getByLabelText('Текст', { exact: true }), 'offline needle');
  await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
  await screen.findByRole('complementary', { name: 'Материал' });
  return { api, user, ...rendered };
}
describe('Alpha local desktop UI', () => {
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
  it('does not expose mock analysis or future cloud controls', async () => {
    const { api } = await captured();
    expect(screen.queryByText(/Noop|revision|UUID/)).toBeNull();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(api.items[0].policy).toEqual({ syncAllowed: false, cloudAiAllowed: false });
    expect(screen.getByText(/AI пока не подключён/)).toBeTruthy();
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
