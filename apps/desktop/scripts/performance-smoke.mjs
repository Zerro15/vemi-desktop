// Windows-only real WebView2/Tauri timing harness. It uses existing synthetic Vaults.
import { chromium } from 'playwright';
import { spawn } from 'node:child_process';
import { createServer } from 'node:net';
import { mkdir, writeFile } from 'node:fs/promises';
import { dirname, resolve, join } from 'node:path';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';

if (process.platform !== 'win32') throw Error('Native performance harness requires Windows/WebView2');
const executable = resolve(process.argv[2] ?? 'src-tauri/target/debug/vemi-desktop.exe');
const fixturesRoot = resolve(process.argv[3] ?? '');
const output = resolve(process.argv[4] ?? 'performance-smoke-results.json');
const repeats = Number(process.argv[5] ?? 5);
const scenario = process.argv[6] ?? 'full';
const counts = (process.env.VEMI_PERF_COUNTS ?? '100,1000,10000').split(',').map(Number);
if (!process.argv[3] || !Number.isInteger(repeats) || repeats < 1 || repeats > 5 ||
    !['full', 'search-submit'].includes(scenario) || counts.some(count => ![100, 1000, 10000].includes(count))) {
  throw Error('Pass fixtures root, 1..5 repetitions, valid counts and optionally search-submit');
}
const observations = [];
let child;
let browser;
let page;
let logs = '';

const elapsed = (start) => Number((performance.now() - start).toFixed(2));
async function launch(vault) {
  const server = createServer();
  await new Promise(resolveListen => server.listen(0, '127.0.0.1', resolveListen));
  const port = server.address().port;
  await new Promise(resolveClose => server.close(resolveClose));
  const start = performance.now();
  child = spawn(executable, [], { windowsHide: true, env: { ...process.env, VEMI_SMOKE_VAULT: vault,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1 --disable-background-networking --disable-component-update --disable-sync --no-first-run` }, stdio: ['ignore', 'pipe', 'pipe'] });
  child.stdout.on('data', chunk => { logs += chunk.toString(); });
  child.stderr.on('data', chunk => { logs += chunk.toString(); });
  let connectionError = '';
  for (let attempt = 0; attempt < 120; attempt++) {
    if (child.exitCode !== null) throw Error(`Desktop exited (${child.exitCode}): ${logs.slice(-2000)}`);
    try { browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`); break; }
    catch (error) { connectionError = String(error); await new Promise(resolveSleep => setTimeout(resolveSleep, 500)); }
  }
  assert(browser, `WebView2 CDP endpoint is unavailable: ${connectionError}; process logs: ${logs.slice(-2000)}`);
  const context = browser.contexts()[0];
  page = context.pages()[0];
  assert(page, 'Tauri WebView page is unavailable');
  page.setDefaultTimeout(120_000);
  await context.route('**/*', route => {
    const url = new URL(route.request().url());
    if (['tauri:', 'ipc:', 'data:', 'blob:'].includes(url.protocol) || ['tauri.localhost', 'ipc.localhost'].includes(url.hostname)) return route.continue();
    return route.abort('internetdisconnected');
  });
  await page.getByRole('heading', { name: 'Главная', exact: true }).waitFor();
  const startupMs = elapsed(start);
  const vaultStart = performance.now();
  await page.getByRole('region', { name: 'Список материалов' }).waitFor({ state: 'visible' });
  await page.locator('section[aria-label="Список материалов"][aria-busy="false"]').waitFor();
  if (scenario === 'search-submit') await page.locator('button.card').first().waitFor();
  return { startupMs, initialVaultReadyMs: elapsed(vaultStart) };
}

