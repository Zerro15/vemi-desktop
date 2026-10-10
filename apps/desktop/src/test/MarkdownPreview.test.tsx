import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { VemiApi } from '../api';
import { renderSafeMarkdown, SafeMarkdownPreview } from '../SafeMarkdownPreview';

describe('safe Markdown preview', () => {
  it('escapes raw HTML and replaces remote embeds without creating requestable elements', () => {
    const html = renderSafeMarkdown([
      '# Note',
      '![private beacon](https://tracker.example/pixel.png)',
      '<iframe src="https://tracker.example/frame"></iframe>',
      '<video src="https://tracker.example/movie.mp4"></video>',
      '<audio src="https://tracker.example/audio.mp3"></audio>',
      '<style>@import url(https://tracker.example/style.css)</style>',
      '<script>window.__xss = true</script>',
    ].join('\n\n'));
    const parsed = new DOMParser().parseFromString(html, 'text/html');
    expect(parsed.querySelector('img,iframe,video,audio,object,embed,style,script')).toBeNull();
    expect(parsed.querySelector('.markdown-remote-placeholder')?.textContent).toContain('private beacon');
    expect(parsed.body.textContent).toContain('<iframe');
    expect(html).not.toContain('tracker.example/pixel.png');
  });

  it('removes dangerous and non-web URL schemes', () => {
    const html = renderSafeMarkdown('[script](javascript:alert(1)) [file](file:///C:/private) [web](https://example.com/note)');
    const parsed = new DOMParser().parseFromString(html, 'text/html');
    expect([...parsed.querySelectorAll('a')].map(anchor => anchor.getAttribute('href'))).toEqual(['https://example.com/note']);
    expect(parsed.body.textContent).toContain('script');
    expect(parsed.body.textContent).toContain('file');
  });

  it('opens an external link only after a user click through the system opener', () => {
    const openExternal = vi.fn().mockResolvedValue(undefined);
    const api = { openExternal } as unknown as VemiApi;
    render(<SafeMarkdownPreview api={api} source="[website](https://example.com/page)" />);
    expect(openExternal).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('link', { name: 'website' }));
    expect(openExternal).toHaveBeenCalledWith('https://example.com/page');
  });

  it('makes no network request while rendering remote-resource syntax', () => {
    const fetchSpy = vi.fn();
    vi.stubGlobal('fetch', fetchSpy);
    const openExternal = vi.fn();
    render(<SafeMarkdownPreview api={{ openExternal } as unknown as VemiApi} source={'![image](https://example.com/a.png)\n\n<iframe src="https://example.com"></iframe>'} />);
    expect(document.querySelector('img,iframe,video,audio,object,embed,style,script')).toBeNull();
    expect(fetchSpy).not.toHaveBeenCalled();
    expect(openExternal).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
