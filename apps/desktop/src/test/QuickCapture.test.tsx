import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { QuickCapture } from '../flow/QuickCapture';
import { automaticTitle, captureIssue, DRAFT_KEY, readSession, urlCandidate } from '../flow/capture';
import { syntheticMaterial } from '../flow/fixtures';
import type { CaptureTextRequest, CaptureUrlRequest, MaterialDto } from '../../../../bindings/types';

afterEach(() => vi.restoreAllMocks());
function deferred<T>() {
  let resolve!: (value: T) => void; let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
function setup() {
  const api = {
    captureText: vi.fn(async (request: CaptureTextRequest) => syntheticMaterial(request)),
    captureUrl: vi.fn(async (request: CaptureUrlRequest) => ({ ...syntheticMaterial(request), kind: 'url' as const, url: request.url })),
  };
  const onClose = vi.fn(), onReviewInbox = vi.fn();
  const props = { api, onClose, onReviewInbox };
  return { api, onClose, onReviewInbox, props, ...render(<QuickCapture {...props} />) };
}
const enterText = (value: string) => fireEvent.change(screen.getByLabelText('Мысль или ссылка'), { target: { value } });

describe('Quick Capture isolated API consumer', () => {
  it('focuses immediately, preserves Russian body and generates a valid editable title', async () => {
    const { api } = setup();
    expect(document.activeElement).toBe(screen.getByLabelText('Мысль или ссылка'));
    enterText('Встреча с командой\nОбсудить проект 📚');
    fireEvent.click(screen.getByText('Изменить название'));
    fireEvent.change(screen.getByLabelText('Название'), { target: { value: 'Мой проект' } });
    fireEvent.keyDown(screen.getByLabelText('Мысль или ссылка'), { key: 'Enter', ctrlKey: true });
    await screen.findByText('Сохранено во входящие');
    expect(api.captureText).toHaveBeenCalledWith({ metadata: { title: 'Мой проект', category: '', project: '', tags: [] }, body: 'Встреча с командой\nОбсудить проект 📚' });
    expect(document.activeElement?.textContent).toBe('Сохранено во входящие');
  });
  it('treats a pasted URL as text unless the user explicitly selects URL capture', async () => {
    const first = setup(); enterText('https://example.com/проект');
    expect(first.api.captureUrl).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    await screen.findByText('Сохранено во входящие');
    expect(first.api.captureText).toHaveBeenCalledTimes(1);
    first.unmount(); localStorage.clear();
    const second = setup(); enterText('  https://example.com/проект  ');
    fireEvent.click(screen.getByRole('radio', { name: 'Ссылка' }));
    expect(second.api.captureUrl).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Сохранить ссылку' }));
    await screen.findByText('Сохранено во входящие');
    expect(second.api.captureUrl).toHaveBeenCalledWith({ metadata: { title: 'https://example.com/проект', category: '', project: '', tags: [] }, url: 'https://example.com/проект', body: '' });
  });
  it('serializes same-render submits, blocks Escape during save and never auto-retries', async () => {
    const { api, onClose } = setup(); const pending = deferred<MaterialDto>();
    api.captureText.mockReturnValue(pending.promise); enterText('Не потерять');
    const form = screen.getByLabelText('Мысль или ссылка').closest('form')!;
    fireEvent.submit(form); fireEvent.submit(form);
    expect(document.activeElement).toBe(screen.getByLabelText('Мысль или ссылка'));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(api.captureText).toHaveBeenCalledTimes(1); expect(onClose).not.toHaveBeenCalled();
    expect(JSON.parse(localStorage.getItem(DRAFT_KEY)!).phase).toBe('pending');
    await act(async () => pending.reject(new Error('lost response')));
    await screen.findByText('Материал мог сохраниться');
    expect(api.captureText).toHaveBeenCalledTimes(1);
    fireEvent.submit(form); expect(api.captureText).toHaveBeenCalledTimes(1);
    expect((screen.getByLabelText('Мысль или ссылка') as HTMLTextAreaElement).readOnly).toBe(true);
    expect(document.activeElement?.textContent).toBe('Материал мог сохраниться');
  });
  it('preserves denial drafts and the uncertain outcome across remount, requiring explicit verification', async () => {
    const first = setup(); first.api.captureText.mockRejectedValue({ code: 'permission_denied', message: 'private detail' });
    enterText('Черновик после отказа'); fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    await screen.findByText('Материал мог сохраниться'); first.unmount();
    const second = setup();
    expect((screen.getByLabelText('Мысль или ссылка') as HTMLTextAreaElement).value).toBe('Черновик после отказа');
    expect(second.api.captureText).not.toHaveBeenCalled();
    expect(screen.queryByText('private detail')).toBeNull();
    expect((screen.getByRole('button', { name: 'Разрешить новую попытку' }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByLabelText('Я проверил: записи нет'));
    fireEvent.click(screen.getByRole('button', { name: 'Разрешить новую попытку' }));
    expect(second.api.captureText).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    await screen.findByText('Сохранено во входящие'); expect(second.api.captureText).toHaveBeenCalledTimes(1);
  });
  it('a process interruption before response becomes uncertain, not a second capture', () => {
    localStorage.setItem(DRAFT_KEY, JSON.stringify({ draft: { content: 'Ожидание', title: '', kind: 'text' }, phase: 'pending', receipt: null }));
    const { api } = setup();
    expect(screen.getByText('Материал мог сохраниться')).toBeTruthy();
    expect(api.captureText).not.toHaveBeenCalled();
    expect(document.activeElement?.textContent).toBe('Материал мог сохраниться');
  });
  it('keeps a confirmed receipt across reopening and only clears on a new explicit capture', async () => {
    const first = setup(); enterText('Сохранённая мысль'); fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    await screen.findByText('Сохранено во входящие'); first.unmount();
    const second = setup(); expect(screen.getByText('Сохранено во входящие')).toBeTruthy();
    expect(second.api.captureText).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Ещё мысль' }));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText('Мысль или ссылка')));
    expect((screen.getByLabelText('Мысль или ссылка') as HTMLTextAreaElement).value).toBe('');
  });
  it.each(['resolve', 'reject'] as const)('late %s cannot overwrite a remounted newer draft or pending attempt', async outcome => {
    const first = setup(), old = deferred<MaterialDto>(); first.api.captureText.mockReturnValue(old.promise);
    enterText('Старая попытка'); fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' })); first.unmount();
    const second = setup(); fireEvent.click(screen.getByLabelText('Я проверил: записи нет'));
    fireEvent.click(screen.getByRole('button', { name: 'Разрешить новую попытку' })); enterText('Новая попытка');
    const current = deferred<MaterialDto>(); second.api.captureText.mockReturnValue(current.promise);
    fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    const newIntent = localStorage.getItem(DRAFT_KEY);
    await act(async () => {
      if (outcome === 'resolve') old.resolve(syntheticMaterial({ metadata: { title: 'Старая попытка', category: '', project: '', tags: [] }, body: 'Старая попытка' }));
      else old.reject(new Error('old response failed'));
    });
    expect(localStorage.getItem(DRAFT_KEY)).toBe(newIntent);
    expect((screen.getByLabelText('Мысль или ссылка') as HTMLTextAreaElement).value).toBe('Новая попытка');
    await act(async () => current.resolve(syntheticMaterial({ metadata: { title: 'Новая попытка', category: '', project: '', tags: [] }, body: 'Новая попытка' })));
    expect(JSON.parse(localStorage.getItem(DRAFT_KEY)!).receipt.title).toBe('Новая попытка');
  });
  it('retains a draft after Escape and returns focus to the opener', () => {
    const opener = document.createElement('button'); document.body.append(opener); opener.focus();
    const { onClose, unmount } = setup(); enterText('Вернусь позже');
    fireEvent.keyDown(screen.getByLabelText('Мысль или ссылка'), { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1); unmount(); expect(document.activeElement).toBe(opener); opener.remove();
    setup(); expect((screen.getByLabelText('Мысль или ссылка') as HTMLTextAreaElement).value).toBe('Вернусь позже');
  });
  it('traps Tab, ignores composing/repeated hotkeys, and leaves ordinary Enter as a newline', async () => {
    const { api, onClose } = setup(); enterText('Текст'); const input = screen.getByLabelText('Мысль или ссылка');
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true, isComposing: true });
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true, repeat: true });
    fireEvent.keyDown(input, { key: 'Escape', isComposing: true });
    expect(api.captureText).not.toHaveBeenCalled(); expect(onClose).not.toHaveBeenCalled();
    const last = screen.getByRole('button', { name: 'Сохранить текст' }); last.focus();
    expect(document.activeElement).toBe(last);
    await userEvent.setup().tab(); expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Закрыть быстрый захват' }));
    await userEvent.setup().tab({ shift: true }); expect(document.activeElement).toBe(last);
  });
  it('blocks dispatch when the write-ahead draft cannot be persisted', () => {
    const { api } = setup(); enterText('В памяти страницы');
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('quota'); });
    fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    expect(api.captureText).not.toHaveBeenCalled();
    expect((screen.getByLabelText('Мысль или ссылка') as HTMLTextAreaElement).value).toBe('В памяти страницы');
    expect(screen.getByRole('alert').textContent).toContain('Скопируйте текст');
  });
  it('does not overwrite a corrupt stored draft on opening, editing or submitting', () => {
    localStorage.setItem(DRAFT_KEY, 'corrupt bytes'); const { api } = setup();
    enterText('Новый текст'); fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    expect(api.captureText).not.toHaveBeenCalled(); expect(localStorage.getItem(DRAFT_KEY)).toBe('corrupt bytes');
  });
  it('client validation stops bad metadata before any IPC call', () => {
    const { api } = setup(); enterText('Текст'); fireEvent.click(screen.getByText('Изменить название'));
    fireEvent.change(screen.getByLabelText('Название'), { target: { value: ' '.repeat(3) } });
    fireEvent.click(screen.getByRole('button', { name: 'Сохранить текст' }));
    expect(screen.getByRole('alert').textContent).toContain('1–200'); expect(api.captureText).not.toHaveBeenCalled();
  });
});

