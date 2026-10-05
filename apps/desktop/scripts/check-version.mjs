import { readFile } from 'node:fs/promises';

const packageInfo = JSON.parse(await readFile(new URL('../package.json', import.meta.url), 'utf8'));
const tauriConfig = JSON.parse(await readFile(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'));
const cargoManifest = await readFile(new URL('../src-tauri/Cargo.toml', import.meta.url), 'utf8');
const packageSection = cargoManifest.split(/^\[workspace\]/m, 1)[0];
const cargoVersion = packageSection.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
const versions = { npm: packageInfo.version, tauri: tauriConfig.version, cargo: cargoVersion };
if (!cargoVersion || new Set(Object.values(versions)).size !== 1 || !/^\d+\.\d+\.\d+-\d+$/.test(packageInfo.version)) {
  throw new Error(`Vemi Alpha versions must match and use X.Y.Z-N (numeric MSI prerelease): ${JSON.stringify(versions)}`);
}
console.log(`Vemi Alpha version verified: ${packageInfo.version}`);
