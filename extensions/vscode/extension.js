const vscode = require('vscode');
// `http` and not `fetch`: Cascade refuses requests carrying the headers a browser adds, and fetch adds them.
const http = require('http');
const fs = require('fs');

function ask(port, key, model, prompt) {
  const body = JSON.stringify({ model, messages: [{ role: 'user', content: prompt }] });
  return new Promise((resolve, reject) => {
    const request = http.request(
      { host: '127.0.0.1', port, path: '/v1/chat/completions', method: 'POST', headers: { authorization: `Bearer ${key}`, 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) } },
      (response) => {
        const chunks = [];
        response.on('data', (chunk) => chunks.push(chunk));
        response.on('end', () => {
          try {
            const reply = JSON.parse(Buffer.concat(chunks).toString('utf8'));
            if (response.statusCode !== 200) reject(new Error(reply.error?.message ?? `status ${response.statusCode}`));
            else resolve(reply.choices[0].message.content ?? '');
          } catch (error) {
            reject(error);
          }
        });
      },
    );
    request.setTimeout(600000, () => request.destroy(new Error('Cascade took too long to answer')));
    request.on('error', reject);
    request.end(body);
  });
}

async function apiKey(secrets) {
  let key = await secrets.get('cascade.apiKey');
  if (!key) {
    key = await vscode.window.showInputBox({ prompt: 'Cascade API key', password: true, ignoreFocusOut: true });
    if (key) await secrets.store('cascade.apiKey', key);
  }
  return key;
}

let panel;

// Cascade itself (the WebAssembly app in app/, see ../build.py) as an editor tab.
function openCascade(context) {
  if (panel) return panel.reveal();
  const root = vscode.Uri.joinPath(context.extensionUri, 'app');
  const index = vscode.Uri.joinPath(root, 'index.html');
  if (!fs.existsSync(index.fsPath)) return vscode.window.showErrorMessage('Cascade: the app is not in this build (run extensions/build.py before packaging).');
  panel = vscode.window.createWebviewPanel('cascade', 'Cascade', vscode.ViewColumn.Active, { enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [root] });
  panel.onDidDispose(() => (panel = undefined), null, context.subscriptions);
  const own = panel.webview.cspSource;
  const policy = [
    `default-src ${own}`,
    `script-src ${own} 'wasm-unsafe-eval'`,
    `style-src ${own} 'unsafe-inline'`,
    `img-src ${own} data: blob: https:`,
    `font-src ${own} data:`,
    `media-src ${own} data: blob:`,
    `connect-src ${own} data: blob: https: http://127.0.0.1:* http://localhost:*`,
    `worker-src ${own} blob:`,
    `frame-src ${own} blob:`,
  ].join('; ');
  const head = `<head>\n<base href="${panel.webview.asWebviewUri(root)}/">\n<meta http-equiv="Content-Security-Policy" content="${policy}">`;
  panel.webview.html = fs.readFileSync(index.fsPath, 'utf8').replace('<head>', () => head);
}

function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand('cascade.open', () => openCascade(context)),
    vscode.commands.registerCommand('cascade.ask', async () => {
      const editor = vscode.window.activeTextEditor;
      const selection = editor ? editor.document.getText(editor.selection) : '';
      const question = await vscode.window.showInputBox({ prompt: selection ? 'Ask Cascade about the selection' : 'Ask Cascade', ignoreFocusOut: true });
      if (!question) return;
      const key = await apiKey(context.secrets);
      if (!key) return;
      const settings = vscode.workspace.getConfiguration('cascade');
      const prompt = selection ? `${question}\n\n\`\`\`\n${selection}\n\`\`\`` : question;
      try {
        const content = await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: 'Cascade is answering' }, () => ask(settings.get('port'), key, settings.get('model'), prompt));
        const document = await vscode.workspace.openTextDocument({ language: 'markdown', content });
        await vscode.window.showTextDocument(document, { viewColumn: vscode.ViewColumn.Beside });
      } catch (error) {
        // A refused key is forgotten, so the next question asks for a new one.
        if (/key/.test(error.message)) await context.secrets.delete('cascade.apiKey');
        vscode.window.showErrorMessage(`Cascade: ${error.message}`);
      }
    }),
  );
}

module.exports = { activate };
