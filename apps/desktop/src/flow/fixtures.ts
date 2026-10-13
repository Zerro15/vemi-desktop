import type { MaterialDto, VemiApi } from '../api';
import type { CaptureTextRequest, CaptureUrlRequest } from '../../../../bindings/types';
import type { RecallCandidate } from './recall';

export function syntheticMaterial(request: CaptureTextRequest, id = 'synthetic-1'): MaterialDto {
  return { id, kind: 'text', revision: 1, createdAt: '2026-10-13T09:00:00Z', updatedAt: '2026-10-13T09:00:00Z', deletedAt: null,
    metadata: request.metadata, body: request.body, url: null, originalRef: null, originalName: null, pdfTextStatus: 'not_applicable',
    analysis: { provider: 'synthetic', summary: '', suggestedMetadata: null, entities: [], relations: [], suggestedActions: [] },
    confirmed: null, actions: [], policy: { syncAllowed: false, cloudAiAllowed: false }, syncState: 'local', remoteEtag: null };
}
export const syntheticRecent = [
  syntheticMaterial({ metadata: { title: 'Встреча: собрать вопросы к пятнице', category: '', project: 'Запуск', tags: [] }, body: 'Синтетический пример. Обсудить прототип.' }, 'synthetic-meeting'),
  syntheticMaterial({ metadata: { title: 'Идея для личной библиотеки', category: '', project: '', tags: [] }, body: 'Синтетический пример. Читать и возвращаться к важному.' }, 'synthetic-library'),
];

// Deliberately no Tauri/native import or filesystem access. Harness only.
export class SyntheticFlowApi implements Pick<VemiApi, 'captureText' | 'captureUrl' | 'searchMaterials'> {
  items = [...syntheticRecent];
  mode: 'success' | 'slow-success' | 'denied' | 'lost-response' = 'success';
  private async capture(request: CaptureTextRequest, url: string | null) {
    await new Promise(resolve => setTimeout(resolve, this.mode === 'slow-success' ? 1000 : 200));
    if (this.mode === 'denied') throw { code: 'permission_denied', message: 'SYNTHETIC' };
    const result = syntheticMaterial(request, `synthetic-${this.items.length + 1}`);
    if (url) { result.kind = 'url'; result.url = url; }
    this.items.unshift(result);
    if (this.mode === 'lost-response') throw new Error('SYNTHETIC response lost after save');
    return result;
  }
  captureText(request: CaptureTextRequest) { return this.capture(request, null); }
  async captureUrl(request: CaptureUrlRequest) {
    return this.capture(request, request.url);
  }
  async searchMaterials({ query, limit }: { query: string; limit: number }) {
    return { items: this.items.filter(item => `${item.metadata.title} ${item.body} ${item.url ?? ''}`.toLocaleLowerCase('ru').includes(query.toLocaleLowerCase('ru'))).slice(0, limit), nextOffset: null };
  }
}
export const syntheticNow = Date.parse('2026-10-13T09:00:00Z');
const base: RecallCandidate = { id: '', title: '', deleted: false, pinned: false, returnAt: null, snoozedUntil: null, lastOpenedAt: null, tasks: [], unfinishedProject: false, intentVersion: 'intent-1', dismissedIntentVersion: null };
export const syntheticRecall: RecallCandidate[] = [
  { ...base, id: 'pinned', title: 'Принципы следующего прототипа', pinned: true },
  { ...base, id: 'later', title: 'Вернуться к подборке источников', returnAt: syntheticNow - 1000 },
  { ...base, id: 'todo', title: 'Подготовить вопросы к встрече', tasks: [{ confirmed: true, status: 'todo', due: '2026-10-12' }] },
  { ...base, id: 'done', title: 'Завершённая задача', tasks: [{ confirmed: true, status: 'done', due: '2026-10-12' }] },
  { ...base, id: 'dismissed', title: 'Отклонённая рекомендация', pinned: true, dismissedIntentVersion: 'intent-1' },
];
