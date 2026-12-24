// Funções puras do host WebExtensions, partilhadas pelo shim e verificáveis
// com rust-anything (record/diff/gate) via CommonJS.

/** Constrói um URL moz-extension:// a partir do id e do caminho. */
function extensionUrl(id, p) {
  return 'moz-extension://' + id + '/' + String(p).replace(/^\//, '');
}

/** Normaliza um id ou lista de ids para array (tabs.remove). */
function normalizeIds(ids) {
  return Array.isArray(ids) ? ids : [ids];
}

/** Resolve a chave de um item de contextMenus (id ou título). */
function menuKey(p) {
  return p.id || p.title;
}

/** Normaliza os argumentos de notifications.create(id, options). */
function normalizeNotificationArgs(id, options) {
  if (typeof id === 'object' && id !== null) {
    options = id;
    id = '';
  }
  var o = options || {};
  return {
    id: id || '',
    title: o.title || '',
    message: o.message || '',
    type: o.type || 'basic',
    iconUrl: o.iconUrl || ''
  };
}

exports.extensionUrl = extensionUrl;
exports.normalizeIds = normalizeIds;
exports.menuKey = menuKey;
exports.normalizeNotificationArgs = normalizeNotificationArgs;