describe('Capture recognition and Unicode limits', () => {
  it('rejects unsafe/multiple URL candidates and never rewrites text', () => {
    for (const value of ['https://user:pass@example.com', 'javascript:alert(1)', 'https://example.com\ncaption', 'https://example.com https://other.com', 'https://example.com\\x', 'https://example.com/' + 'я'.repeat(3000)]) expect(urlCandidate(value)).toBeNull();
    expect(urlCandidate('https://пример.рф/отчёт')).toBe('https://пример.рф/отчёт');
  });
  it('counts Unicode scalars, caps the auto title without splitting emoji, and checks bytes', () => {
    expect(Array.from(automaticTitle('📚'.repeat(201))).length).toBe(200);
    const draft = { content: 'text', title: '📚'.repeat(200), kind: 'text' as const };
    expect(captureIssue(draft)).toBeNull(); expect(captureIssue({ ...draft, title: draft.title + '📚' })).toContain('1–200');
    expect(captureIssue({ ...draft, title: 'line\nline' })).toContain('1–200');
    expect(captureIssue({ ...draft, content: 'я'.repeat(524289) })).toContain('1 МБ');
    expect(captureIssue({ ...draft, content: '\ud800' })).toContain('Unicode');
    expect(captureIssue({ ...draft, content: '' })).toContain('Введите');
    expect(readSession('absent').session.phase).toBe('editing');
  });
});
