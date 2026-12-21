const api = globalThis.browser ?? chrome;

// The app's own service worker (isolation headers and the /v1 routes its pages call). Firefox runs this file as an
// event page, which cannot be one.
if (typeof importScripts === 'function') {
  self.CASCADE_APP = 'app/';
  importScripts('app/sw.js');
}

// Chrome does not let an extension own a chrome:// address, so the address bar keyword opens the app page instead.
async function openCascade() {
  const page = api.runtime.getURL('app/index.html');
  const [open] = await api.tabs.query({ url: `${page}*` });
  if (open) {
    await api.tabs.update(open.id, { active: true });
    await api.windows.update(open.windowId, { focused: true });
  } else {
    await api.tabs.create({ url: page });
  }
}

api.omnibox.setDefaultSuggestion({ description: 'Open Cascade' });
api.omnibox.onInputEntered.addListener(openCascade);
api.runtime.onMessage.addListener((message) => message === 'open' && openCascade());
