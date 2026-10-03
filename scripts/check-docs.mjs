import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { join, dirname } from 'node:path';
function docDirs(dir) {
  return [dir, ...readdirSync(dir, { withFileTypes: true })
    .filter(entry => entry.isDirectory()).flatMap(entry => docDirs(join(dir, entry.name)))];
}
for (const dir of ['.', ...docDirs('docs'), 'tools/sync-simulator']) {
  for (const name of readdirSync(dir).filter(n => n.endsWith('.md'))) {
    const path = join(dir, name);
    const text = readFileSync(path, 'utf8');
    if (!text.startsWith('# ') || /\u0000/.test(text)) throw Error(`Invalid Markdown: ${path}`);
    for (const match of text.matchAll(/\]\(([^)]+)\)/g)) {
      const target = match[1];
      if (!target.includes('://') && !target.startsWith('#') && !existsSync(join(dirname(path), target.split('#')[0]))) {
        throw Error(`Missing link ${path}: ${target}`);
      }
    }
  }
}
console.log('Markdown headings and local links checked');
