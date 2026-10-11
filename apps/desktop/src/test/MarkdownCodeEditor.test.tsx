import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { MarkdownCodeEditor } from '../MarkdownCodeEditor';

describe('CodeMirror Markdown editor', () => {
  it('edits Unicode and newlines without serialization and supports undo/redo', async () => {
    const user = userEvent.setup();
    const changed = vi.fn();
    render(<MarkdownCodeEditor value="" onChange={changed} onSave={() => {}} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.paste('# Заголовок 📝\n- пункт\nобычный текст');
    await waitFor(() => expect(changed).toHaveBeenCalled());
    expect(changed.mock.calls.at(-1)?.[0]).toBe('# Заголовок 📝\n- пункт\nобычный текст');

    await user.keyboard('{Control>}z{/Control}');
    expect((editor as HTMLElement).textContent).not.toContain('обычный текст');
    await user.keyboard('{Control>}y{/Control}');
    expect((editor as HTMLElement).textContent).toContain('обычный текст');
  });

  it('binds Ctrl+S and Ctrl+F to save and find', async () => {
    const user = userEvent.setup();
    const save = vi.fn();
    render(<MarkdownCodeEditor value="searchable note" onChange={() => {}} onSave={save} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.keyboard('{Control>}s{/Control}');
    expect(save).toHaveBeenCalledOnce();
    await user.keyboard('{Control>}f{/Control}');
    expect(await screen.findByRole('textbox', { name: /find/i })).toBeTruthy();
  });

  it('rejects edits that exceed the UTF-8 body byte limit', async () => {
    const user = userEvent.setup();
    const changed = vi.fn();
    const exceeded = vi.fn();
    render(<MarkdownCodeEditor value="a" onChange={changed} onSave={() => {}} onLimitExceeded={exceeded} maxBytes={4} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.keyboard('{End}');
    await user.paste('éé');

    expect(exceeded).toHaveBeenCalledOnce();
    expect(changed).not.toHaveBeenCalled();
    expect(editor.textContent).toBe('a');
  });

  it('rejects NUL before it can enter the canonical body or recovery draft', async () => {
    const user = userEvent.setup();
    const changed = vi.fn();
    const nulDetected = vi.fn();
    render(<MarkdownCodeEditor value="safe" onChange={changed} onSave={() => {}} onNulDetected={nulDetected} />);
    const editor = await screen.findByRole('textbox', { name: 'Редактор Markdown' });
    await user.click(editor);
    await user.keyboard('{End}');
    await user.paste('bad\0body');

    expect(nulDetected).toHaveBeenCalledOnce();
    expect(changed).not.toHaveBeenCalled();
    expect(editor.textContent).toBe('safe');
  });
});
