(function () {
  'use strict';

  function send(obj) {
    try { window.ipc.postMessage(JSON.stringify(obj)); } catch (e) {}
  }

  var state = { tabs: [], active: null, url: '', title: '', canBack: false, canForward: false };
  var address = document.getElementById('address');
  var strip = document.getElementById('tabstrip');
  var menu = document.getElementById('menu');
  var identity = document.getElementById('identity');
  var toast = document.getElementById('toast');
  var extPanel = document.getElementById('ext-panel');
  var extList = document.getElementById('ext-list');
  var extCount = document.getElementById('ext-count');
  var toastTimer = null;

  function showToast(text, notifId, notifExt) {
    toast.textContent = text;
    toast.dataset.notifId = notifId || '';
    toast.dataset.notifExt = notifExt || '';
    toast.style.display = 'block';
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { toast.style.display = 'none'; }, 2200);
  }

  toast.addEventListener('click', function () {
    if (toast.dataset.notifId) {
      send({ cmd: 'notification-click', id: toast.dataset.notifId, extId: toast.dataset.notifExt });
    }
    toast.style.display = 'none';
  });

  window.__fx = {
    applyState: function (next) {
      state = next;
      render();
    }
  };

  function icon(id, cls) {
    return '<svg' + (cls ? ' class="' + cls + '"' : '') + '><use href="#' + id + '"/></svg>';
  }

  function render() {
    strip.innerHTML = '';
    state.tabs.forEach(function (tab) {
      var el = document.createElement('button');
      el.className = 'tab' + (tab.active ? ' active' : '');
      el.dataset.cmd = 'select';
      el.dataset.id = tab.id;

      var fav = document.createElement('span');
      fav.className = 'favicon';
      if (tab.url === 'home:') {
        fav.innerHTML = icon('fx-fox');
      } else {
        fav.innerHTML = icon('fx-shield');
        fav.firstChild.style.color = '#8f8d99';
      }

      var label = document.createElement('span');
      label.className = 'label';
      label.textContent = tab.title || 'Novo separador';

      var close = document.createElement('span');
      close.className = 'close';
      close.dataset.cmd = 'close-tab';
      close.dataset.id = tab.id;
      close.innerHTML = icon('i-close');

      el.appendChild(fav);
      el.appendChild(label);
      el.appendChild(close);
      strip.appendChild(el);
    });

    if (document.activeElement !== address) {
      var shown = state.displayUrl || state.url;
      address.value = state.url === 'home:' ? '' : shown;
      address.placeholder = state.url === 'home:'
        ? 'Pesquisar ou introduzir um endereço' : shown;
    }
    identity.innerHTML = icon('fx-shield');
    document.getElementById('back').disabled = !state.canBack;
    document.getElementById('forward').disabled = !state.canForward;
    var reload = document.getElementById('reload');
    reload.title = state.loading ? 'Parar' : 'Recarregar (Ctrl+R)';
    document.title = (state.title && state.title !== 'home:' ? state.title : 'Nova aba') + ' — Mozilla Firefox';

    var exts = state.extensions || [];
    extCount.textContent = exts.length ? String(exts.length) : '';
    extCount.style.display = exts.length ? 'block' : 'none';
    extList.innerHTML = '';
    if (!exts.length) {
      var empty = document.createElement('div');
      empty.className = 'hint';
      empty.style.padding = '10px 4px';
      empty.textContent = 'Nenhuma extensão carregada.';
      extList.appendChild(empty);
    }
    exts.forEach(function (ext) {
      var row = document.createElement('div');
      row.className = 'ext-row';
      var info = document.createElement('div');
      info.className = 'info';
      var b = document.createElement('b');
      b.textContent = ext.name + (ext.badge ? ' [' + ext.badge + ']' : '');
      var small = document.createElement('small');
      small.textContent = 'v' + ext.version + (ext.enabled ? ' · ativa' : ' · desativada');
      info.appendChild(b);
      info.appendChild(small);
      var btn = document.createElement('button');
      btn.dataset.cmd = 'toggle-extension';
      btn.dataset.id = ext.id;
      btn.textContent = ext.enabled ? 'Desativar' : 'Ativar';
      row.appendChild(info);
      row.appendChild(btn);
      extList.appendChild(row);
    });

    var items = document.getElementById('ext-menu-items');
    items.innerHTML = '';
    (state.menuItems || []).forEach(function (item) {
      var btn = document.createElement('button');
      btn.dataset.cmd = 'context-menu-click';
      btn.dataset.id = item.id;
      btn.dataset.extId = item.extId;
      btn.textContent = item.title;
      items.appendChild(btn);
    });
  }

  document.addEventListener('click', function (e) {
    var target = e.target.closest('[data-cmd]');
    if (!target) {
      if (menu.classList.contains('open')) menu.classList.remove('open');
      return;
    }
    var cmd = target.dataset.cmd;
    if (cmd === 'close-tab') e.stopPropagation();
    var payload = { cmd: cmd };
    if (cmd === 'toggle-extension' || cmd === 'context-menu-click') {
      payload.id = target.dataset.id;
      if (cmd === 'context-menu-click') payload.extId = target.dataset.extId;
    } else if (target.dataset.id) {
      payload.id = Number(target.dataset.id);
    }
    send(payload);
    if (menu.classList.contains('open')) menu.classList.remove('open');
    if (cmd === 'show-extensions') extPanel.classList.add('open');
    if (cmd === 'hide-extensions') extPanel.classList.remove('open');
    if (extPanel.classList.contains('open') && cmd !== 'toggle-extension') {
      extPanel.classList.remove('open');
    }
  });

  document.getElementById('ext-load-form').addEventListener('submit', function (e) {
    e.preventDefault();
    var input = document.getElementById('ext-path');
    if (input.value.trim()) {
      send({ cmd: 'load-extension', value: input.value.trim() });
      input.value = '';
      showToast('A carregar extensão…');
    }
  });

  document.getElementById('menu-btn').addEventListener('click', function () {
    menu.classList.toggle('open');
  });

  document.getElementById('star').addEventListener('click', function () {
    showToast('Marcadores: em breve');
  });

  document.getElementById('address-form').addEventListener('submit', function (e) {
    e.preventDefault();
    send({ cmd: 'navigate', value: address.value });
    address.blur();
  });

  address.addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      address.value = state.url === 'home:' ? '' : state.url;
      address.blur();
    }
  });

  document.addEventListener('keydown', function (e) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      send({ cmd: 'focus-address' });
    }
  });

  var dragging = false, startX = 0, startY = 0;
  document.getElementById('titlebar').addEventListener('mousedown', function (e) {
    if (e.target.closest('button, input')) return;
    dragging = true;
    startX = e.clientX;
    startY = e.clientY;
    send({ cmd: 'drag-start', x: startX, y: startY });
  });
  window.addEventListener('mousemove', function (e) {
    if (!dragging) return;
    send({ cmd: 'drag-move', x: e.clientX, y: e.clientY });
  });
  window.addEventListener('mouseup', function () {
    if (!dragging) return;
    dragging = false;
    send({ cmd: 'drag-end' });
  });

  send({ cmd: 'ready' });
})();
