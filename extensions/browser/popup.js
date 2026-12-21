const api = globalThis.browser ?? chrome;
const key = document.getElementById('key');
const question = document.getElementById('question');
const answer = document.getElementById('answer');

api.storage.local.get('key').then((stored) => (key.value = stored.key ?? ''));

async function selection() {
  const [tab] = await api.tabs.query({ active: true, currentWindow: true });
  try {
    const [result] = await api.scripting.executeScript({ target: { tabId: tab.id }, func: () => String(getSelection()) });
    return result.result;
  } catch {
    // the browser's own pages cannot be read
    return '';
  }
}

document.getElementById('open').addEventListener('click', () => {
  api.runtime.sendMessage('open');
  window.close();
});

document.getElementById('form').addEventListener('submit', async (event) => {
  event.preventDefault();
  answer.textContent = 'Cascade is answering…';
  try {
    await api.storage.local.set({ key: key.value });
    const selected = await selection();
    const prompt = selected ? `${question.value}\n\nSelected on the page:\n${selected}` : question.value;
    // Through the native host: the Cascade API refuses requests that come from a browser.
    const reply = await api.runtime.sendNativeMessage('com.cascade.bridge', { prompt, key: key.value });
    answer.textContent = reply.error ?? reply.answer;
  } catch (error) {
    answer.textContent = `${error.message}\nRun "cascade-bridge install" first.`;
  }
});
