import { useEffect, useRef } from 'react';
import { Compartment, EditorState } from '@codemirror/state';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { markdown } from '@codemirror/lang-markdown';
import { defaultHighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { searchKeymap } from '@codemirror/search';
import { EditorView, keymap } from '@codemirror/view';

const vemiEditorTheme = EditorView.theme({
  '&': { color: 'var(--editor-ink)', backgroundColor: 'var(--editor-paper)', height: '100%', fontSize: '15px' },
  '.cm-content': { fontFamily: 'ui-monospace, Consolas, monospace', minHeight: '260px', padding: '16px 18px', caretColor: 'var(--editor-caret)' },
  '.cm-gutters': { backgroundColor: 'var(--editor-paper)', color: 'var(--editor-muted)', border: 'none' },
  '&.cm-focused': { outline: '2px solid var(--editor-focus)', outlineOffset: '-2px' },
  '.cm-selectionBackground, ::selection': { backgroundColor: 'var(--editor-selection)' },
}, { dark: false });

export function MarkdownCodeEditor({ value, onChange, onSave, readOnly = false }: {
  value: string;
  onChange: (value: string) => void;
  onSave: () => void;
  readOnly?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const syncing = useRef(false);
  const editable = useRef(new Compartment());
  const readOnlyRef = useRef(readOnly);
  const initialValue = useRef(value);
  const latest = useRef({ onChange, onSave });
  latest.current = { onChange, onSave };
  readOnlyRef.current = readOnly;

  useEffect(() => {
    if (!host.current) return;
    const editor = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: initialValue.current,
        extensions: [
          markdown(),
          syntaxHighlighting(defaultHighlightStyle),
          history(),
          EditorView.lineWrapping,
          vemiEditorTheme,
          editable.current.of([EditorState.readOnly.of(readOnlyRef.current), EditorView.editable.of(!readOnlyRef.current)]),
          EditorView.contentAttributes.of({ 'aria-label': 'Редактор Markdown', 'data-testid': 'markdown-editor', spellcheck: 'true' }),
          EditorView.updateListener.of(update => {
            if (update.docChanged && !syncing.current) latest.current.onChange(update.state.doc.toString());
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
