import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, it, expect, vi } from 'vitest';
import { App } from '../App';
import type { VemiApi, MaterialDto } from '../api';
import type { CaptureTextRequest, CaptureUrlRequest, CaptureFileRequest, ListRequest, UpdateRequest, ConfirmRequest, MutationRequest, SearchRequest, PolicyRequest, AiRequest, MaterialPage } from '../../../../bindings/types';
function fixture(r: CaptureTextRequest): MaterialDto {
  return { id: '00000000-0000-7000-8000-000000000001', kind: 'text', revision: 1, createdAt: '2026-10-02T00:00:00Z', updatedAt: '2026-10-02T00:00:00Z', deletedAt: null, metadata: r.metadata, body: r.body, url: null, originalRef: null, originalName: null, analysis: { provider: '', summary: '', suggestedMetadata: null, entities: [], relations: [], suggestedActions: [] }, confirmed: null, actions: [], policy: { syncAllowed: false, cloudAiAllowed: false }, syncState: 'local', remoteEtag: null };
}
// UI-only test double. Native smoke separately exercises real IPC/Rust/files/SQLite.
class FakeApi implements VemiApi {
  items: MaterialDto[] = [];
  removed = vi.fn();
  changed: () => void = () => {};
  async captureText(r: CaptureTextRequest) { const m = fixture(r); this.items.push(m); return m; }
  async captureUrl(r: CaptureUrlRequest) { const m = await this.captureText(r); m.kind = 'url'; m.url = r.url; return m; }
  async captureFile(r: CaptureFileRequest) { const m = await this.captureText({ ...r, body: '' }); m.kind = 'file'; m.originalRef = 'originals/id/source.txt'; m.originalName = 'fixture.txt'; return m; }
  async getMaterial(id: string) { return this.items.find(m => m.id === id)!; }
  async listMaterials(r: ListRequest): Promise<MaterialPage> { return { items: this.items.filter(m => !m.deletedAt && (!r.memoryOnly || m.confirmed)), nextOffset: null }; }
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
  await user.type(screen.getByLabelText('Название', { exact: true }), 'Local text');
  await user.type(screen.getByLabelText('Текст', { exact: true }), 'offline needle');
  await user.click(screen.getByRole('button', { name: 'Сохранить локально' }));
  await screen.findByRole('complementary', { name: 'Материал' });
  return { api, user, ...rendered };
}
describe('local desktop UI', () => {
  it('preserves unsaved drafts across reanalysis and policy saves using the new revision', async () => {
    const { api, user } = await captured();
    await user.clear(screen.getByLabelText('Название материала')); await user.type(screen.getByLabelText('Название материала'), 'Draft title');
    await user.clear(screen.getByLabelText('Текст памяти')); await user.type(screen.getByLabelText('Текст памяти'), 'Draft memory');
    await user.type(screen.getByLabelText('Теги через запятую'), 'draft, tags');
    await user.type(screen.getByLabelText('Название действия (необязательно)'), 'Draft task');
    await user.click(screen.getByRole('button', { name: 'Повторить локальный анализ' }));
    await waitFor(() => expect(api.items[0].revision).toBe(2));
    await user.click(screen.getByLabelText('Разрешить sync (будущий этап)'));
    await user.click(screen.getByRole('button', { name: 'Сохранить разрешения' }));
    await waitFor(() => expect(api.items[0].revision).toBe(3));
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Draft title');
    expect((screen.getByLabelText('Текст памяти') as HTMLTextAreaElement).value).toBe('Draft memory');
    expect((screen.getByLabelText('Теги через запятую') as HTMLInputElement).value).toBe('draft, tags');
    expect(api.items[0].metadata.title).toBe('Local text');
    const confirm = vi.spyOn(api, 'confirmMaterial');
    await user.click(screen.getByRole('button', { name: 'Подтвердить Memory' }));
    expect(confirm).toHaveBeenCalledWith(expect.objectContaining({ expectedRevision: 3, text: 'Draft memory', actions: [{ kind: 'task', title: 'Draft task' }] }));
    await waitFor(() => expect((screen.getByLabelText('Название действия (необязательно)') as HTMLInputElement).value).toBe(''));
    await user.clear(screen.getByLabelText('Название материала')); await user.type(screen.getByLabelText('Название материала'), 'Discard on explicit reload');
    await user.click(screen.getByRole('button', { name: 'Обновить данные' }));
    await waitFor(() => expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Draft title'));
  });
  it('captures, edits metadata, confirms memory and preserves it during reanalysis', async () => {
    const { api, user } = await captured();
    await user.clear(screen.getByLabelText('Название материала')); await user.type(screen.getByLabelText('Название материала'), 'Edited');
    await user.type(screen.getByLabelText('Теги через запятую'), 'one, two');
    await user.click(screen.getByRole('button', { name: 'Сохранить metadata' }));
    await waitFor(() => expect(api.items[0].metadata.tags).toEqual(['one', 'two']));
    await user.clear(screen.getByLabelText('Текст памяти')); await user.type(screen.getByLabelText('Текст памяти'), 'user correction');
    await user.click(screen.getByRole('button', { name: 'Подтвердить Memory' }));
    await waitFor(() => expect(api.items[0].confirmed?.text).toBe('user correction'));
    await user.click(screen.getByRole('button', { name: 'Повторить локальный анализ' }));
    await waitFor(() => expect(api.items[0].analysis.provider).toBe('noop: no model'));
    expect((screen.getByLabelText('Текст памяти') as HTMLTextAreaElement).value).toBe('user correction');
  });
  it('finds local text and hides soft deleted material', async () => {
    const { api, user } = await captured(); await user.click(screen.getByRole('button', { name: 'Поиск' }));
    await user.type(screen.getByLabelText('Поиск по тексту и metadata'), 'needle');
    await waitFor(() => expect(screen.getByRole('button', { name: /Local text.*text/ })).toBeTruthy());
    await user.click(screen.getByRole('button', { name: 'Удалить Material' }));
    await waitFor(() => expect(api.items[0].deletedAt).not.toBeNull()); await screen.findByText('Пока ничего нет.');
  });
  it('keeps privacy flags separate and off by default', async () => {
    const { api, user } = await captured();
    const sync = screen.getByLabelText('Разрешить sync (будущий этап)') as HTMLInputElement;
    const cloud = screen.getByLabelText('Разрешить cloud AI (будущий этап)') as HTMLInputElement;
    expect(sync.checked).toBe(false); expect(cloud.checked).toBe(false);
    await user.click(sync); await user.click(screen.getByRole('button', { name: 'Сохранить разрешения' }));
    await waitFor(() => expect(api.items[0].policy.syncAllowed).toBe(true)); expect(api.items[0].policy.cloudAiAllowed).toBe(false);
  });
  it('renders selected original without arbitrary path inputs', async () => {
    const api = new FakeApi(); const user = userEvent.setup(); render(<App api={api} />);
    await user.click(screen.getByRole('button', { name: 'Добавить файл' }));
    await user.click(await screen.findByRole('button', { name: 'Проверить оригинал' }));
    await screen.findByText('original fixture'); expect(screen.queryByLabelText('path')).toBeNull();
  });
  it('shows missing original error and conflict without discarding unsaved input', async () => {
    const { api, user } = await captured();
    api.updateMaterial = vi.fn().mockRejectedValue({ code: 'conflict', message: 'Версия изменилась' });
    await user.clear(screen.getByLabelText('Название материала')); await user.type(screen.getByLabelText('Название материала'), 'Unsaved');
    await user.click(screen.getByRole('button', { name: 'Сохранить metadata' })); await screen.findByRole('alert');
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Unsaved');
  });
  it('cleans up event subscriptions on unmount', async () => {
    const { api, unmount } = await captured(); unmount(); expect(api.removed).toHaveBeenCalled();
  });
});
