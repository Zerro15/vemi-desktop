import { useEffect, useRef } from 'react';
import { Compartment, EditorState } from '@codemirror/state';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { markdown } from '@codemirror/lang-markdown';
import { defaultHighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { searchKeymap } from '@codemirror/search';
import { EditorView, keymap } from '@codemirror/view';

export const MAX_MARKDOWN_BODY_BYTES = 1024 * 1024;
const utf8Length = (value: string) => new TextEncoder().encode(value).byteLength;

const vemiEditorTheme = EditorView.theme({
  '&': { color: 'var(--editor-ink)', backgroundColor: 'var(--editor-paper)', height: '100%', fontSize: '15px' },
  '.cm-content': { fontFamily: 'ui-monospace, Consolas, monospace', minHeight: '260px', padding: '16px 18px', caretColor: 'var(--editor-caret)' },
  '.cm-gutters': { backgroundColor: 'var(--editor-paper)', color: 'var(--editor-muted)', border: 'none' },
  '&.cm-focused': { outline: '2px solid var(--editor-focus)', outlineOffset: '-2px' },
  '.cm-selectionBackground, ::selection': { backgroundColor: 'var(--editor-selection)' },
}, { dark: false });

export function MarkdownCodeEditor({ value, onChange, onSave, onLimitExceeded, onNulDetected, maxBytes = MAX_MARKDOWN_BODY_BYTES, readOnly = false }: {
  value: string;
  onChange: (value: string) => void;
  onSave: () => void;
  onLimitExceeded?: () => void;
  onNulDetected?: () => void;
  maxBytes?: number;
  readOnly?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const syncing = useRef(false);
  const editable = useRef(new Compartment());
  const readOnlyRef = useRef(readOnly);
  const initialValue = useRef(value);
  const byteLength = useRef(utf8Length(value));
  const maxBytesRef = useRef(maxBytes);
  maxBytesRef.current = maxBytes;
  const latest = useRef({ onChange, onSave, onLimitExceeded, onNulDetected });
  latest.current = { onChange, onSave, onLimitExceeded, onNulDetected };
  readOnlyRef.current = readOnly;

  useEffect(() => {
    if (!host.current) return;
    const editor = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: initialValue.current,
        extensions: [
          markdown(),
          EditorState.transactionFilter.of(transaction => {
            if (!transaction.docChanged) return transaction;
            let nextBytes = byteLength.current;
            let containsNul = false;
            transaction.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
              nextBytes -= utf8Length(transaction.startState.doc.sliceString(fromA, toA));
              const text = inserted.toString();
              if (text.includes('\0')) containsNul = true;
              nextBytes += utf8Length(text);
            });
            if (containsNul) {
              latest.current.onNulDetected?.();
              return [];
            }
            if (nextBytes > maxBytesRef.current) {
              latest.current.onLimitExceeded?.();
              return [];
            }
            return transaction;
          }),
          syntaxHighlighting(defaultHighlightStyle),
          history(),
          EditorView.lineWrapping,
          vemiEditorTheme,
          editable.current.of([EditorState.readOnly.of(readOnlyRef.current), EditorView.editable.of(!readOnlyRef.current)]),
          EditorView.contentAttributes.of({ 'aria-label': 'Редактор Markdown', 'data-testid': 'markdown-editor', spellcheck: 'true' }),
          EditorView.updateListener.of(update => {
            if (update.docChanged) {
              let nextBytes = byteLength.current;
              update.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
                nextBytes -= utf8Length(update.startState.doc.sliceString(fromA, toA));
                nextBytes += utf8Length(inserted.toString());
              });
              byteLength.current = nextBytes;
              if (!syncing.current) latest.current.onChange(update.state.doc.toString());
            }
          }),
          keymap.of([
            { key: 'Mod-s', run: () => { latest.current.onSave(); return true; } },
            ...searchKeymap,
            ...historyKeymap,
            ...defaultKeymap,
          ]),
        ],
      }),
    });
    view.current = editor;
    return () => {
      view.current = null;
      editor.destroy();
    };
  }, []);

  useEffect(() => {
    const editor = view.current;
    if (editor) editor.dispatch({ effects: editable.current.reconfigure([EditorState.readOnly.of(readOnly), EditorView.editable.of(!readOnly)]) });
  }, [readOnly]);

  useEffect(() => {
    const editor = view.current;
    if (!editor || editor.state.doc.toString() === value) return;
    syncing.current = true;
    editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: value } });
    syncing.current = false;
  }, [value]);

  return <div className="markdown-editor-surface" ref={host} />;
}
