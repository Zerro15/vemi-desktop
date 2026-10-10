import { afterEach, beforeEach } from 'vitest';
import { cleanup } from '@testing-library/react';
if (!window.matchMedia) {
  Object.defineProperty(window, 'matchMedia', { value: (query: string) => ({
    matches: false, media: query, onchange: null,
    addListener: () => {}, removeListener: () => {},
    addEventListener: () => {}, removeEventListener: () => {}, dispatchEvent: () => false,
  }) });
}
if (!Range.prototype.getClientRects) {
  Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: function* () {} }) as DOMRectList;
}
if (!Range.prototype.getBoundingClientRect) {
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 0, 0);
}
beforeEach(() => localStorage.clear());
afterEach(cleanup);
