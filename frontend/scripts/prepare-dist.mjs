import { mkdir, readFile, writeFile, copyFile, cp } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';

const root = resolve(process.cwd());
const dist = resolve(root, 'dist');
const design = await readFile(resolve(root, 'index.html'), 'utf8');
const marker = '</body>';
const at = design.lastIndexOf(marker);
if (at < 0) throw new Error('index.html has no closing body tag');
const page = design;
await mkdir(dist, { recursive: true });
const inline = page.match(/<script>([\s\S]*?)<\/script>/);
if (!inline) throw new Error('index.html has no inline script');
await writeFile(resolve(dist, 'app.js'), inline[1]);
await writeFile(resolve(dist, 'index.html'), page.replace(inline[0], () => '<script src="./app.js"></script>'));
// The manifest LwLaF reads when the desktop runs on it instead of Tauri.
await writeFile(resolve(dist, 'lwlaf.json'), JSON.stringify({ id: 'dev.cascade.desktop', name: 'Cascade', version: '1.7.0', entry: 'index.html', window: { title: 'Cascade', width: 1440, height: 920, min_width: 720, min_height: 480, resizable: true, decorations: false }, permissions: ['extensions'] }, null, 2) + '\n');
await copyFile(resolve(root, 'i18n.js'), resolve(dist, 'i18n.js'));
for (const name of ['winbar.html', 'winbar.css', 'winbar.js', 'winctl.js', 'apps.js']) await copyFile(resolve(root, name), resolve(dist, name));
await copyFile(resolve(root, 'bridge.js'), resolve(dist, 'bridge.js'));
await copyFile(resolve(root, 'extras.js'), resolve(dist, 'extras.js'));
await copyFile(resolve(root, 'settings.js'), resolve(dist, 'settings.js'));
await copyFile(resolve(root, 'prefs.js'), resolve(dist, 'prefs.js'));
await copyFile(resolve(root, 'commands.js'), resolve(dist, 'commands.js'));
await copyFile(resolve(root, 'widgets.js'), resolve(dist, 'widgets.js'));
await copyFile(resolve(root, 'charts.js'), resolve(dist, 'charts.js'));
await copyFile(resolve(root, 'genui.js'), resolve(dist, 'genui.js'));
await copyFile(resolve(root, 'projects.js'), resolve(dist, 'projects.js'));
await copyFile(resolve(root, 'qol.js'), resolve(dist, 'qol.js'));
await copyFile(resolve(root, 'video.js'), resolve(dist, 'video.js'));
await copyFile(resolve(root, 'meshes.js'), resolve(dist, 'meshes.js'));
await copyFile(resolve(root, 'artifacts.js'), resolve(dist, 'artifacts.js'));
await copyFile(resolve(root, 'gallery.js'), resolve(dist, 'gallery.js'));
await copyFile(resolve(root, 'theme.js'), resolve(dist, 'theme.js'));
await copyFile(resolve(root, 'shell.js'), resolve(dist, 'shell.js'));
await copyFile(resolve(root, 'studio.js'), resolve(dist, 'studio.js'));
await copyFile(resolve(root, 'more.js'), resolve(dist, 'more.js'));
await copyFile(resolve(root, 'setui.js'), resolve(dist, 'setui.js'));
await copyFile(resolve(root, 'frame.js'), resolve(dist, 'frame.js'));
await copyFile(resolve(root, 'heatmap.js'), resolve(dist, 'heatmap.js'));
await copyFile(resolve(root, 'restore.js'), resolve(dist, 'restore.js'));
await copyFile(resolve(root, 'chats.js'), resolve(dist, 'chats.js'));
await copyFile(resolve(root, 'wallet.js'), resolve(dist, 'wallet.js'));
await copyFile(resolve(root, 'mobile.js'), resolve(dist, 'mobile.js'));
await mkdir(resolve(dist, 'fonts'), { recursive: true });
for (const f of ['cascade-sans.woff2', 'cascade-sans.woff2', 'cascade-grotesk.woff2', 'cascade-mono.woff2']) await copyFile(resolve(root, 'fonts', f), resolve(dist, 'fonts', f));
await copyFile(resolve(root, 'lazy.js'), resolve(dist, 'lazy.js'));
// The terminal emulator is the IDE's own, shared rather than copied in the source tree. The IDE is beside this folder in
// the monorepo and a sibling repository (Ide) after the split.
//
// The page's one inline script is written out as `app.js`, because the content policy (`script-src 'self'`) does not let an inline script run.
const ide = [resolve(root, '..', 'ide', 'ui'), resolve(root, '..', '..', 'Ide', 'frontend')].find(existsSync);
if (!ide) throw new Error('the IDE interface is missing: clone the Ide repository beside this one');
await copyFile(resolve(ide, 'cascade-term', 'term.js'), resolve(dist, 'cascade-term.js'));
await mkdir(resolve(dist, 'icons'), { recursive: true });
await copyFile(resolve(root, 'icons', 'cascade.png'), resolve(dist, 'icons', 'cascade.png'));
const repos = resolve(root, '..', '..');
const apps = { git: ['Git', 'app', 'ui'], minis: ['Minis', 'app', 'ui'], scade: ['Scade', 'app', 'ui'], ide: ['Ide', 'frontend'], studio: ['Studio', 'app', 'ui'] };
for (const [name, parts] of Object.entries(apps)) {
  const from = resolve(repos, ...parts);
  if (!existsSync(from)) continue;
  const to = resolve(dist, 'apps', name);
  await cp(from, to, { recursive: true });
  const html = await readFile(resolve(to, 'index.html'), 'utf8');
  await writeFile(resolve(to, 'index.html'), html.replace(/<head>/i, '<head>\n<script src="embed.js"></script>'));
  await copyFile(resolve(root, 'embed.js'), resolve(to, 'embed.js'));
}
