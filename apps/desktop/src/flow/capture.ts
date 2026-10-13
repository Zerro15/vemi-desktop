export type CaptureDraft = { content: string; title: string; kind: 'text' | 'url' };
export type CaptureReceipt = { id: string; title: string };
export type CaptureSession = {
  draft: CaptureDraft;
  phase: 'editing' | 'pending' | 'uncertain' | 'saved';
  receipt: CaptureReceipt | null;
  attemptId: string | null;
};
export const DRAFT_KEY = 'vemi.flow.quick-capture.v1';
export const emptySession = (): CaptureSession => ({
  draft: { content: '', title: '', kind: 'text' }, phase: 'editing', receipt: null, attemptId: null,
});
const bytes = (value: string) => new TextEncoder().encode(value).length;
const isControl = (character: string) => {
  const point = character.codePointAt(0)!;
  return point <= 31 || (point >= 127 && point <= 159);
};
const loneSurrogate = /\p{Surrogate}/u;

// Recognition is a suggestion only. Never fetches a URL or reads the clipboard.
export function urlCandidate(content: string): string | null {
  const value = content.trim();
  if (!value || /[\s\\]/u.test(value) || Array.from(value).some(isControl) || loneSurrogate.test(value) || bytes(value) > 4096) return null;
  try {
    const url = new URL(value);
    return /^https?:\/\//iu.test(value) && ['https:', 'http:'].includes(url.protocol)
      && !!url.hostname && !url.username && !url.password ? value : null;
  } catch { return null; }
}

export function automaticTitle(content: string): string {
  const first = content.split(/\r?\n/u).find(line => line.trim()) ?? '';
  const clean = Array.from(first, character => isControl(character) || character === '\u2028' || character === '\u2029' ? ' ' : character).join('').trim();
  return Array.from(clean).slice(0, 200).join('') || 'Новая заметка';
}
export function captureIssue(draft: CaptureDraft): string | null {
  if (!draft.content.trim()) return 'Введите мысль или ссылку.';
  if (loneSurrogate.test(draft.content) || draft.content.includes('\0')) return 'Текст содержит недопустимый Unicode-символ.';
  if (bytes(draft.content) > 1024 * 1024) return 'Текст должен быть не больше 1 МБ в UTF-8.';
  if (draft.kind === 'url' && !urlCandidate(draft.content)) return 'Для ссылки нужен один HTTP(S)-адрес без пробелов и пароля. Или выберите «Текст».';
  const title = draft.title || automaticTitle(draft.content);
  if (!title.trim() || Array.from(title).length > 200 || Array.from(title).some(isControl) || loneSurrogate.test(title)) return 'Название: 1–200 Unicode-символов, без управляющих символов.';
  return null;
}

export function readSession(key: string): { session: CaptureSession; warning: string } {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return { session: emptySession(), warning: '' };
    const saved = JSON.parse(raw) as CaptureSession;
    if (!saved || !saved.draft || typeof saved.draft.content !== 'string' || typeof saved.draft.title !== 'string'
      || !['text', 'url'].includes(saved.draft.kind) || !['editing', 'pending', 'uncertain', 'saved'].includes(saved.phase)
      || (saved.phase === 'saved' && (!saved.receipt || typeof saved.receipt.id !== 'string' || typeof saved.receipt.title !== 'string'))) throw new Error('Invalid draft');
    // A process may have died after publication but before the IPC response.
    return { session: { ...saved, attemptId: typeof saved.attemptId === 'string' ? saved.attemptId : null, phase: saved.phase === 'pending' ? 'uncertain' : saved.phase }, warning: '' };
  } catch {
    return { session: emptySession(), warning: 'Локальный черновик не удалось прочитать. Его данные оставлены в браузерном хранилище; не очищайте их.' };
  }
}