async function stop() {
  const currentBrowser = browser;
  const currentChild = child;
  browser = null;
  child = null;
  if (currentBrowser) await currentBrowser.close().catch(() => {});
  if (currentChild && currentChild.exitCode === null) {
    const exited = new Promise(resolveExit => currentChild.once('exit', resolveExit));
    currentChild.kill();
    await Promise.race([exited, new Promise(resolveDelay => setTimeout(resolveDelay, 10_000))]);
  }
  await new Promise(resolveDelay => setTimeout(resolveDelay, 500));
}

async function timeNavigation(name) {
  const start = performance.now();
  await page.getByRole('button', { name, exact: true }).click();
  await page.locator('section[aria-label="Список материалов"][aria-busy="false"]').waitFor();
  return elapsed(start);
}

async function timeSubmittedSearch(count) {
  await page.getByRole('button', { name: 'Поиск', exact: true }).click();
  const input = page.getByRole('textbox', { name: 'Поиск по тексту, названию и тегам' });
  const query = `Fixture ${count - 1}`;
  const requests = [];
  const trackRequest = request => {
    if (request.method() !== 'POST' || !request.url().endsWith('/vemi_command')) return;
    const command = request.postDataJSON()?.request;
    if (command?.command === 'search_materials' && command.payload.query === query) requests.push(request);
  };
  page.on('request', trackRequest);
  await input.evaluate(async (element, title) => {
    const list = document.querySelector('section[aria-label="Список материалов"]');
    const observer = new MutationObserver(() => {
      const titles = list.querySelectorAll('button.card strong');
      if ([...titles].some(result => result.textContent === title)) {
        element.dataset.perfResult = String(performance.now());
        observer.disconnect();
      }
    });
    observer.observe(list, { childList: true, subtree: true });
    element.focus();
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setValue.call(element, title);
    element.dataset.perfInput = String(performance.now());
    element.dispatchEvent(new InputEvent('input', { bubbles: true, data: title, inputType: 'insertText' }));
    // Give React a task boundary to render the query before submitting the form.
    await new Promise(resolveTask => setTimeout(resolveTask, 0));
    element.dataset.perfSubmit = String(performance.now());
    element.form.requestSubmit();
  }, query);
  await page.locator('button.card').getByText(query, { exact: true }).waitFor();
  const { inputToSubmitMs, submittedSearchMs, focused } = await input.evaluate(element => ({
    inputToSubmitMs: Number(element.dataset.perfSubmit) - Number(element.dataset.perfInput),
    submittedSearchMs: Number(element.dataset.perfResult) - Number(element.dataset.perfSubmit),
    focused: element === document.activeElement,
  }));
  assert(inputToSubmitMs >= 0 && inputToSubmitMs < 200, `Search submission missed the debounce window (${inputToSubmitMs} ms)`);
  assert(submittedSearchMs >= 0, 'Missing result DOM observation');
  assert(focused, 'Search lost input focus');
  // Fast searches can render before the baseline debounce timer issues its duplicate IPC.
  await new Promise(resolveDelay => setTimeout(resolveDelay, 250));
  await page.locator('section[aria-label="Список материалов"][aria-busy="false"]').waitFor();
  page.off('request', trackRequest);
  const searchIpcMs = requests.map(request => request.timing().responseEnd).filter(ms => ms >= 0);
  return { submittedSearchMs, inputToSubmitMs, searchIpcMs, searchIpcRequests: requests.length || null };
}

