import { useEffect, useMemo, useState, type MouseEvent } from 'react';
import DOMPurify from 'dompurify';
import MarkdownIt from 'markdown-it';
import type { VemiApi } from './api';

const allowedTags = [
  'p', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'ul', 'ol', 'li', 'strong', 'em',
  'blockquote', 'pre', 'code', 'hr', 'br', 'a', 'span', 'table', 'thead', 'tbody',
  'tr', 'th', 'td', 'del',
];
const markdown = new MarkdownIt('default', {
  html: false,
  linkify: false,
  typographer: false,
  breaks: false,
});
markdown.validateLink = isAllowedExternalUrl;

markdown.renderer.rules.image = (tokens, index) => {
  const alt = markdown.utils.escapeHtml(tokens[index].content.trim());
  return `<span class="markdown-remote-placeholder" role="note">Внешнее изображение не загружается${alt ? `: ${alt}` : ''}</span>`;
};

export function normalizeExternalUrl(value: string): string | null {
  if (!value || [...value].some(character => {
    const code = character.charCodeAt(0);
    return code <= 32 || (code >= 0x7f && code <= 0x9f) || character === '\\';
  })) return null;
  try {
    const url = new URL(value);
    if (!['http:', 'https:'].includes(url.protocol) || !url.hostname || url.username || url.password) return null;
    return url.href;
  } catch {
    return null;
  }
}

function isAllowedExternalUrl(value: string) {
  return normalizeExternalUrl(value) !== null;
}

export function renderSafeMarkdown(source: string) {
  return DOMPurify.sanitize(markdown.render(source), {
    ALLOWED_TAGS: allowedTags,
    ALLOWED_ATTR: ['href', 'title', 'class', 'role'],
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
    ALLOWED_URI_REGEXP: /^https?:\/\//i,
  });
}

export function SafeMarkdownPreview({ source, api }: { source: string; api: VemiApi }) {
  const [previewSource, setPreviewSource] = useState(source);
  useEffect(() => {
    const timer = window.setTimeout(() => setPreviewSource(source), 150);
    return () => window.clearTimeout(timer);
  }, [source]);
  const html = useMemo(() => renderSafeMarkdown(previewSource), [previewSource]);
  const [linkError, setLinkError] = useState(false);
  async function openClickedLink(event: MouseEvent<HTMLDivElement>) {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const anchor = target.closest('a');
    if (!anchor) return;
    event.preventDefault();
    const href = normalizeExternalUrl(anchor.getAttribute('href') ?? '');
    if (!href) return;
    try { await api.openExternal(href); setLinkError(false); } catch { setLinkError(true); }
  }
  return <>
    {linkError && <p className="hint" role="alert">Не удалось открыть ссылку во внешнем приложении.</p>}
    <div
    className="markdown-preview"
    aria-label="Предпросмотр Markdown"
    data-testid="markdown-preview"
    onClick={event => void openClickedLink(event)}
    dangerouslySetInnerHTML={{ __html: html }}
    />
  </>;
}
