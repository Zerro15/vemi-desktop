import { useState } from 'react';
// App-local storage, never sent to the network. Synchronous writes protect navigation.
export function useDraft<T extends object>(key: string, initial: T) {
  const [value, setValue] = useState<T>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(key) ?? 'null');
      if (saved && Object.keys(initial).every(k => k in saved && typeof saved[k] === typeof initial[k as keyof T])) return saved;
    } catch { /* A damaged draft must not prevent opening the app. */ }
    return initial;
  });
  const [failed, setFailed] = useState(false);
  function update(next: T) {
    setValue(next);
    try { localStorage.setItem(key, JSON.stringify(next)); setFailed(false); }
    catch { setFailed(true); }
  }
  return [value, update, failed] as const;
}