try {
  for (const count of counts) {
    for (let repeat = 1; repeat <= repeats; repeat++) {
      const fixture = scenario === 'search-submit' ? 1 : repeat;
      const vault = join(fixturesRoot, `n${count}-r${fixture}`, 'vault');
      console.error(`UI timing sample count=${count} repeat=${repeat}`);
      const first = await launch(vault);
      if (scenario === 'search-submit') {
        observations.push({ materials: count, repeat, ...first, ...await timeSubmittedSearch(count) });
        await stop();
        continue;
      }
      const inboxMs = await timeNavigation('Входящие');
      await page.getByRole('button', { name: 'Поиск', exact: true }).click();
      const searchStart = performance.now();
      await page.getByLabel('Поиск по тексту, названию и тегам').fill('Fixture');
      const textCard = page.locator('button.card').filter({ hasText: 'Текст' }).first();
      await textCard.waitFor({ state: 'visible' });
      const searchMs = elapsed(searchStart);
      const memorySwitchMs = await timeNavigation('Память');
      await page.getByRole('button', { name: 'Поиск', exact: true }).click();
      await page.locator('button.card').filter({ hasText: 'Текст' }).first().waitFor({ state: 'visible' });
      const cardStart = performance.now();
      await page.locator('button.card').filter({ hasText: 'Текст' }).first().click();
      await page.getByRole('region', { name: 'Редактор заметки' }).waitFor();
      await page.getByTestId('markdown-editor').waitFor();
      const cardOpenMs = elapsed(cardStart);

      const editor = page.getByTestId('markdown-editor');
      const text = `Performance synthetic edit ${count}-${repeat}-${randomUUID()}`;
      const editStart = performance.now();
      await editor.fill(text);
      const inputToDomMs = elapsed(editStart);
      const previewStart = performance.now();
      await page.getByRole('button', { name: 'Предпросмотр', exact: true }).click();
      await page.getByTestId('markdown-preview').getByText(text, { exact: true }).waitFor();
      const previewMs = elapsed(previewStart);
      const saveStart = editStart;
      const editorStatus = page.getByRole('region', { name: 'Редактор заметки' }).getByRole('status');
      await editorStatus.filter({ hasText: /Есть изменения|Сохраняется/ }).waitFor();
      await editorStatus.filter({ hasText: 'Сохранено' }).waitFor();
      const autosaveMs = elapsed(saveStart);
      observations.push({ materials: count, repeat, ...first, inboxSwitchMs: inboxMs, searchMs, cardOpenMs, inputToDomMs, previewMs, autosaveMs, memorySwitchMs });
      await stop();
      const restarted = await launch(vault);
      observations[observations.length - 1].restartToReadyMs = restarted.startupMs + restarted.initialVaultReadyMs;
      await stop();
    }
  }

  const metrics = scenario === 'search-submit'
    ? ['startupMs', 'initialVaultReadyMs', 'submittedSearchMs', 'inputToSubmitMs']
    : ['startupMs', 'initialVaultReadyMs', 'inboxSwitchMs', 'searchMs', 'cardOpenMs', 'inputToDomMs', 'previewMs', 'autosaveMs', 'memorySwitchMs', 'restartToReadyMs'];
  const summary = [];
  for (const count of counts) {
    const selected = observations.filter(item => item.materials === count);
    const values = {};
    for (const metric of metrics) {
      const sorted = selected.map(item => item[metric]).sort((a, b) => a - b);
      values[metric] = { p50: sorted[Math.floor((sorted.length - 1) * 0.5)], p95: sorted[Math.ceil(0.95 * sorted.length) - 1], samples: sorted };
    }
    summary.push({ materials: count, repetitions: selected.length, metrics: values });
  }
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, JSON.stringify({ generatedAtUtc: new Date().toISOString(), platform: process.platform, scenario, method: 'Real Windows Tauri/WebView2 UI; synthetic fixture per sample; UI wall times include IPC and rendering; nearest-rank p95; no external network.', observations, summary }, null, 2));
  console.log(JSON.stringify({ output, summary }));
} catch (error) {
  await stop();
  const message = String(error).replaceAll(process.cwd(), '<WORKTREE>');
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, JSON.stringify({
    generatedAtUtc: new Date().toISOString(),
    platform: process.platform,
    scenario,
    method: 'Real Windows Tauri/WebView2 UI; partial run; UI wall times include IPC and rendering; no external network.',
    status: 'incomplete',
    error: message.split('\n')[0],
    observations,
  }, null, 2));
  console.error(message);
  process.exitCode = 1;
} finally {
  await stop();
}
