import { describe, it, expect, vi } from 'vitest';
import { TauriApi, localError } from '../api';
import type { CommandResponse } from '../../../../bindings/types';
import { openUrl } from '@tauri-apps/plugin-opener';
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn().mockResolvedValue(undefined) }));
describe('Tauri transport', () => {
  it('uses generated request envelope and validates response kind', async () => {
    const transport = vi.fn(async (): Promise<CommandResponse> => ({ type: 'status', data: { contractVersion: 1, offline: true, syncSupported: false, cloudAiSupported: false, localAiProvider: 'noop: no model' } }));
    const api = new TauriApi(transport); expect((await api.status()).offline).toBe(true);
    expect(transport).toHaveBeenCalledWith('vemi_command', { request: { command: 'status' } });
    await expect(api.getMaterial('uuid')).rejects.toMatchObject({ code: 'invalid' });
  });
  it('routes storage maintenance through the dedicated native command', async () => {
    const transport = vi.fn();
    const api = new TauriApi(vi.fn(), transport as never);
    await api.storage('check');
    expect(transport).toHaveBeenCalledWith('vemi_storage_command', { command: 'check' });
  });
  it('does not expose unexpected runtime messages or paths', () => {
    expect(localError('C:/private/secret/file').message).not.toContain('private');
    expect(localError({ code: 'conflict', message: 'Перезагрузите данные' }).code).toBe('conflict');
  });
  it('explains that uncertain editor saves must be reopened before retry', () => {
    expect(localError({ code: 'recovery_required', message: 'internal detail' }).message)
      .toContain('Повторно откройте материал');
  });
  it('routes recovery draft operations through generated commands and checks external URL schemes', async () => {
    const transport = vi.fn(async (): Promise<CommandResponse> => ({
      type: 'editor_recovery_draft_deleted', data: { deleted: true },
    }));
    const api = new TauriApi(transport);
    expect(await api.deleteEditorRecoveryDraft('id', 9, 'a'.repeat(64))).toBe(true);
    expect(transport).toHaveBeenCalledWith('vemi_command', { request: {
      command: 'delete_editor_recovery_draft', payload: { id: 'id', editSequence: 9, draftToken: 'a'.repeat(64) },
    } });
    await api.openExternal('https://example.com/note');
    expect(openUrl).toHaveBeenCalledWith('https://example.com/note');
    await expect(api.openExternal('javascript:alert(1)')).rejects.toThrow('Unsafe URL');
    expect(openUrl).toHaveBeenCalledTimes(1);
  });
});
