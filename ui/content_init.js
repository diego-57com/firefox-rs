(function () {
  function send(obj) {
    try { window.ipc.postMessage(JSON.stringify(obj)); } catch (e) {}
  }
  window.addEventListener('keydown', function (e) {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    var k = (e.key || '').toLowerCase();
    var map = {
      t: 'new-tab', w: 'close-tab', l: 'focus-address', r: 'reload',
      q: 'close-tab', '1': 'tab-1', '2': 'tab-2', '3': 'tab-3'
    };
    if (map[k]) { e.preventDefault(); send({ cmd: map[k] }); }
  }, true);
  window.addEventListener('DOMContentLoaded', function () {
    send({ cmd: 'page-ready' });
  });
})();
