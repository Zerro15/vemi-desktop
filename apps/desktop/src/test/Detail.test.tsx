import { render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { EditorRecoveryDraftDto } from '../../../../bindings/types';
import type { MaterialDto, VemiApi } from '../api';
import { Detail } from '../Detail';

const id = '00000000-0000-7000-8000-000000000001';

function material(): MaterialDto {
  return {
    id, kind: 'text', revision: 1, createdAt: '2026-10-10T00:00:00Z', updatedAt: '2026-10-10T00:00:00Z', deletedAt: null,
    metadata: { title: 'Original title', category: 'Original category', project: '', tags: ['original'] }, body: 'canonical body', pdfTextStatus: 'not_applicable',
    url: null, originalRef: null, originalName: null,
    analysis: { provider: 'noop', summary: '', suggestedMetadata: null, entities: [], relations: [], suggestedActions: [] },
    confirmed: null, actions: [], policy: { syncAllowed: false, cloudAiAllowed: false }, syncState: 'local', remoteEtag: null,
  };
}

describe('Detail metadata revision after editor conflict resolution', () => {
  it('keeps the metadata draft on its stale CAS revision when another writer changed metadata', async () => {
    window.localStorage.clear();
    let canonical = material();
    let recovery: EditorRecoveryDraftDto | null = {
      materialId: id, body: 'recoverable text', baseRevision: 0, baseSourceToken: '0'.repeat(64), editSequence: 1,
      modifiedAt: '2026-10-10T00:00:01Z', draftToken: '1'.padStart(64, '0'),
    };
    const api = {
      openEditorDocument: vi.fn(async () => ({ material: structuredClone(canonical), sourceToken: `${canonical.revision}`.padStart(64, '0'), sourceDocumentFormat: 1 })),
      getEditorRecoveryDraft: vi.fn(async () => recovery),
      deleteEditorRecoveryDraft: vi.fn(async () => { recovery = null; return true; }),
      saveEditorRecoveryDraft: vi.fn(async () => { throw new Error('not expected'); }),
      updateMaterial: vi.fn(async () => { throw { code: 'conflict' }; }),
    } as unknown as VemiApi;
    function Harness() {
      const [current, setCurrent] = useState(material());
      return <Detail material={current} api={api} busy={false} operate={async operation => {
        try { return await operation(); } catch { return undefined; }
      }} close={() => {}} report={() => {}} refreshed={setCurrent} />;
    }

    const user = userEvent.setup();
    render(<Harness />);
    await screen.findByRole('alert', { name: 'Конфликт версий' });

    canonical = { ...canonical, revision: 2, metadata: { ...canonical.metadata, title: 'External title', category: 'External category', tags: ['external'] } };
    await user.click(screen.getByRole('button', { name: 'Оставить текущую версию' }));

    await waitFor(() => expect(screen.getByText(/Материал изменился/)).toBeTruthy());
    expect((screen.getByLabelText('Название материала') as HTMLInputElement).value).toBe('Original title');
    expect((screen.getByLabelText('Категория') as HTMLInputElement).value).toBe('Original category');

    await user.click(screen.getByRole('button', { name: 'Сохранить описание' }));
    await waitFor(() => expect(api.updateMaterial).toHaveBeenCalled());
    expect(api.updateMaterial).toHaveBeenCalledWith(expect.objectContaining({
      id,
      expectedRevision: 1,
      metadata: { title: 'Original title', category: 'Original category', project: '', tags: ['original'] },
    }));
  });
});
