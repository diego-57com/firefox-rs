(function () {
  const ID = __FX_EXT_ID_JSON__;
  const MANIFEST = JSON.parse(__FX_MANIFEST_JSON__);
  const pending = new Map();
  const listeners = {};
  let seq = 1;

  function call(api, args) {
    return new Promise(function (resolve, reject) {
      const id = seq++;
      pending.set(id, { resolve: resolve, reject: reject });
      try {
        window.ipc.postMessage(JSON.stringify({
          source: 'extension', extId: ID, callId: id, api: api, args: args || {}
        }));
      } catch (e) { pending.delete(id); reject(e); }
    });
  }

  function addListener(name, fn) {
    (listeners[name] = listeners[name] || []).push(fn);
  }
  function removeListener(name, fn) {
    listeners[name] = (listeners[name] || []).filter(function (f) { return f !== fn; });
  }
  function eventObj(name) {
    return { addListener: function (fn) { addListener(name, fn); },
              removeListener: function (fn) { removeListener(name, fn); },
              hasListener: function (fn) { return (listeners[name] || []).indexOf(fn) >= 0; } };
  }

  const H = globalThis.__fxApiHelpers;
  const menuHandlers = {};

  window.__fxExt = {
    menuClicked: function (id, info, tab) {
      const fn = menuHandlers[id];
      if (fn) { try { fn(info, tab); } catch (e) { console.error('[fx-ext]', e); } }
    },
    deliver: function (id, result, error) {
      const p = pending.get(id);
      if (!p) return;
      pending.delete(id);
      if (error) p.reject(new Error(error)); else p.resolve(result);
    },
    event: function (name, payload) {
      (listeners[name] || []).slice().forEach(function (fn) {
        try { fn(payload); } catch (e) { console.error('[fx-ext]', name, e); }
      });
    }
  };

  const api = {
    runtime: {
      id: ID,
      getManifest: function () { return Promise.resolve(MANIFEST); },
      getURL: function (p) { return H.extensionUrl(ID, p); },
      sendMessage: function (msg) { return call('runtime.sendMessage', { message: msg }); },
      onMessage: eventObj('runtime.onMessage'),
      onInstalled: eventObj('runtime.onInstalled')
    },
    tabs: {
      query: function (q) { return call('tabs.query', q || {}); },
      create: function (p) { return call('tabs.create', p || {}); },
      remove: function (ids) { return call('tabs.remove', { ids: H.normalizeIds(ids) }); },
      update: function (id, p) { return call('tabs.update', { id: id, props: p || {} }); },
      sendMessage: function (id, msg) { return call('tabs.sendMessage', { id: id, message: msg }); },
      onCreated: eventObj('tabs.onCreated'),
      onRemoved: eventObj('tabs.onRemoved'),
      onUpdated: eventObj('tabs.onUpdated'),
      onActivated: eventObj('tabs.onActivated')
    },
    storage: {
      local: {
        get: function (keys) { return call('storage.local.get', { keys: keys }); },
        set: function (obj) { return call('storage.local.set', { values: obj }); },
        remove: function (keys) { return call('storage.local.remove', { keys: keys }); }
      }
    },
    action: {
      setTitle: function (p) { return call('action.setTitle', p); },
      setBadgeText: function (p) { return call('action.setBadgeText', p); },
      onClicked: eventObj('action.onClicked')
    },
    browserAction: {
      setTitle: function (p) { return call('action.setTitle', p); },
      setBadgeText: function (p) { return call('action.setBadgeText', p); },
      onClicked: eventObj('action.onClicked')
    },
    webNavigation: {
      onCommitted: eventObj('webNavigation.onCommitted'),
      onCompleted: eventObj('webNavigation.onCompleted')
    },
    webRequest: {
      onBeforeRequest: eventObj('webRequest.onBeforeRequest'),
      onBeforeSendHeaders: eventObj('webRequest.onBeforeSendHeaders'),
      onCompleted: eventObj('webRequest.onCompleted'),
      onErrorOccurred: eventObj('webRequest.onErrorOccurred'),
      addBlockingRule: function (p) { return call('webRequest.addBlockingRule', p); },
      removeBlockingRules: function () { return call('webRequest.removeBlockingRules', {}); }
    },
    scripting: {
      executeScript: function (p) { return call('scripting.executeScript', p); },
      insertCSS: function (p) { return call('scripting.insertCSS', p); }
    },
    contextMenus: {
      create: function (p) {
        const key = H.menuKey(p);
        if (typeof p.onClick === 'function') menuHandlers[key] = p.onClick;
        return call('contextMenus.create', { id: key, title: p.title, contexts: p.contexts });
      },
      remove: function (id) { delete menuHandlers[id]; return call('contextMenus.remove', { id: id }); },
      removeAll: function () {
        Object.keys(menuHandlers).forEach(function (k) { delete menuHandlers[k]; });
        return call('contextMenus.removeAll', {});
      },
      onClicked: eventObj('contextMenus.onClicked')
    },
    downloads: {
      download: function (p) { return call('downloads.download', p); },
      onCreated: eventObj('downloads.onCreated'),
      onComplete: eventObj('downloads.onCompleted')
    },
    notifications: {
      create: function (id, options) {
        return call('notifications.create', H.normalizeNotificationArgs(id, options));
      },
      clear: function (id) { return call('notifications.clear', { id: id || '' }); },
      getAll: function () { return call('notifications.getAll', {}); },
      onClicked: eventObj('notifications.onClicked'),
      onClosed: eventObj('notifications.onClosed')
    },
    i18n: {
      getMessage: function (key) { return call('i18n.getMessage', { key: key }); }
    },
    permissions: {
      contains: function () { return Promise.resolve(true); }
    }
  };
  window.browser = api;
  window.chrome = api;
})();