//! Host de extensões WebExtensions (compatibilidade Firefox).
//!
//! Fase 1: manifest V2/V3, carregamento de pasta, shim `browser`/`chrome`,
//! storage persistente, bridge IPC para `runtime`, `tabs`, `storage`,
//! `action`, `i18n` e eventos. Background/content scripts correm
//! provisoriamente em WebViews (WebView2) ligados ao Browser Core em Rust.

#![allow(dead_code)]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Manifest {
    pub raw: Value,
    pub manifest_version: u32,
    pub name: String,
    pub version: String,
    pub description: String,
    pub background_scripts: Vec<String>,
    pub background_page: Option<String>,
    pub content_scripts: Vec<ContentScriptDecl>,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ContentScriptDecl {
    pub matches: Vec<String>,
    pub js: Vec<String>,
    pub css: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Extension {
    pub id: String,
    pub path: PathBuf,
    pub manifest: Manifest,
}

pub fn extension_id(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut h = DefaultHasher::new();
    canonical.to_string_lossy().hash(&mut h);
    format!("{:016x}", h.finish())
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: Value =
            serde_json::from_str(text).map_err(|e| format!("manifest.json inválido: {e}"))?;
        let manifest_version = raw
            .get("manifest_version")
            .and_then(Value::as_u64)
            .unwrap_or(2) as u32;
        if manifest_version != 2 && manifest_version != 3 {
            return Err(format!("manifest_version {manifest_version} não suportada"));
        }
        let name = raw
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Sem nome")
            .to_string();
        let version = raw
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0.0")
            .to_string();
        let description = raw
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut background_scripts = Vec::new();
        let mut background_page = None;
        if let Some(bg) = raw.get("background") {
            if let Some(scripts) = bg.get("scripts").and_then(Value::as_array) {
                for s in scripts {
                    if let Some(s) = s.as_str() {
                        background_scripts.push(s.to_string());
                    }
                }
            }
            if let Some(sw) = bg.get("service_worker").and_then(Value::as_str) {
                background_scripts.push(sw.to_string());
            }
            if let Some(page) = bg.get("page").and_then(Value::as_str) {
                background_page = Some(page.to_string());
            }
        }

        let permissions = raw
            .get("permissions")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        let content_scripts = raw
            .get("content_scripts")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|cs| ContentScriptDecl {
                        matches: str_array(cs.get("matches")),
                        js: str_array(cs.get("js")),
                        css: str_array(cs.get("css")),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(Self {
            raw,
            manifest_version,
            name,
            version,
            description,
            background_scripts,
            background_page,
            content_scripts,
            permissions,
        })
    }
}

fn str_array(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Carrega uma extensão a partir de uma pasta com `manifest.json`.
pub fn load_unpacked(path: &Path) -> Result<Extension, String> {
    let manifest_path = path.join("manifest.json");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("não foi possível ler {}: {e}", manifest_path.display()))?;
    let manifest = Manifest::parse(&text)?;
    Ok(Extension {
        id: extension_id(path),
        path: path.to_path_buf(),
        manifest,
    })
}

/// Lê um ficheiro da extensão, recusando sair da pasta da extensão.
pub fn read_extension_file(root_dir: &Path, rel: &str) -> Option<String> {
    let cleaned = rel.trim_start_matches('/').replace('\\', "/");
    let path = root_dir.join(&cleaned);
    let canonical = std::fs::canonicalize(&path).ok()?;
    let root = std::fs::canonicalize(root_dir).ok()?;
    if !canonical.starts_with(&root) {
        return None;
    }
    std::fs::read_to_string(canonical).ok()
}

/// Gera o HTML do background da extensão com o shim + scripts do manifesto.
pub fn background_html(ext: &Extension) -> String {
    let shim = shim_js(&ext.id, &ext.manifest.raw.to_string());
    let mut body = String::new();
    for script in &ext.manifest.background_scripts {
        if let Some(code) = read_extension_file(&ext.path, script) {
            body.push_str("<script>\n");
            body.push_str(&code);
            body.push_str("\n</script>\n");
        }
    }
    if let Some(page) = &ext.manifest.background_page
        && let Some(html) = read_extension_file(&ext.path, page)
    {
        return html.replace("</head>", &format!("<script>{shim}</script></head>"));
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><script>{shim}</script></head><body>{body}</body></html>"
    )
}

/// Gera o script de inicialização para content scripts da extensão.
pub fn content_script_init(ext: &Extension) -> Option<String> {
    if ext.manifest.content_scripts.is_empty() {
        return None;
    }
    let shim = shim_js(&ext.id, &ext.manifest.raw.to_string());
    let mut code = String::from("(function(){\n");
    code.push_str(&shim);
    for decl in &ext.manifest.content_scripts {
        for js in &decl.js {
            if let Some(src) = read_extension_file(&ext.path, js) {
                code.push_str(&src);
                code.push('\n');
            }
        }
    }
    code.push_str("})();");
    Some(code)
}

/// Shim JS que expõe `browser.*` e `chrome.*` sobre o IPC do wry.
pub fn shim_js(ext_id: &str, manifest_json: &str) -> String {
    let ext_id = json!(ext_id).to_string();
    let manifest_json = json!(manifest_json).to_string();
    format!(
        r#"
(function () {{
  const ID = {ext_id};
  const MANIFEST = JSON.parse({manifest_json});
  const pending = new Map();
  const listeners = {{}};
  let seq = 1;

  function call(api, args) {{
    return new Promise(function (resolve, reject) {{
      const id = seq++;
      pending.set(id, {{ resolve: resolve, reject: reject }});
      try {{
        window.ipc.postMessage(JSON.stringify({{
          source: 'extension', extId: ID, callId: id, api: api, args: args || {{}}
        }}));
      }} catch (e) {{ pending.delete(id); reject(e); }}
    }});
  }}

  function addListener(name, fn) {{
    (listeners[name] = listeners[name] || []).push(fn);
  }}
  function removeListener(name, fn) {{
    listeners[name] = (listeners[name] || []).filter(function (f) {{ return f !== fn; }});
  }}
  function eventObj(name) {{
    return {{ addListener: function (fn) {{ addListener(name, fn); }},
              removeListener: function (fn) {{ removeListener(name, fn); }},
              hasListener: function (fn) {{ return (listeners[name] || []).indexOf(fn) >= 0; }} }};
  }}

  const menuHandlers = {{}};

  window.__fxExt = {{
    menuClicked: function (id, info, tab) {{
      const fn = menuHandlers[id];
      if (fn) {{ try {{ fn(info, tab); }} catch (e) {{ console.error('[fx-ext]', e); }} }}
    }},
    deliver: function (id, result, error) {{
      const p = pending.get(id);
      if (!p) return;
      pending.delete(id);
      if (error) p.reject(new Error(error)); else p.resolve(result);
    }},
    event: function (name, payload) {{
      (listeners[name] || []).slice().forEach(function (fn) {{
        try {{ fn(payload); }} catch (e) {{ console.error('[fx-ext]', name, e); }}
      }});
    }}
  }};

  const api = {{
    runtime: {{
      id: ID,
      getManifest: function () {{ return Promise.resolve(MANIFEST); }},
      getURL: function (p) {{ return 'moz-extension://' + ID + '/' + String(p).replace(/^\//, ''); }},
      sendMessage: function (msg) {{ return call('runtime.sendMessage', {{ message: msg }}); }},
      onMessage: eventObj('runtime.onMessage'),
      onInstalled: eventObj('runtime.onInstalled')
    }},
    tabs: {{
      query: function (q) {{ return call('tabs.query', q || {{}}); }},
      create: function (p) {{ return call('tabs.create', p || {{}}); }},
      remove: function (ids) {{ return call('tabs.remove', {{ ids: Array.isArray(ids) ? ids : [ids] }}); }},
      update: function (id, p) {{ return call('tabs.update', {{ id: id, props: p || {{}} }}); }},
      sendMessage: function (id, msg) {{ return call('tabs.sendMessage', {{ id: id, message: msg }}); }},
      onCreated: eventObj('tabs.onCreated'),
      onRemoved: eventObj('tabs.onRemoved'),
      onUpdated: eventObj('tabs.onUpdated'),
      onActivated: eventObj('tabs.onActivated')
    }},
    storage: {{
      local: {{
        get: function (keys) {{ return call('storage.local.get', {{ keys: keys }}); }},
        set: function (obj) {{ return call('storage.local.set', {{ values: obj }}); }},
        remove: function (keys) {{ return call('storage.local.remove', {{ keys: keys }}); }}
      }}
    }},
    action: {{
      setTitle: function (p) {{ return call('action.setTitle', p); }},
      setBadgeText: function (p) {{ return call('action.setBadgeText', p); }},
      onClicked: eventObj('action.onClicked')
    }},
    browserAction: {{
      setTitle: function (p) {{ return call('action.setTitle', p); }},
      setBadgeText: function (p) {{ return call('action.setBadgeText', p); }},
      onClicked: eventObj('action.onClicked')
    }},
    webNavigation: {{
      onCommitted: eventObj('webNavigation.onCommitted'),
      onCompleted: eventObj('webNavigation.onCompleted')
    }},
    webRequest: {{
      onBeforeRequest: eventObj('webRequest.onBeforeRequest'),
      onBeforeSendHeaders: eventObj('webRequest.onBeforeSendHeaders'),
      onCompleted: eventObj('webRequest.onCompleted'),
      onErrorOccurred: eventObj('webRequest.onErrorOccurred'),
      addBlockingRule: function (p) {{ return call('webRequest.addBlockingRule', p); }},
      removeBlockingRules: function () {{ return call('webRequest.removeBlockingRules', {{}}); }}
    }},
    scripting: {{
      executeScript: function (p) {{ return call('scripting.executeScript', p); }},
      insertCSS: function (p) {{ return call('scripting.insertCSS', p); }}
    }},
    contextMenus: {{
      create: function (p) {{
        if (typeof p.onClick === 'function') menuHandlers[p.id || p.title] = p.onClick;
        return call('contextMenus.create', {{ id: p.id || p.title, title: p.title, contexts: p.contexts }});
      }},
      remove: function (id) {{ delete menuHandlers[id]; return call('contextMenus.remove', {{ id: id }}); }},
      removeAll: function () {{
        Object.keys(menuHandlers).forEach(function (k) {{ delete menuHandlers[k]; }});
        return call('contextMenus.removeAll', {{}});
      }},
      onClicked: eventObj('contextMenus.onClicked')
    }},
    downloads: {{
      download: function (p) {{ return call('downloads.download', p); }},
      onCreated: eventObj('downloads.onCreated'),
      onComplete: eventObj('downloads.onCompleted')
    }},
    notifications: {{
      create: function (id, options) {{
        if (typeof id === 'object' && id !== null) {{ options = id; id = ''; }}
        var o = options || {{}};
        return call('notifications.create', {{
          id: id || '', title: o.title || '', message: o.message || '',
          type: o.type || 'basic', iconUrl: o.iconUrl || ''
        }});
      }},
      clear: function (id) {{ return call('notifications.clear', {{ id: id || '' }}); }},
      getAll: function () {{ return call('notifications.getAll', {{}}); }},
      onClicked: eventObj('notifications.onClicked'),
      onClosed: eventObj('notifications.onClosed')
    }},
    i18n: {{
      getMessage: function (key) {{ return call('i18n.getMessage', {{ key: key }}); }}
    }},
    permissions: {{
      contains: function () {{ return Promise.resolve(true); }}
    }}
  }};
  window.browser = api;
  window.chrome = api;
}})();
"#
    )
}

/// Item de menu de contexto registado por uma extensão.
#[derive(Debug, Clone)]
pub struct MenuItem {
    pub ext_id: String,
    pub id: String,
    pub title: String,
}

/// Notificação criada por uma extensão.
#[derive(Debug, Clone)]
pub struct Notification {
    pub ext_id: String,
    pub id: String,
    pub title: String,
    pub message: String,
}

/// Regra de bloqueio/redirecionamento de `webRequest`.
#[derive(Debug, Clone)]
pub struct WebRequestRule {
    pub ext_id: String,
    pub patterns: Vec<String>,
    pub action: RuleAction,
}

#[derive(Debug, Clone)]
pub enum RuleAction {
    Cancel,
    Redirect(String),
}

/// Matching de padrões WebExtensions (`*` como wildcard), incluindo `<all_urls>`.
pub fn matches_url_patterns(patterns: &[String], url: &str) -> bool {
    fn match_glob(pattern: &str, text: &str) -> bool {
        let p: Vec<char> = pattern.chars().collect();
        let t: Vec<char> = text.chars().collect();
        let (mut pi, mut ti, mut star, mut match_idx) = (0usize, 0usize, None, 0usize);
        while ti < t.len() {
            if pi < p.len() && (p[pi] == '*' || p[pi] == t[ti]) {
                if p[pi] == '*' {
                    star = Some(pi);
                    match_idx = ti;
                }
                pi += 1;
                ti += 1;
            } else if let Some(s) = star {
                pi = s + 1;
                match_idx += 1;
                ti = match_idx;
            } else {
                return false;
            }
        }
        while pi < p.len() && p[pi] == '*' {
            pi += 1;
        }
        pi == p.len()
    }

    patterns
        .iter()
        .any(|p| p == "<all_urls>" || match_glob(p, url))
}

/// Caminho do ficheiro de storage persistente de uma extensão.
pub fn storage_file(data_dir: &Path, ext_id: &str) -> PathBuf {
    data_dir
        .join("extensions")
        .join(ext_id)
        .join("storage.json")
}

pub fn load_storage(data_dir: &Path, ext_id: &str) -> Value {
    let path = storage_file(data_dir, ext_id);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}))
}

pub fn save_storage(data_dir: &Path, ext_id: &str, value: &Value) -> std::io::Result<()> {
    let path = storage_file(data_dir, ext_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_ext(manifest: &str, files: &[(&str, &str)]) -> (tempfile::TempDir, Extension) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("manifest.json"), manifest).unwrap();
        for (name, body) in files {
            let p = dir.path().join(name);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(p, body).unwrap();
        }
        let ext = load_unpacked(dir.path()).unwrap();
        (dir, ext)
    }

    #[test]
    fn parses_manifest_v3() {
        let (_d, ext) = temp_ext(
            r#"{"manifest_version":3,"name":"Teste","version":"1.0","background":{"service_worker":"bg.js"},"permissions":["tabs","storage"]}"#,
            &[("bg.js", "browser.runtime.onInstalled.addListener(()=>{});")],
        );
        assert_eq!(ext.manifest.manifest_version, 3);
        assert_eq!(ext.manifest.name, "Teste");
        assert_eq!(ext.manifest.background_scripts, vec!["bg.js"]);
        assert_eq!(ext.manifest.permissions, vec!["tabs", "storage"]);
        let html = background_html(&ext);
        assert!(html.contains("window.browser = api"));
        assert!(html.contains("browser.runtime.onInstalled"));
    }

    #[test]
    fn parses_manifest_v2_and_content_scripts() {
        let (_d, ext) = temp_ext(
            r#"{"manifest_version":2,"name":"V2","version":"2.0","background":{"scripts":["a.js","b.js"]},"content_scripts":[{"matches":["<all_urls>"],"js":["cs.js"]}]}"#,
            &[
                ("a.js", "var A=1;"),
                ("b.js", "var B=2;"),
                ("cs.js", "console.log('cs');"),
            ],
        );
        assert_eq!(ext.manifest.background_scripts, vec!["a.js", "b.js"]);
        let html = background_html(&ext);
        assert!(html.contains("var A=1;") && html.contains("var B=2;"));
        let init = content_script_init(&ext).unwrap();
        assert!(init.contains("console.log('cs')"));
    }

    #[test]
    fn rejects_path_traversal() {
        let (dir, _ext) = temp_ext(
            r#"{"manifest_version":3,"name":"X","version":"1"}"#,
            &[("../fora.txt", "segredo")],
        );
        assert!(read_extension_file(dir.path(), "../fora.txt").is_none());
        assert!(dir.path().exists());
    }

    #[test]
    fn web_request_pattern_matching() {
        let patterns = vec![
            "*://*.ads.example/*".to_string(),
            "https://tracker.net/*".to_string(),
        ];
        assert!(matches_url_patterns(
            &patterns,
            "https://cdn.ads.example/banner.js"
        ));
        assert!(matches_url_patterns(
            &patterns,
            "https://tracker.net/pixel.gif"
        ));
        assert!(!matches_url_patterns(&patterns, "https://example.com/"));
        assert!(matches_url_patterns(
            &["<all_urls>".to_string()],
            "https://anything.org/"
        ));
    }

    #[test]
    fn storage_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let v = json!({"contador": 3});
        save_storage(dir.path(), "ext1", &v).unwrap();
        assert_eq!(load_storage(dir.path(), "ext1"), v);
    }
}
