import { act, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { CommandPalette } from '../flow/CommandPalette';
import { syntheticMaterial, syntheticNow, syntheticRecall, syntheticRecent } from '../flow/fixtures';
import { rankRecall, type RecallCandidate } from '../flow/recall';
import type { MaterialPage } from '../../../../bindings/types';

function palette() {
  const api = { searchMaterials: vi.fn(async (): Promise<MaterialPage> => ({ items: [], nextOffset: null })) };
  const onOpen = vi.fn(), onQuickCapture = vi.fn(), onClose = vi.fn(), onNavigate = vi.fn();
  return { api, onOpen, onQuickCapture, onClose, onNavigate, ...render(<CommandPalette api={api} recent={syntheticRecent} onOpen={onOpen} onQuickCapture={onQuickCapture} onClose={onClose} onNavigate={onNavigate} />) };
}
function promisePair<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(yes => { resolve = yes; }); return { promise, resolve };
}
describe('Command Palette read-only prototype', () => {
  it('opens recent items with arrows/Enter, without searching or mutating on mount', async () => {
    const { api, onOpen, onQuickCapture } = palette();
    const input = screen.getByLabelText('Поиск материалов'); expect(document.activeElement).toBe(input);
    expect(api.searchMaterials).not.toHaveBeenCalled();
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    await userEvent.setup().keyboard('{Enter}');
    expect(onOpen).toHaveBeenCalledWith('synthetic-meeting'); expect(onQuickCapture).not.toHaveBeenCalled();
  });
  it('Enter searches even with no matches; creation requires a separate explicit command', async () => {
    const { api, onQuickCapture } = palette(); const user = userEvent.setup();
    await user.type(screen.getByLabelText('Поиск материалов'), 'отчёт'); await user.keyboard('{Enter}');
    await screen.findByText('Совпадений нет. Попробуйте другое слово.');
    expect(api.searchMaterials).toHaveBeenCalledWith({ query: 'отчёт', limit: 20 }); expect(onQuickCapture).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Новая заметка…' })); expect(onQuickCapture).toHaveBeenCalledTimes(1);
  });
  it('renders search results and excludes deleted materials', async () => {
    const { api, onOpen } = palette();
    api.searchMaterials.mockResolvedValue({ items: [syntheticRecent[0], { ...syntheticRecent[1], deletedAt: '2026-10-13T00:00:00Z' }], nextOffset: null });
    const input = screen.getByLabelText('Поиск материалов'); fireEvent.change(input, { target: { value: 'Встреча' } }); fireEvent.submit(input.closest('form')!);
    await screen.findByRole('button', { name: /Встреча: собрать/ });
    expect(screen.queryByRole('button', { name: /Идея для личной/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Встреча: собрать/ })); expect(onOpen).toHaveBeenCalledWith('synthetic-meeting');
  });
  it('ignores out-of-order and unmounted search responses', async () => {
    const { api, unmount } = palette(); const old = promisePair<MaterialPage>(), current = promisePair<MaterialPage>();
    api.searchMaterials.mockReturnValueOnce(old.promise).mockReturnValueOnce(current.promise);
    const input = screen.getByLabelText('Поиск материалов'); const form = input.closest('form')!;
    fireEvent.change(input, { target: { value: 'old' } }); fireEvent.submit(form);
    fireEvent.change(input, { target: { value: 'new' } }); fireEvent.submit(form);
    const newest = syntheticMaterial({ metadata: { title: 'Новый результат', category: '', project: '', tags: [] }, body: 'new' });
    await act(async () => current.resolve({ items: [newest], nextOffset: null }));
    await act(async () => old.resolve({ items: syntheticRecent, nextOffset: null }));
    expect(screen.getByRole('button', { name: /Новый результат/ })).toBeTruthy(); expect(screen.queryByRole('button', { name: /Встреча: собрать/ })).toBeNull();
    const last = promisePair<MaterialPage>(); api.searchMaterials.mockReturnValueOnce(last.promise); fireEvent.submit(form); unmount();
    await act(async () => last.resolve({ items: [], nextOffset: null }));
  });
  it('shows local errors and does not intercept the production Ctrl+K scheme', async () => {
    const { api, onClose, onNavigate } = palette(); api.searchMaterials.mockRejectedValue(new Error('private detail'));
    const input = screen.getByLabelText('Поиск материалов'); fireEvent.change(input, { target: { value: 'query' } }); fireEvent.submit(input.closest('form')!);
    expect((await screen.findByRole('alert')).textContent).not.toContain('private detail');
    fireEvent.keyDown(input, { key: 'k', ctrlKey: true }); expect(onNavigate).not.toHaveBeenCalled();
    fireEvent.keyDown(input, { key: 'Escape' }); expect(onClose).toHaveBeenCalledTimes(1);
  });
});

