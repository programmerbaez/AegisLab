import { readFile, mkdir, rename, writeFile, lstat, unlink } from 'node:fs/promises';
import console from 'node:console';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const index = process.argv.indexOf('--out');
if (index < 0 || !process.argv[index + 1]) {
  console.error('Usage: node scripts/collect-licenses.mjs --out <notice-file>');
  process.exit(2);
}
const out = path.resolve(process.argv[index + 1]);
if (out !== root && !out.startsWith(root + path.sep)) throw new Error(`Output must be inside repository: ${out}`);
const records = [];
async function json(file) {
  try { return JSON.parse(await readFile(path.join(root, file), 'utf8')); } catch { return null; }
}
const packageLock = await json('package-lock.json');
for (const [name, data] of Object.entries(packageLock?.packages ?? {})) {
  if (!name || !name.startsWith('node_modules/')) continue;
  const license = typeof data.license === 'string' ? data.license : null;
  if (license) records.push(`${name.slice('node_modules/'.length)} — ${license}`);
}
const metadata = spawnSync('cargo', ['metadata', '--locked', '--format-version', '1'], {
  cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
});
if (metadata.error || metadata.status !== 0) {
  throw new Error(`cargo metadata --locked failed: ${metadata.error?.message ?? metadata.stderr.trim()}`);
}
const cargoPackages = JSON.parse(metadata.stdout).packages;
if (!records.length && !cargoPackages.length) throw new Error('No lockfile package metadata found; refusing to emit an empty notice.');
const licenseText = await readFile(path.join(root, 'LICENSE'), 'utf8').catch(() => '');
if (!licenseText) throw new Error('Root LICENSE file is missing or empty.');
const cargoRecords = cargoPackages
  .map(pkg => `${pkg.name} ${pkg.version} — ${pkg.license ?? 'license field not declared'}`)
  .sort((a, b) => a.localeCompare(b));
const lines = [
  'AegisLab third-party license metadata',
  '',
  'Declared metadata inventory; incomplete and not legal advice. It does not collect dependency',
  'license texts or guarantee every native component is represented. Values come from Node',
  'lockfile metadata and Cargo registry/package metadata; verify licenses and texts upstream.',
  '',
  'Root project LICENSE text:',
  licenseText,
  '',
  'JavaScript packages (declared metadata):',
  ...(records.sort().length ? records.sort() : ['No package license values were present in package-lock.json.']),
  '',
  'Rust packages (cargo metadata license fields):',
  ...cargoRecords,
  '',
];
await mkdir(path.dirname(out), { recursive: true });
try {
  const existing = await lstat(out);
  if (!existing.isFile() || existing.isSymbolicLink()) throw new Error(`Refusing non-regular notice destination: ${out}`);
} catch (error) {
  if (error.code !== 'ENOENT') throw error;
}
const temp = `${out}.${process.pid}.tmp`;
try {
  await writeFile(temp, lines.join('\n'), { flag: 'wx' });
  await rename(temp, out);
} catch (error) {
  await unlink(temp).catch(() => {});
  throw error;
}
console.log(`Wrote ${records.length} JavaScript and ${cargoPackages.length} Rust metadata records plus root LICENSE text to ${out}`);
