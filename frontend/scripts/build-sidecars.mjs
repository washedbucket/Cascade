// Builds Cascade Studio and Cascade IDE in release mode and puts them where the installer picks them up as sidecars
// (src-tauri/binaries/<name>-<target triple>), so one `npm run bundle` ships all three programs together.

import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const triple = execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: (.+)$/m)[1].trim();
const ext = process.platform === 'win32' ? '.exe' : '';
const out = resolve(root, 'frontend', 'src-tauri', 'binaries');
mkdirSync(out, { recursive: true });
for (const [name, pack, folder] of [['cascade-studio', 'cascade-studio-app', 'Studio'], ['cascade-ide', 'cascade-ide', 'Ide']]) {
  const cwd = resolve(root, '..', folder);
  execFileSync('cargo', ['build', '--release', '-p', pack], { cwd, stdio: 'inherit' });
  const target = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd, encoding: 'utf8', maxBuffer: 1 << 26 })).target_directory;
  copyFileSync(resolve(target, 'release', name + ext), resolve(out, `${name}-${triple}${ext}`));
}
console.log(`sidecars ready for ${triple}`);
