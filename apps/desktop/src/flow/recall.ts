// Synthetic input projection for the spike, NOT a new storage/domain contract.
export type RecallCandidate = {
  id: string; title: string; deleted: boolean; pinned: boolean;
  returnAt: number | null; snoozedUntil: number | null; lastOpenedAt: number | null;
  tasks: { confirmed: boolean; status: 'todo' | 'done'; due: string | null }[];
  unfinishedProject: boolean;
  intentVersion: string; dismissedIntentVersion: string | null;
};
export type RecallSuggestion = { id: string; title: string; score: number; reason: string };
export function rankRecall(candidates: RecallCandidate[], now: number, today: string, limit = 5): RecallSuggestion[] {
  const unique = new Map<string, RecallSuggestion>();
  for (const item of candidates) {
    if (item.deleted || item.dismissedIntentVersion === item.intentVersion
      || (item.snoozedUntil !== null && item.snoozedUntil > now)
      || (item.returnAt !== null && item.returnAt > now)) continue;
    const open = item.tasks.filter(task => task.confirmed && task.status === 'todo');
    const signals: [number, string][] = [];
    if (item.pinned) signals.push([500, 'Вы закрепили этот материал']);
    if (item.returnAt !== null && item.returnAt <= now) signals.push([400, 'Вы просили вернуться к этому материалу']);
    if (open.some(task => task.due !== null && task.due < today)) signals.push([300, 'Есть незавершённая задача с прошедшим сроком']);
    if (open.some(task => task.due === today)) signals.push([250, 'Незавершённая задача на сегодня']);
    if (open.length) signals.push([200, 'Есть подтверждённое незавершённое действие']);
    if (item.unfinishedProject) signals.push([150, 'В проекте осталось незавершённое действие']);
    if (item.lastOpenedAt !== null && item.lastOpenedAt <= now && now - item.lastOpenedAt <= 7 * 24 * 60 * 60 * 1000) signals.push([100, 'Вы открывали этот материал в последние 7 дней']);
    const strongest = signals.sort((a, b) => b[0] - a[0])[0];
    if (!strongest) continue;
    const suggestion = { id: item.id, title: item.title, score: strongest[0], reason: strongest[1] };
    if (!unique.has(item.id) || unique.get(item.id)!.score < suggestion.score) unique.set(item.id, suggestion);
  }
  // ID tie-break avoids locale-dependent order; never adds scores just for age.
  return [...unique.values()].sort((a, b) => b.score - a.score || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)).slice(0, Math.min(5, Math.max(0, Math.trunc(limit))));
}
