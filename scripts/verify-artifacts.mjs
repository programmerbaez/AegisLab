import { createHash } from 'node:crypto';
import console from 'node:console';
import { createReadStream } from 'node:fs';
import { readdir, lstat, mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const mode = process.argv[2];
const arg = process.argv[3];
if (!['--write', '--verify'].includes(mode) || !arg || process.argv.length !== 4) {
  console.error('Usage: node scripts/verify-artifacts.mjs --write|--verify <artifact-directory>');
  process.exit(2);
}
const dir = path.resolve(arg);
if (dir !== root && !dir.startsWith(root + path.sep)) throw new Error(`Artifact directory must be inside repository: ${dir}`);
const match = dir.match(/[\\/]release[\\/](macos|windows)[\\/](intel|arm64|x64|aarch64)$/);
if (!match) throw new Error(`Expected release/{macos|windows}/{intel|arm64|x64}: ${dir}`);
const platform = match[1];
const arch = match[2] === 'aarch64' ? 'arm64' : match[2];
const checksumDir = path.join(root, 'release', 'checksums');
const checksumFile = path.join(checksumDir, `SHA256SUMS-${platform}-${arch}.txt`);
const entries = await readdir(dir, { withFileTypes: true });
const files = [];
async function walk(current) {
  for (const entry of await readdir(current, { withFileTypes: true })) {
    const file = path.join(current, entry.name);
    if (entry.isSymbolicLink()) throw new Error(`Refusing symlink artifact: ${file}`);
    if (entry.isDirectory()) await walk(file);
    else if ((await lstat(file)).isFile() && !entry.name.endsWith('.sha256')) files.push(file);
  }
}
if (!entries.length) throw new Error(`No artifacts found: ${dir}`);
await walk(dir);
if (!files.length) throw new Error(`No regular files found: ${dir}`);
files.sort();
const lines = [];
for (const file of files) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  lines.push(`${hash.digest('hex')}  ${path.relative(root, file).split(path.sep).join('/')}`);
}
if (mode === '--write') {
  await mkdir(checksumDir, { recursive: true });
  await writeFile(checksumFile, `${lines.join('\n')}\n`);
  console.log(`Wrote ${lines.length} checksum(s): ${checksumFile}`);
} else {
  const actual = await readFile(checksumFile, 'utf8').catch(() => { throw new Error(`Checksum file missing: ${checksumFile}`); });
  if (actual !== `${lines.join('\n')}\n`) throw new Error(`Checksum verification failed: ${checksumFile}`);
  console.log(`Verified ${files.length} regular artifact file(s) against ${checksumFile}`);
}
