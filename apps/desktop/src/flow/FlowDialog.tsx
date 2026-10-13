import { useEffect, useRef, type KeyboardEvent, type ReactNode } from 'react';

export function FlowDialog({ titleId, onClose, busy = false, children }: {
  titleId: string; onClose: () => void; busy?: boolean; children: ReactNode;
}) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const initial = root.current?.querySelector<HTMLElement>('[data-initial-focus]:not(:disabled)')
      ?? root.current?.querySelector<HTMLElement>('button:not(:disabled)');
    initial?.focus();
    return () => { if (previous?.isConnected) previous.focus(); };
  }, []);
  function key(event: KeyboardEvent) {
    if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
    if (event.key === 'Escape') {
      event.preventDefault(); event.stopPropagation();
      if (!busy) onClose();
    }
    if (event.key !== 'Tab') return;
    const targets = Array.from(root.current?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), textarea:not(:disabled), summary, [tabindex="0"]') ?? [])
      .filter(node => !node.closest('details:not([open])') || node.tagName === 'SUMMARY')
      .sort((left, right) => left.compareDocumentPosition(right) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1);
    const first = targets[0], last = targets.at(-1);
    if (!first || !last) return;
    if (event.shiftKey && (document.activeElement === first || !targets.includes(document.activeElement as HTMLElement))) {
      event.preventDefault(); last.focus();
    } else if (!event.shiftKey && (document.activeElement === last || !targets.includes(document.activeElement as HTMLElement))) {
      event.preventDefault(); first.focus();
    }
  }
  return <div className="flow-backdrop"><div ref={root} className="flow-dialog flow-surface" role="dialog" aria-modal="true" aria-labelledby={titleId} aria-busy={busy} onKeyDown={key}>{children}</div></div>;
}
