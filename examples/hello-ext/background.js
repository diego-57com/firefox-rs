// Extensão de exemplo (WebExtensions) para o Firefox RS.
browser.runtime.onInstalled.addListener(async function (info) {
  const atual = await browser.storage.local.get('contador');
  const n = (atual.contador || 0) + 1;
  await browser.storage.local.set({ contador: n });
  browser.action.setBadgeText({ text: String(n) });
  browser.action.setTitle({ title: 'Exemplo WebExtensions (' + n + ')' });
  // Exemplo de bloqueio declarativo via webRequest
  browser.webRequest.addBlockingRule({
    urls: ['*://*.tracker.example/*'],
    action: 'cancel'
  });
  console.log('[ext] instalada, contador =', n);
});

browser.webRequest.onBeforeRequest.addListener(function (details) {
  console.log('[ext] pedido:', details.url);
});

browser.tabs.onCreated.addListener(function (tab) {
  console.log('[ext] separador criado:', tab.id, tab.url);
});

browser.tabs.onUpdated.addListener(function (tabId, changeInfo) {
  if (changeInfo.url) console.log('[ext] navegação:', tabId, changeInfo.url);
});

browser.runtime.onMessage.addListener(function (msg) {
  console.log('[ext] mensagem recebida:', msg);
});
