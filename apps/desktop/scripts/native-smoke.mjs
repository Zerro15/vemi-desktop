// Windows native E2E: real React/WebView2 → invoke → Rust → files/SQLite; no mock backend.
import { chromium } from 'playwright';
import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { mkdir, readFile, writeFile, readdir, rm } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { randomUUID, createHash } from 'node:crypto';
import { createServer } from 'node:net';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';

if (process.platform !== 'win32') throw Error('Native smoke requires Windows/WebView2');
const executable = resolve(process.argv[2] ?? 'src-tauri/target/debug/vemi-desktop.exe');
const cli = process.argv[3] ? resolve(process.argv[3]) : null;
const output = resolve(process.env.VEMI_SMOKE_OUTPUT ?? 'native-smoke-output');
const fixtureRoot = join(output, `fixtures-${randomUUID()}`);
const vault = join(fixtureRoot, 'vault');
await mkdir(fixtureRoot, { recursive: true });
const original = join(fixtureRoot, 'small.txt');
await writeFile(original, 'offline original fixture');
const token = `offline-${randomUUID().slice(0, 8)}`;
const pdfNeedle = `NativePdfNeedle${randomUUID().replaceAll('-', '')}`;
const title = `Material ${token}`;
const editedTitle = `Edited ${token}`;
const exec = promisify(execFile);
const evidence = { checks: [], externalRequests: [], restarts: 0, nativeDialog: false, mockBackend: false };
function pdfWithText(text) {
  const stream = `BT /F1 12 Tf 72 720 Td (${text}) Tj ET`;
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>',
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
    `<< /Length ${Buffer.byteLength(stream)} >>\nstream\n${stream}\nendstream`,
  ];
  const parts = [Buffer.from('%PDF-1.4\n')]; const offsets = [0];
  let length = parts[0].length;
  for (let i = 0; i < objects.length; i++) {
    offsets.push(length);
    const part = Buffer.from(`${i + 1} 0 obj\n${objects[i]}\nendobj\n`);
    parts.push(part); length += part.length;
  }
  const xref = length;
  let tail = `xref\n0 ${offsets.length}\n0000000000 65535 f \n`;
  for (const offset of offsets.slice(1)) tail += `${String(offset).padStart(10, '0')} 00000 n \n`;
  tail += `trailer\n<< /Size ${offsets.length} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.concat([...parts, Buffer.from(tail)]);
}
let running;
let browser;
let page;
let childLogs = '';
async function launch() {
  // Each restart gets a fresh endpoint: an old WebView child may still be shutting down.
  const server = createServer();
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  const port = server.address().port;
  await new Promise(r => server.close(r));
  running = spawn(executable, [], { windowsHide: true, env: { ...process.env, VEMI_SMOKE_VAULT: vault,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1 --disable-background-networking --disable-component-update --disable-sync --no-first-run` }, stdio: ['ignore', 'pipe', 'pipe'] });
  running.stdout.on('data', chunk => { childLogs += chunk.toString(); });
  running.stderr.on('data', chunk => { childLogs += chunk.toString(); });
  running.on('error', e => { childLogs += e.message; });
  for (let attempt = 0; attempt < 120; attempt++) {
    if (running.exitCode !== null) throw Error(`Native process exited (${running.exitCode})`);
    try { browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`); break; }
    catch { await new Promise(r => setTimeout(r, 500)); }
  }
  assert(browser, 'WebView2 CDP endpoint required');
  const context = browser.contexts()[0];
  page = context.pages()[0];
  assert(page, 'Native WebView page required');
  await context.route('**/*', route => {
    const url = new URL(route.request().url());
    if (['tauri:', 'ipc:', 'data:', 'blob:'].includes(url.protocol) || ['tauri.localhost', 'ipc.localhost'].includes(url.hostname)) return route.continue();
    evidence.externalRequests.push(url.origin);
    return route.abort('internetdisconnected');
  });
  // Native assets are already loading. CDP reload can hang on WebView2 virtual hosts.
  await page.getByRole('heading', { name: 'Главная', exact: true }).waitFor();
  evidence.checks.push('native_window_started');
}
async function stop() {
  const child = running;
  if (browser) { await browser.close().catch(() => {}); browser = null; }
  if (child && child.exitCode === null) {
    const exited = new Promise(r => child.once('exit', r)); child.kill();
    await Promise.race([exited, new Promise(r => setTimeout(r, 10000))]);
  }
  running = null;
  await new Promise(r => setTimeout(r, 700));
}
async function click(name) { await page.getByRole('button', { name, exact: true }).click(); }
async function materialId() { return page.getByRole('complementary').getAttribute('data-material-id'); }
async function waitRevision(revision) { await page.locator(`aside[data-revision="${revision}"]`).waitFor(); }
async function pickFile(path) {
  const dialog = exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-File', resolve('scripts/select-fixture.ps1'), '-Fixture', path, '-NativeProcessId', String(running.pid)], { windowsHide: true, timeout: 45000 })
    .then(() => ({ error: null }), error => ({ error }));
  await click('Добавить файл');
  const result = await dialog; if (result.error) throw result.error;
  evidence.nativeDialog = true;
  await page.getByRole('complementary').waitFor();
  return materialId();
}
try {
  await launch();
  await page.screenshot({ path: join(output, 'first-run.png') });
  await click('Понятно, начнём');
  await page.getByLabel('Название (необязательно)', { exact: true }).fill(title);
  await page.getByLabel('Текст', { exact: true }).fill(`source ${token}`);
  await click('Сохранить локально');
  await page.getByRole('complementary').waitFor();
  const id = await materialId();
  assert((await readFile(join(vault, `materials/${id}/source.md`), 'utf8')).endsWith(`source ${token}`));
  evidence.checks.push('react_ipc_rust_capture_markdown_sqlite');
  const editorBody = `# Markdown runtime ${token}\n\nUnicode: памятка 🧠\n\n![remote](https://example.invalid/image.png)`;
  await page.getByTestId('markdown-editor').fill(editorBody);
  await page.getByRole('region', { name: 'Редактор заметки' }).getByRole('status').filter({ hasText: 'Сохранено' }).waitFor();
  await waitRevision(2);
  assert.equal(await page.evaluate(materialId => JSON.parse(localStorage.getItem(`vemi.material.${materialId}`)).revision, id), 2);
  const savedSource = await readFile(join(vault, `materials/${id}/source.md`), 'utf8');
  assert.equal(savedSource.split('\n---\n').at(-1), editorBody);
  await click('Предпросмотр');
  await page.getByTestId('markdown-preview').getByRole('heading', { name: `Markdown runtime ${token}` }).waitFor();
  await page.getByText('Внешнее изображение не загружается: remote').waitFor();
  evidence.checks.push('native_codemirror_markdown_save_preview_and_remote_embed_block');
  await page.screenshot({ path: join(output, 'capture.png') });
  await page.getByLabel('Название материала').fill(editedTitle);
  await page.getByLabel('Текст памяти').fill(`confirmed ${token}`);
  await click('Закрыть карточку');
  await page.getByLabel('Текст', { exact: true }).fill('Persistent capture draft');
  await stop(); evidence.restarts++; await launch();
  assert.equal(await page.getByLabel('Текст', { exact: true }).inputValue(), 'Persistent capture draft');
  await page.getByLabel('Текст', { exact: true }).focus();
  await page.keyboard.press('Control+k');
  await page.getByLabel('Поиск по тексту, названию и тегам').fill(token);
  await page.locator(`button[data-material-id="${id}"]`).click();
  assert.equal(await page.getByLabel('Название материала').inputValue(), editedTitle);
  assert.equal(await page.getByLabel('Текст памяти').inputValue(), `confirmed ${token}`);
  await page.getByLabel('Категория').fill('Учёба');
  await page.getByLabel('Теги через запятую').fill('offline, fixture');
  await click('Сохранить описание'); await waitRevision(3);
  await click('Подтвердить в памяти'); await waitRevision(4);
  await click('Входящие'); await page.getByText(/Всё разобрано/).waitFor();
  assert.equal(await page.locator(`button[data-material-id="${id}"]`).count(), 0);
  await click('Память'); await page.locator(`button[data-material-id="${id}"]`).click();
  await page.screenshot({ path: join(output, 'memory.png') });
  evidence.checks.push('restart_capture_and_detail_drafts_metadata_confirm_inbox_memory_search_keyboard');
  await click('Главная');
  await page.getByLabel('Текст', { exact: true }).fill('URL note');
  await page.getByLabel('Ссылка (необязательно)').fill('https://example.com/article');
  await click('Сохранить локально'); await page.getByRole('complementary').waitFor();
  const urlId = await materialId();
  assert((await readFile(join(vault, `materials/${urlId}/source.md`), 'utf8')).includes('https://example.com/article'));
  const fileIds = [];
  for (const [name, content] of [['small.txt', 'offline original fixture'], ['sample.pdf', pdfWithText(pdfNeedle)], ['pixel.png', Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=', 'base64')]]) {
    const path = join(fixtureRoot, name); await writeFile(path, content);
    await click('Главная');
    await page.getByLabel('Название (необязательно)').fill(`${name} ${token}`);
    const fileId = await pickFile(path); fileIds.push(fileId);
    await click('Просмотреть сведения о файле');
    await page.getByTestId('original-info').filter({ hasText: name }).waitFor();
    const db = new DatabaseSync(join(vault, 'index.sqlite3'), { readOnly: true });
    const snapshot = JSON.parse(db.prepare('SELECT snapshot FROM materials WHERE id=?').get(fileId).snapshot); db.close();
    assert.equal(snapshot.kind, name.endsWith('.pdf') ? 'pdf' : name.endsWith('.png') ? 'image' : 'file');
    if (name.endsWith('.pdf')) assert.equal(snapshot.pdfTextStatus, 'extracted');
    assert.deepEqual(await readFile(join(vault, snapshot.originalRef)), await readFile(path));
  }
  await page.screenshot({ path: join(output, 'file.png') });
  await click('Настройки'); await page.screenshot({ path: join(output, 'settings.png') });
  await click('Проверить хранилище'); await page.getByText('Хранилище в порядке', { exact: true }).waitFor();
  const marker = join(vault, 'materials', fileIds[0], 'alpha-doctor-check.tmp');
  await writeFile(marker, 'synthetic diagnostic marker');
  await click('Проверить хранилище'); await page.getByText('Найдены проблемы', { exact: true }).waitFor();
  assert.equal(await page.getByRole('alert').count(), 0);
  await rm(marker); await click('Проверить хранилище'); await page.getByText('Хранилище в порядке', { exact: true }).waitFor();
  evidence.checks.push('live_readonly_storage_health_problem_mapping_without_paths_or_body');
  assert(cli, 'Pass Windows CLI from the same CI run as argument 3 for backup/restore verification');
  const backupParent = join(fixtureRoot, 'backup-parent'); await mkdir(backupParent, { recursive: true });
  const picker = exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-File', resolve('scripts/select-backup-folder.ps1'), '-Folder', backupParent, '-NativeProcessId', String(running.pid)], { windowsHide: true, timeout: 60000 })
    .then(() => ({ error: null }), error => ({ error }));
  await click('Создать резервную копию');
  const pickerResult = await picker; if (pickerResult.error) throw pickerResult.error;
  evidence.nativeDialog = true;
  await page.getByText(/создана и проверена/).waitFor();
  const backupName = (await readdir(backupParent)).find(name => name.startsWith('Vemi backup ')); assert(backupName, 'GUI backup directory created');
  const backupPath = join(backupParent, backupName);
  const manifest = JSON.parse(await readFile(join(backupPath, 'backup-manifest.json'), 'utf8'));
  assert.equal(manifest.backupFormat, 1); assert(manifest.entries.length > 0);
  for (const entry of manifest.entries) {
    const bytes = await readFile(join(backupPath, ...entry.path.split('/')));
    assert.equal(bytes.length, entry.bytes); assert.equal(createHash('sha256').update(bytes).digest('hex'), entry.sha256);
  }
  const restored = join(fixtureRoot, 'restored-from-gui-backup');
  await exec(cli, ['--vault', restored, 'restore', backupPath], { windowsHide: true, timeout: 120000 });
  await exec(cli, ['--vault', restored, 'doctor', '--json'], { windowsHide: true, timeout: 120000 });
  for (const entry of manifest.entries.filter(e => e.path.startsWith('materials/') || e.path.startsWith('originals/'))) {
    assert.deepEqual(await readFile(join(vault, ...entry.path.split('/'))), await readFile(join(restored, ...entry.path.split('/'))));
  }
  evidence.checks.push('native_gui_backup_manifest_hashes_cli_restore_index_rebuild_canonical_bytes_match');
  await stop(); evidence.restarts++; await launch();
  await click('Входящие');
  await page.locator(`button[data-material-id="${fileIds[0]}"]`).waitFor();
  for (const fileId of fileIds) assert.equal(await page.locator(`button[data-material-id="${fileId}"]`).count(), 1);
  await click('Поиск'); await page.getByLabel('Поиск по тексту, названию и тегам').fill('sample.pdf');
  await page.locator(`button[data-material-id="${fileIds[1]}"]`).waitFor();
  await page.getByLabel('Поиск по тексту, названию и тегам').fill(pdfNeedle);
  await page.locator(`button[data-material-id="${fileIds[1]}"]`).waitFor();
  evidence.checks.push('local_pdf_text_searches_after_restart_without_changing_original');
  await page.getByLabel('Поиск по тексту, названию и тегам').fill(token);
  await page.locator(`button[data-material-id="${id}"]`).click();
  await page.getByText('Другие действия', { exact: true }).click();
  await click('Убрать материал'); await click('Да, убрать');
  await page.locator(`button[data-material-id="${id}"]`).waitFor({ state: 'detached' });
  assert((await readFile(join(vault, `materials/${id}/source.md`), 'utf8')).includes('"deletedAt": "'));
  await page.getByLabel('Поиск по тексту, названию и тегам').fill('unfindable-query');
  await page.getByText(/Совпадений нет/).waitFor();
  await page.screenshot({ path: join(output, 'empty-search.png') });
  assert.equal(evidence.externalRequests.length, 0);
  assert.equal(await page.getByRole('alert').count(), 0);
  evidence.checks.push('soft_delete_retains_sources_offline_no_external_requests');
  evidence.success = true;
  await writeFile(join(output, 'evidence.json'), JSON.stringify(evidence, null, 2));
  console.log(JSON.stringify(evidence));
} catch (error) {
  evidence.success = false; evidence.error = error.message;
  await writeFile(join(output, 'evidence.json'), JSON.stringify(evidence, null, 2));
  // Logs stay in the local audit artifact, not stdout; fixture paths are never product logs.
  await writeFile(join(output, 'native-process.log'), childLogs);
  if (page) await page.screenshot({ path: join(output, 'failure.png') }).catch(() => {});
  throw error;
} finally { await stop(); }
