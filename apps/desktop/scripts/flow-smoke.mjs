import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const base = new URL(process.argv[2] ?? 'http://127.0.0.1:1439/flow.html');
if (base.hostname !== '127.0.0.1' || base.pathname !== '/flow.html') throw Error('Only the isolated loopback Flow harness is allowed');
const output = fileURLToPath(new URL('../../../experiments/vemi-flow/screenshots/', import.meta.url));
mkdirSync(output, { recursive: true });
// Existing headless Edge, separate temporary profile; never the installed Vemi.
const browser = await chromium.launch({ channel: 'msedge', headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1100, height: 900 }, locale: 'ru-RU' });
  const external = [];
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    return ['http:', 'https:'].includes(url.protocol) && url.hostname !== '127.0.0.1' ? route.abort() : route.continue();
  });
  page.on('request', request => {
    const url = new URL(request.url());
    if (['http:', 'https:', 'ws:', 'wss:'].includes(url.protocol) && url.hostname !== '127.0.0.1') external.push(request.url());
  });
  await page.goto(base.href);
  await page.getByLabel('Синтетический исход сохранения').selectOption('slow-success');
  await page.getByRole('button', { name: 'Записать мысль' }).click();
  const input = page.getByLabel('Мысль или ссылка');
  if (!(await input.evaluate(node => node === document.activeElement))) throw Error('Initial focus missing');
  await input.fill('Встреча с командой\nОбсудить прототип и вопросы к пятнице.');
  const save = page.getByRole('button', { name: 'Сохранить текст', exact: true });
  await save.focus(); await page.keyboard.press('Tab');
  if (!(await page.getByRole('button', { name: 'Закрыть быстрый захват' }).evaluate(node => node === document.activeElement))) throw Error('Focus escaped dialog');
  await page.keyboard.press('Shift+Tab');
  if (!(await save.evaluate(node => node === document.activeElement))) throw Error('Reverse focus trap missing');
  await page.screenshot({ path: `${output}/capture-light-desktop.png` });
  await save.click();
  if (!(await input.evaluate(node => node === document.activeElement))) throw Error('Pending lost focus after button Save');
  await page.keyboard.press('Tab');
  if (!(await page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]')))) throw Error('Pending Tab escaped dialog');
  await page.getByRole('heading', { name: 'Сохранено во входящие' }).waitFor();
  await page.screenshot({ path: `${output}/capture-success.png` });
  await page.getByRole('button', { name: 'Закрыть быстрый захват' }).click();
  await page.getByRole('button', { name: 'Открыть палитру' }).click();
  await page.getByLabel('Поиск материалов').fill('Встреча');
  await page.getByLabel('Поиск материалов').press('Enter');
  await page.getByRole('heading', { name: 'Результаты поиска' }).waitFor();
  await page.screenshot({ path: `${output}/palette-light.png` });
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Тема: светлая' }).click();
  await page.setViewportSize({ width: 360, height: 800 });
  await page.getByRole('button', { name: 'Записать мысль' }).click();
  await page.getByRole('button', { name: 'Ещё мысль' }).click();
  await page.getByLabel('Мысль или ссылка').fill('Ещё одна мысль для клавиатурной проверки');
  await page.keyboard.press('Control+Enter');
  await page.getByRole('heading', { name: 'Сохранено во входящие' }).waitFor();
  await page.getByRole('button', { name: 'Ещё мысль' }).click();
  await page.getByLabel('Мысль или ссылка').fill('https://example.com/отчёт');
  await page.getByRole('radio', { name: 'Ссылка', exact: true }).check();
  if (await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)) throw Error('Mobile horizontal overflow');
  await page.screenshot({ path: `${output}/capture-dark-mobile.png` });
  await page.keyboard.press('Escape');
  await page.getByLabel('Синтетический исход сохранения').selectOption('lost-response');
  await page.getByRole('button', { name: 'Записать мысль' }).click();
  await page.getByRole('button', { name: 'Сохранить ссылку', exact: true }).click();
  await page.getByRole('heading', { name: 'Материал мог сохраниться' }).waitFor();
  await page.screenshot({ path: `${output}/capture-uncertain-mobile.png` });
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Записать мысль' }).click();
  await page.getByRole('heading', { name: 'Материал мог сохраниться' }).waitFor();
  if (await page.getByRole('button', { name: 'Сохранить ссылку', exact: true }).count()) throw Error('Uncertain retry was offered directly');
  // This Windows host injects an antivirus script into Edge. It is blocked by
  // the test route too; never allow it through or confuse it with app traffic.
  const environmental = external.filter(url => new URL(url).hostname.endsWith('.scr.kaspersky-labs.com'));
  if (external.length !== environmental.length) throw Error(`Unexpected prototype external requests (blocked): ${external.length - environmental.length}`);
  console.log(`PASS: synthetic capture, pending focus/Tab, search, mobile/dark, lost-response remount; external network blocked (antivirus injection attempts: ${environmental.length})`);
} finally { await browser.close(); }
