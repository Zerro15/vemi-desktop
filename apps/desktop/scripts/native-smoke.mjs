// Windows native E2E: real React/WebView2 → invoke → Rust → files/SQLite; no mock backend.
import { chromium } from 'playwright';
import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { mkdir, readFile, writeFile, stat } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { createServer } from 'node:net';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';

if (process.platform !== 'win32') throw Error('Native smoke requires Windows/WebView2');
const executable = resolve(process.argv[2] ?? 'src-tauri/target/debug/vemi-desktop.exe');
const output = resolve(process.env.VEMI_SMOKE_OUTPUT ?? 'native-smoke-output');
const fixtureRoot = join(output, `fixtures-${randomUUID()}`);
const vault = join(fixtureRoot, 'vault');
await mkdir(fixtureRoot, { recursive: true });
const original = join(fixtureRoot, 'small.txt');
await writeFile(original, 'offline original fixture');
const token = `offline-${randomUUID().slice(0, 8)}`;
const title = `Material ${token}`;
const editedTitle = `Edited ${token}`;
const exec = promisify(execFile);
const evidence = { checks: [], externalRequests: [], restarts: 0, nativeDialog: false, mockBackend: false };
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
async function materialId() {
  const text = await page.getByTestId('material-identity').innerText();
  const id = text.match(/[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}/)?.[0];
  assert(id, 'Material UUID visible in actual UI'); return id;
}
async function waitRevision(revision) {
  await page.getByTestId('material-identity').filter({ hasText: `revision ${revision}` }).waitFor();
}
try {
  await launch();
  await page.getByLabel('Название', { exact: true }).fill(title);
  await page.getByLabel('Текст', { exact: true }).fill(`source ${token}`);
  await click('Сохранить локально');
  await page.getByRole('complementary', { name: 'Материал' }).waitFor();
  const id = await materialId();
  assert((await readFile(join(vault, `materials/${id}/source.md`), 'utf8')).endsWith(`source ${token}`));
  evidence.checks.push('react_ipc_rust_capture_markdown_sqlite');
  await page.screenshot({ path: join(output, 'capture.png') });
  await stop(); evidence.restarts++; await launch();
  await click('Поиск'); await page.getByLabel('Поиск по тексту и metadata').fill(token); await click('Найти');
  await page.locator(`[data-material-id="${id}"]`).click();
  await page.getByLabel('Название материала').fill(editedTitle);
  await page.getByLabel('Категория').fill('Local');
  await page.getByLabel('Теги через запятую').fill('offline, fixture');
  await click('Сохранить metadata'); await waitRevision(2);
  await page.getByLabel('Текст памяти').fill(`confirmed ${token}`);
  await page.getByLabel('Название действия (необязательно)').fill('Review local material');
  await click('Подтвердить Memory'); await waitRevision(3);
  await click('Повторить локальный анализ'); await waitRevision(4);
  assert.equal(await page.getByLabel('Текст памяти').inputValue(), `confirmed ${token}`);
  const doc = await readFile(join(vault, `materials/${id}/source.md`), 'utf8');
  assert(doc.includes(`confirmed ${token}`)); assert(doc.endsWith(`source ${token}`));
  evidence.checks.push('restart_fts_open_metadata_confirm_memory_preserved_by_noop');
  await page.getByLabel('Название материала').fill('Unsaved title');
  await page.getByLabel('Текст памяти').fill('Unsaved memory');
  await click('Повторить локальный анализ'); await waitRevision(5);
  assert.equal(await page.getByLabel('Название материала').inputValue(), 'Unsaved title');
  assert.equal(await page.getByLabel('Текст памяти').inputValue(), 'Unsaved memory');
  await click('Обновить данные');
  await page.waitForFunction(expected => document.querySelector('aside input')?.value === expected, editedTitle);
  assert.equal(await page.getByLabel('Название материала').inputValue(), editedTitle);
  evidence.checks.push('reanalysis_preserves_unsaved_drafts_explicit_reload_restores_saved_data');
  await page.screenshot({ path: join(output, 'memory.png') });
  await click('Главная');
  await page.getByLabel('Название', { exact: true }).fill(`File ${token}`);
  // A real Windows OS dialog, selected with UI Automation. No test capture-path command.
  const dialog = exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-File', resolve('scripts/select-fixture.ps1'), '-Fixture', original, '-NativeProcessId', String(running.pid)], { windowsHide: true, timeout: 45000 })
    .then(() => ({ error: null }), error => ({ error }));
  await click('Добавить файл');
  const dialogResult = await dialog;
  if (dialogResult.error) throw dialogResult.error;
  evidence.nativeDialog = true;
  await page.getByRole('heading', { name: `File ${token}`, exact: true }).waitFor();
  const fileId = await materialId();
  await click('Проверить оригинал');
  await page.getByTestId('original-info').filter({ hasText: 'offline original fixture' }).waitFor();
  await stop(); evidence.restarts++; await launch();
  await click('Входящие'); await page.locator(`[data-material-id="${fileId}"]`).click();
  await click('Проверить оригинал'); await page.getByTestId('original-info').filter({ hasText: 'offline original fixture' }).waitFor();
  await page.screenshot({ path: join(output, 'file.png') });
  assert.equal(await readFile(original, 'utf8'), 'offline original fixture');
  evidence.checks.push('native_file_copy_restart_original_access');
  await page.locator(`[data-material-id="${id}"]`).click(); await click('Удалить Material');
  await page.locator(`[data-material-id="${id}"]`).waitFor({ state: 'detached' });
  await click('Поиск'); await page.getByLabel('Поиск по тексту и metadata').fill(`source ${token}`); await click('Найти');
  await page.getByText('Пока ничего нет.', { exact: true }).waitFor();
  const tombstone = await readFile(join(vault, `materials/${id}/source.md`), 'utf8');
  assert(tombstone.includes('"deletedAt": "')); assert((await stat(original)).isFile());
  const db = new DatabaseSync(join(vault, 'index.sqlite3'), { readOnly: true });
  const textRow = db.prepare('SELECT snapshot,deleted_at FROM materials WHERE id=?').get(id);
  assert(textRow.deleted_at); assert.equal(JSON.parse(textRow.snapshot).policy.cloudAiAllowed, false);
  const binary = JSON.parse(db.prepare('SELECT snapshot FROM materials WHERE id=?').get(fileId).snapshot);
  assert(!JSON.stringify(binary).includes('offline original fixture'));
  assert((await stat(join(vault, binary.originalRef))).isFile()); db.close();
  evidence.checks.push('soft_delete_retains_sources_hides_search_binary_not_sql_blob_local_only');
  assert.equal(evidence.externalRequests.length, 0, 'Application attempted external network access');
  assert.equal(await page.getByRole('alert').count(), 0, 'Unexpected operation error');
  evidence.checks.push('offline_all_external_network_blocked');
  await page.screenshot({ path: join(output, 'deleted.png') });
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