const candidate = (id: string, fields: Partial<RecallCandidate> = {}): RecallCandidate => ({
  id, title: id, deleted: false, pinned: false, returnAt: null, snoozedUntil: null, lastOpenedAt: null,
  tasks: [], unfinishedProject: false, intentVersion: 'v1', dismissedIntentVersion: null, ...fields,
});
describe('Synthetic Recall ranking', () => {
  it('orders explicit intent ahead of overdue tasks and recency, with explanations', () => {
    const results = rankRecall([...syntheticRecall, candidate('recent', { lastOpenedAt: syntheticNow }), candidate('project', { unfinishedProject: true })], syntheticNow, '2026-10-13');
    expect(results.map(item => item.id)).toEqual(['pinned', 'later', 'todo', 'project', 'recent']);
    expect(results.every(item => item.reason.length > 10)).toBe(true);
  });
  it('does not revive completed/unconfirmed tasks or merely old materials', () => {
    const results = rankRecall([
      candidate('done', { tasks: [{ confirmed: true, status: 'done', due: '2026-10-12' }] }),
      candidate('proposed', { tasks: [{ confirmed: false, status: 'todo', due: '2026-10-12' }] }),
      candidate('old', { lastOpenedAt: syntheticNow - 8 * 86400000 }), candidate('empty'),
    ], syntheticNow, '2026-10-13'); expect(results).toEqual([]);
  });
  it('respects dismissal until a new explicit intent, regardless of body/title edits', () => {
    const dismissed = candidate('dismissed', { pinned: true, dismissedIntentVersion: 'v1', title: 'Edited title' });
    expect(rankRecall([dismissed], syntheticNow, '2026-10-13')).toEqual([]);
    expect(rankRecall([{ ...dismissed, intentVersion: 'v2' }], syntheticNow, '2026-10-13').map(item => item.id)).toEqual(['dismissed']);
  });
  it('honors snooze/return dates even for pinned items, but deletion always excludes', () => {
    const list = [candidate('snoozed', { pinned: true, snoozedUntil: syntheticNow + 1 }), candidate('later', { pinned: true, returnAt: syntheticNow + 1 }), candidate('deleted', { pinned: true, deleted: true })];
    expect(rankRecall(list, syntheticNow, '2026-10-13')).toEqual([]);
    expect(rankRecall(list, syntheticNow + 1, '2026-10-13').map(item => item.id)).toEqual(['later', 'snoozed']);
  });
  it('distinguishes overdue, today and undated tasks using the supplied local date', () => {
    const list = ['2026-10-12', '2026-10-13', null].map((due, i) => candidate(`${i}`, { tasks: [{ confirmed: true, status: 'todo', due }] }));
    expect(rankRecall(list, syntheticNow, '2026-10-13').map(item => item.score)).toEqual([300, 250, 200]);
  });
  it('is bounded, deterministic and deduplicates source IDs', () => {
    const list = Array.from({ length: 30 }, (_, index) => candidate(`id-${String(index).padStart(2, '0')}`, { pinned: true }));
    expect(rankRecall([...list.reverse(), list[0]], syntheticNow, '2026-10-13', 100).map(item => item.id)).toEqual(['id-00', 'id-01', 'id-02', 'id-03', 'id-04']);
    expect(rankRecall(list, syntheticNow, '2026-10-13', 0)).toEqual([]);
  });
});
