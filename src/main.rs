//! Firefox RS — projeto de longo prazo para reconstruir um browser em Rust.
//!
//! FASE 1 (atual): shell do browser + renderização real via WebView2 (wry/tao).
//! FASE 2+: substituir o motor por componentes escritos em Rust (ver docs/ROADMAP.md).
//!
//! A Interface é HTML/CSS/JS desenhada para imitar o Firefox e comunica com o
//! Rust por IPC (`window.ipc.postMessage`).

use gecko::net::ResourceLoader;
use serde_json::{Value, json};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy},
    window::WindowBuilder,
};
use wry::{
    Rect, WebView, WebViewBuilder,
    dpi::{PhysicalPosition, PhysicalSize, Position, Size},
};

mod engine;
mod extensions;
mod icons;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const CHROME_HTML: &str = include_str!("../ui/chrome.html");
const CHROME_JS: &str = include_str!("../ui/chrome.js");
const HOME_HTML: &str = include_str!("../ui/home.html");
const HOME_URL: &str = "home:";

/// HTML da interface com os ícones oficiais do Firefox e o JS da UI embutidos.
fn chrome_html() -> &'static str {
    static HTML: OnceLock<String> = OnceLock::new();
    HTML.get_or_init(|| {
        CHROME_HTML
            .replace("<!--ICONS-->", &icons::definitions())
            .replace("//__CHROME_JS__", CHROME_JS)
    })
}

/// Página de nova aba com o logótipo oficial do Firefox embutido.
fn home_html() -> &'static str {
    static HTML: OnceLock<String> = OnceLock::new();
    HTML.get_or_init(|| HOME_HTML.replace("<!--ICONS-->", &icons::definitions()))
}

/// Altura da barra de interface (tabs + toolbar) em pixels lógicos.
const CHROME_HEIGHT: f64 = 88.0;

/// Script injetado em todas as páginas de conteúdo: atalhos de teclado e
/// notificação de navegação para o Rust.
const CONTENT_INIT: &str = include_str!("../ui/content_init.js");

/// Eventos enviados das webviews (que não são `Send`) para o loop principal.
#[derive(Debug)]
enum UserEvent {
    /// Mensagem JSON enviada pela UI ou por uma página de conteúdo.
    Ui(String),
    /// Título de uma aba mudou.
    Title { id: u64, title: String },
    /// Uma página terminou (ou iniciou) carregamento.
    Loaded { id: u64, url: String },
    /// Chamada de API WebExtensions vinda de um background/content script.
    ExtensionApi { ext_id: String, body: String },
}

struct Tab {
    id: u64,
    title: String,
    url: String,
    view: WebView,
    loading: bool,
}

struct ExtensionRuntime {
    id: String,
    path: PathBuf,
    manifest: extensions::Manifest,
    enabled: bool,
    view: WebView,
    storage: Value,
    title: Option<String>,
    badge: Option<String>,
}

struct Browser {
    window: tao::window::Window,
    chrome: WebView,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    width: u32,
    height: u32,
    scale: f64,
    /// (posição original da janela, x do rato, y do rato) em pixels físicos.
    dragging: Option<(PhysicalPosition<i32>, f64, f64)>,
    proxy: EventLoopProxy<UserEvent>,
    data_dir: PathBuf,
    extensions: Vec<ExtensionRuntime>,
    web_request_rules: Vec<extensions::WebRequestRule>,
    context_menus: Vec<extensions::MenuItem>,
    notifications: Vec<extensions::Notification>,
    next_download_id: u64,
    content_init: String,
}

impl Browser {
    fn chrome_height(&self) -> u32 {
        (CHROME_HEIGHT * self.scale).round() as u32
    }

    fn content_rect(&self) -> Rect {
        let top = self.chrome_height();
        Rect {
            position: Position::Physical(PhysicalPosition::new(0, top as i32)),
            size: Size::Physical(PhysicalSize::new(
                self.width,
                self.height.saturating_sub(top),
            )),
        }
    }

    fn hidden_rect(&self) -> Rect {
        Rect {
            position: Position::Physical(PhysicalPosition::new(0, 0)),
            size: Size::Physical(PhysicalSize::new(1, 1)),
        }
    }

    /// Reposiciona todas as webviews após criação, seleção ou resize.
    fn layout(&self) {
        let top = self.chrome_height();
        let _ = self.chrome.set_bounds(Rect {
            position: Position::Physical(PhysicalPosition::new(0, 0)),
            size: Size::Physical(PhysicalSize::new(self.width, top)),
        });

        for (i, tab) in self.tabs.iter().enumerate() {
            if i == self.active {
                let _ = tab.view.set_visible(true);
                let _ = tab.view.set_bounds(self.content_rect());
            } else {
                let _ = tab.view.set_visible(false);
                let _ = tab.view.set_bounds(self.hidden_rect());
            }
        }
    }

    /// Envia o estado completo para a UI (padrão de "state sync": a UI é
    /// uma view dumb, toda a verdade está no Rust).
    fn sync_ui(&self) {
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "id": t.id,
                    "title": t.title,
                    "url": t.url,
                    "active": i == self.active,
                    "loading": t.loading,
                })
            })
            .collect();

        let extensions: Vec<Value> = self
            .extensions
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "name": e.manifest.name,
                    "version": e.manifest.version,
                    "description": e.manifest.description,
                    "enabled": e.enabled,
                    "badge": e.badge,
                })
            })
            .collect();

        let (url, title, display_url, can_back, can_forward, loading) =
            match self.tabs.get(self.active) {
                Some(active) => (
                    active.url.as_str(),
                    active.title.as_str(),
                    engine::display_url(&active.url),
                    active.view.can_go_back().unwrap_or(false),
                    active.view.can_go_forward().unwrap_or(false),
                    active.loading,
                ),
                None => ("", "", String::new(), false, false, false),
            };
        let state = json!({
            "tabs": tabs,
            "url": url,
            "displayUrl": display_url,
            "title": title,
            "canBack": can_back,
            "canForward": can_forward,
            "loading": loading,
            "extensions": extensions,
            "menuItems": self.context_menus.iter().map(|m| json!({
                "id": m.id, "extId": m.ext_id, "title": m.title
            })).collect::<Vec<Value>>(),
        });

        let js = format!(
            "if (window.__fx && window.__fx.applyState) window.__fx.applyState({});",
            state
        );
        if let Err(e) = self.chrome.evaluate_script(&js) {
            eprintln!("[fx] sync_ui: {e}");
        }
    }

    /// Representação JSON de uma aba (formato WebExtensions `tabs.Tab`).
    fn tab_json(&self, index: usize) -> Value {
        let t = &self.tabs[index];
        json!({
            "id": t.id,
            "index": index,
            "url": t.url,
            "title": t.title,
            "active": index == self.active,
            "highlighted": index == self.active,
            "incognito": false,
            "windowId": 1,
            "status": if t.loading { "loading" } else { "complete" },
        })
    }

    /// Envia um evento a todos os backgrounds de extensões ativos.
    fn notify_extensions(&self, name: &str, payload: Value) {
        let js = format!(
            "if (window.__fxExt) window.__fxExt.event({}, {});",
            json!(name),
            payload
        );
        for ext in &self.extensions {
            if ext.enabled {
                let _ = ext.view.evaluate_script(&js);
            }
        }
    }

    fn reply_ext(view: &WebView, call_id: &Value, result: Value, error: Option<&str>) {
        let js = format!(
            "if (window.__fxExt) window.__fxExt.deliver({}, {}, {});",
            call_id,
            result,
            json!(error)
        );
        let _ = view.evaluate_script(&js);
    }

    /// Carrega uma extensão descomprimida (pasta com manifest.json).
    fn load_extension(&mut self, path: &Path) {
        let ext = match extensions::load_unpacked(path) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("[fx-ext] {e}");
                return;
            }
        };
        if self.extensions.iter().any(|x| x.id == ext.id) {
            println!("[fx-ext] já carregada: {}", ext.manifest.name);
            return;
        }

        let p = self.proxy.clone();
        let id = ext.id.clone();
        let view = match WebViewBuilder::new()
            .with_bounds(self.hidden_rect())
            .with_html(extensions::background_html(&ext))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(UserEvent::ExtensionApi {
                    ext_id: id.clone(),
                    body: req.body().clone(),
                });
            })
            .build_as_child(&self.window)
        {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[fx-ext] falha ao criar background: {e}");
                return;
            }
        };

        let storage = extensions::load_storage(&self.data_dir, &ext.id);
        let content_init = extensions::content_script_init(&ext).unwrap_or_default();
        println!(
            "[fx-ext] carregada: {} v{} ({})",
            ext.manifest.name, ext.manifest.version, ext.id
        );
        self.extensions.push(ExtensionRuntime {
            id: ext.id.clone(),
            path: ext.path.clone(),
            manifest: ext.manifest,
            enabled: true,
            view,
            storage,
            title: None,
            badge: None,
        });
        if !content_init.is_empty() {
            self.content_init.push('\n');
            self.content_init.push_str(&content_init);
        }

        // Guardar caminho na lista de extensões para restauro no próximo arranque.
        let list_path = self.data_dir.join("extensions.json");
        let mut list: Vec<String> = std::fs::read_to_string(&list_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let canonical = std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .to_string();
        if !list.contains(&canonical) {
            list.push(canonical);
            let _ = std::fs::create_dir_all(&self.data_dir);
            let _ = std::fs::write(list_path, json!(list).to_string());
        }

        if let Some(ext) = self.extensions.iter().find(|e| e.id == ext.id) {
            let _ = ext.view.evaluate_script(
                "if (window.__fxExt) window.__fxExt.event('runtime.onInstalled', {reason:'install'});",
            );
        }
        self.sync_ui();
    }

    /// Processa uma chamada de API WebExtensions.
    fn handle_extension_api(&mut self, ext_id: &str, raw: &str) {
        let msg: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(_) => return,
        };
        let call_id = msg["callId"].clone();
        let api = msg["api"].as_str().unwrap_or("").to_string();
        let args = msg["args"].clone();
        let source_id = ext_id.to_string();

        let idx = match self.extensions.iter().position(|e| e.id == ext_id) {
            Some(i) => i,
            None => return,
        };
        if !self.extensions[idx].enabled {
            Self::reply_ext(
                &self.extensions[idx].view,
                &call_id,
                Value::Null,
                Some("extensão desativada"),
            );
            return;
        }

        match api.as_str() {
            "runtime.getURL" => {
                let path = args.get("path").cloned().unwrap_or(Value::Null);
                match gecko::webext::extension_url(json!(source_id), path) {
                    Ok(url) => {
                        Self::reply_ext(&self.extensions[idx].view, &call_id, url, None);
                    }
                    Err(e) => {
                        Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, Some(&e))
                    }
                }
            }
            "runtime.sendMessage" => {
                let message = args["message"].clone();
                for (i, ext) in self.extensions.iter().enumerate() {
                    if i != idx && ext.enabled {
                        let js = format!(
                            "if (window.__fxExt) window.__fxExt.event('runtime.onMessage', {});",
                            json!({ "message": message, "sender": { "id": source_id } })
                        );
                        let _ = ext.view.evaluate_script(&js);
                    }
                }
                Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, None);
            }
            "tabs.query" => {
                let mut out = Vec::new();
                for i in 0..self.tabs.len() {
                    if args["active"].as_bool() == Some(true) && i != self.active {
                        continue;
                    }
                    out.push(self.tab_json(i));
                }
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(out), None);
            }
            "tabs.create" => {
                let url = args["url"].as_str().map(String::from);
                match url.as_deref() {
                    Some(u) if !u.is_empty() => self.add_tab(Some(u)),
                    _ => self.add_tab(None),
                }
                let tab = self.tab_json(self.active);
                Self::reply_ext(&self.extensions[idx].view, &call_id, tab, None);
            }
            "tabs.remove" => {
                let normalized =
                    gecko::webext::normalize_ids(args["ids"].clone()).unwrap_or(Value::Null);
                let ids: Vec<u64> = normalized
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_u64).collect())
                    .unwrap_or_default();
                for id in ids {
                    self.close_tab(id);
                }
                Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, None);
            }
            "tabs.update" => {
                let id = args["id"].as_u64();
                let props = &args["props"];
                if let Some(pos) = id.and_then(|i| self.tabs.iter().position(|t| t.id == i)) {
                    self.active = pos;
                    if let Some(url) = props["url"].as_str() {
                        self.navigate(url);
                    } else if props["active"].as_bool() == Some(true) {
                        self.layout();
                        self.sync_ui();
                    }
                    let tab = self.tab_json(pos);
                    Self::reply_ext(&self.extensions[idx].view, &call_id, tab, None);
                } else {
                    Self::reply_ext(
                        &self.extensions[idx].view,
                        &call_id,
                        Value::Null,
                        Some("separador não encontrado"),
                    );
                }
            }
            "tabs.sendMessage" => {
                let id = args["id"].as_u64();
                let tab_pos = id.and_then(|i| self.tabs.iter().position(|t| t.id == i));
                match tab_pos {
                    Some(pos) => {
                        let js = format!(
                            "if (window.__fxExt) window.__fxExt.event('runtime.onMessage', {});",
                            json!({ "message": args["message"], "sender": { "id": source_id }, "tab": self.tab_json(pos) })
                        );
                        let _ = self.tabs[pos].view.evaluate_script(&js);
                        Self::reply_ext(&self.extensions[idx].view, &call_id, json!(true), None);
                    }
                    None => Self::reply_ext(
                        &self.extensions[idx].view,
                        &call_id,
                        Value::Null,
                        Some("separador não encontrado"),
                    ),
                }
            }
            "storage.local.get" => {
                let storage = self.extensions[idx].storage.clone();
                let result = match args["keys"] {
                    Value::Null => storage,
                    Value::String(ref k) => json!({ k: storage.get(k) }),
                    Value::Array(ref keys) => {
                        let mut obj = serde_json::Map::new();
                        for k in keys {
                            if let Some(s) = k.as_str()
                                && let Some(v) = storage.get(s)
                            {
                                obj.insert(s.to_string(), v.clone());
                            }
                        }
                        Value::Object(obj)
                    }
                    _ => storage,
                };
                Self::reply_ext(&self.extensions[idx].view, &call_id, result, None);
            }
            "storage.local.set" => {
                if let Some(values) = args["values"].as_object() {
                    if let Some(obj) = self.extensions[idx].storage.as_object_mut() {
                        for (k, v) in values {
                            obj.insert(k.clone(), v.clone());
                        }
                    }
                    let _ = extensions::save_storage(
                        &self.data_dir,
                        &self.extensions[idx].id,
                        &self.extensions[idx].storage,
                    );
                }
                Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, None);
            }
            "storage.local.remove" => {
                let keys: Vec<String> = match &args["keys"] {
                    Value::String(s) => vec![s.clone()],
                    Value::Array(a) => a
                        .iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect(),
                    _ => Vec::new(),
                };
                if let Some(obj) = self.extensions[idx].storage.as_object_mut() {
                    for k in &keys {
                        obj.remove(k);
                    }
                }
                let _ = extensions::save_storage(
                    &self.data_dir,
                    &self.extensions[idx].id,
                    &self.extensions[idx].storage,
                );
                Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, None);
            }
            "action.setTitle" | "action.setBadgeText" => {
                if let Some(title) = args["title"].as_str() {
                    self.extensions[idx].title = Some(title.to_string());
                }
                if let Some(badge) = args["text"].as_str() {
                    self.extensions[idx].badge = Some(badge.to_string());
                }
                Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, None);
                self.sync_ui();
            }
            "webRequest.addBlockingRule" => {
                let urls: Vec<String> = match &args["urls"] {
                    Value::String(s) => vec![s.clone()],
                    Value::Array(a) => a
                        .iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect(),
                    _ => Vec::new(),
                };
                let action = if let Some(redir) = args["redirectUrl"].as_str() {
                    extensions::RuleAction::Redirect(redir.to_string())
                } else {
                    extensions::RuleAction::Cancel
                };
                self.web_request_rules.push(extensions::WebRequestRule {
                    ext_id: source_id,
                    patterns: urls,
                    action,
                });
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(true), None);
            }
            "webRequest.removeBlockingRules" => {
                self.web_request_rules.retain(|r| r.ext_id != source_id);
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(true), None);
            }
            "scripting.executeScript" => {
                let mut count = 0;
                for file in args["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if let Some(ext) = self.extensions.iter().find(|e| e.id == source_id)
                        && let Some(code) = extensions::read_extension_file(&ext.path, file)
                        && let Some(tab) = self.tabs.get(self.active)
                    {
                        let _ = tab.view.evaluate_script(&code);
                        count += 1;
                    }
                }
                if let Some(code) = args["func"].as_str()
                    && let Some(tab) = self.tabs.get(self.active)
                {
                    let _ = tab.view.evaluate_script(code);
                    count += 1;
                }
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(count), None);
            }
            "scripting.insertCSS" => {
                let mut css = args["css"].as_str().unwrap_or("").to_string();
                for file in args["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if let Some(ext) = self.extensions.iter().find(|e| e.id == source_id)
                        && let Some(code) = extensions::read_extension_file(&ext.path, file)
                    {
                        css.push_str(&code);
                        css.push('\n');
                    }
                }
                if !css.is_empty() {
                    let js = format!(
                        "(function(){{var s=document.createElement('style');s.textContent={};document.head.appendChild(s);}})();",
                        json!(css)
                    );
                    if let Some(tab) = self.tabs.get(self.active) {
                        let _ = tab.view.evaluate_script(&js);
                    }
                }
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(true), None);
            }
            "contextMenus.create" => {
                let key = gecko::webext::menu_key(args.clone()).unwrap_or(Value::Null);
                let title = args["title"].as_str().unwrap_or("").to_string();
                let id = if key.is_string() {
                    key.as_str().unwrap_or("").to_string()
                } else if !title.is_empty() {
                    title.clone()
                } else {
                    format!("menu-{}", self.context_menus.len() + 1)
                };
                self.context_menus
                    .retain(|m| !(m.ext_id == source_id && m.id == id));
                self.context_menus.push(extensions::MenuItem {
                    ext_id: source_id,
                    id: id.clone(),
                    title,
                });
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(id), None);
                self.sync_ui();
            }
            "contextMenus.remove" => {
                let id = args["id"].as_str().unwrap_or("");
                self.context_menus
                    .retain(|m| !(m.ext_id == source_id && m.id == id));
                Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, None);
                self.sync_ui();
            }
            "contextMenus.removeAll" => {
                self.context_menus.retain(|m| m.ext_id != source_id);
                Self::reply_ext(&self.extensions[idx].view, &call_id, Value::Null, None);
                self.sync_ui();
            }
            "downloads.download" => {
                let url = args["url"].as_str().unwrap_or("").to_string();
                let filename = args["filename"]
                    .as_str()
                    .map(|s| s.replace(&['/', '\\', ':'][..], "_"))
                    .unwrap_or_else(|| {
                        url.rsplit('/').next().unwrap_or("download.bin").to_string()
                    });
                let download_id = self.next_download_id;
                self.next_download_id += 1;
                let dir = std::env::var("USERPROFILE")
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| std::env::temp_dir())
                    .join("Downloads");
                let target = dir.join(&filename);
                let loader = gecko::net::NetworkLoader::new();
                let result = loader.load(&url).and_then(|res| {
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    std::fs::write(&target, &res.body).map_err(|e| e.to_string())
                });
                match result {
                    Ok(()) => {
                        let info = json!({ "id": download_id, "url": url, "filename": target.to_string_lossy() });
                        self.notify_extensions("downloads.onCreated", info.clone());
                        self.notify_extensions("downloads.onCompleted", json!({ "id": download_id, "filePath": target.to_string_lossy(), "state": "complete" }));
                        Self::reply_ext(
                            &self.extensions[idx].view,
                            &call_id,
                            json!(download_id),
                            None,
                        );
                    }
                    Err(e) => Self::reply_ext(
                        &self.extensions[idx].view,
                        &call_id,
                        Value::Null,
                        Some(e.as_str()),
                    ),
                }
            }
            "notifications.create" => {
                let norm =
                    gecko::webext::normalize_notification_args(args["id"].clone(), args.clone())
                        .unwrap_or(Value::Null);
                let mut id = norm["id"].as_str().unwrap_or("").to_string();
                if id.is_empty() {
                    id = format!("notif-{}", self.notifications.len() + 1);
                }
                let title = norm["title"].as_str().unwrap_or("").to_string();
                let message = norm["message"].as_str().unwrap_or("").to_string();
                self.notifications
                    .retain(|n| !(n.ext_id == source_id && n.id == id));
                self.notifications.push(extensions::Notification {
                    ext_id: source_id.clone(),
                    id: id.clone(),
                    title: title.clone(),
                    message: message.clone(),
                });
                let text = if title.is_empty() {
                    message
                } else {
                    format!("{title}: {message}")
                };
                let js = format!(
                    "showToast({}, {}, {});",
                    json!(text),
                    json!(id),
                    json!(source_id)
                );
                let _ = self.chrome.evaluate_script(&js);
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(id), None);
            }
            "notifications.clear" => {
                let id = args["id"].as_str().unwrap_or("");
                let before = self.notifications.len();
                self.notifications
                    .retain(|n| !(n.ext_id == source_id && n.id == id));
                let removed = self.notifications.len() < before;
                self.notify_extensions("notifications.onClosed", json!(id));
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(removed), None);
            }
            "notifications.getAll" => {
                let all: serde_json::Map<String, Value> = self
                    .notifications
                    .iter()
                    .filter(|n| n.ext_id == source_id)
                    .map(|n| {
                        (
                            n.id.clone(),
                            json!({ "title": n.title, "message": n.message, "type": "basic" }),
                        )
                    })
                    .collect();
                Self::reply_ext(
                    &self.extensions[idx].view,
                    &call_id,
                    Value::Object(all),
                    None,
                );
            }
            "i18n.getMessage" => {
                let key = args["key"].as_str().unwrap_or("");
                Self::reply_ext(&self.extensions[idx].view, &call_id, json!(key), None);
            }
            other => {
                Self::reply_ext(
                    &self.extensions[idx].view,
                    &call_id,
                    Value::Null,
                    Some(&format!("API WebExtensions não implementada: {other}")),
                );
            }
        }
    }

    fn add_tab(&mut self, url: Option<&str>) {
        let id = self.next_id;
        self.next_id += 1;

        let p_ipc = self.proxy.clone();
        let p_title = self.proxy.clone();
        let p_load = self.proxy.clone();
        let builder = WebViewBuilder::new()
            .with_bounds(self.hidden_rect())
            .with_ipc_handler(move |req| {
                let _ = p_ipc.send_event(UserEvent::Ui(req.body().clone()));
            })
            .with_document_title_changed_handler(move |title| {
                let _ = p_title.send_event(UserEvent::Title { id, title });
            })
            .with_on_page_load_handler(move |_event, url| {
                let _ = p_load.send_event(UserEvent::Loaded { id, url });
            })
            .with_initialization_script(self.content_init.clone());

        let built = match url {
            Some(u) => builder.with_url(u.to_string()).build_as_child(&self.window),
            None => builder.with_html(home_html()).build_as_child(&self.window),
        };

        match built {
            Ok(view) => {
                let title = match url {
                    Some(u) => u.to_string(),
                    None => "Nova aba".to_string(),
                };
                let tab = Tab {
                    id,
                    title,
                    url: url.unwrap_or(HOME_URL).to_string(),
                    view,
                    loading: false,
                };
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
                self.layout();
                self.sync_ui();
                let info = self.tab_json(self.active);
                self.notify_extensions("tabs.onCreated", info.clone());
                self.notify_extensions(
                    "tabs.onActivated",
                    json!({ "tabId": info["id"], "windowId": 1 }),
                );
            }
            Err(e) => eprintln!("[fx] falha ao criar aba: {e}"),
        }
    }

    fn close_tab(&mut self, id: u64) {
        if self.tabs.len() <= 1 {
            return;
        }
        if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
            self.tabs.remove(pos);
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len() - 1;
            }
            self.layout();
            self.sync_ui();
            self.notify_extensions(
                "tabs.onRemoved",
                json!({ "tabId": id, "windowId": 1, "isWindowClosing": false }),
            );
        }
    }

    fn select_tab(&mut self, id: u64) {
        if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
            self.active = pos;
            self.layout();
            self.sync_ui();
            self.notify_extensions("tabs.onActivated", json!({ "tabId": id, "windowId": 1 }));
        }
    }

    fn navigate(&mut self, target: &str) {
        let mut url = engine::normalize_url(target);
        let i = self.active;
        let tab_id = self.tabs[i].id;

        // webRequest.onBeforeRequest (bloqueio/redirecionamento declarativo).
        for rule in &self.web_request_rules {
            if extensions::matches_url_patterns(&rule.patterns, &url) {
                match &rule.action {
                    extensions::RuleAction::Cancel => {
                        println!("[fx-ext] webRequest bloqueou: {url}");
                        self.notify_extensions(
                            "webRequest.onErrorOccurred",
                            json!({ "tabId": tab_id, "url": url, "error": "NS_ERROR_BLOCKED_BY_EXTENSION" }),
                        );
                        return;
                    }
                    extensions::RuleAction::Redirect(to) => {
                        println!("[fx-ext] webRequest redirecionou: {url} -> {to}");
                        url = to.clone();
                        break;
                    }
                }
            }
        }
        self.notify_extensions(
            "webRequest.onBeforeRequest",
            json!({ "tabId": tab_id, "url": url, "type": "main_frame", "frameId": 0 }),
        );

        let result = if url == HOME_URL {
            self.tabs[i].view.load_html(home_html())
        } else {
            self.tabs[i].view.load_url(&url)
        };

        match result {
            Ok(()) => {
                self.tabs[i].url = url.clone();
                self.tabs[i].title = if url == HOME_URL {
                    "Nova aba".to_string()
                } else {
                    url.clone()
                };
                self.tabs[i].loading = true;
                self.sync_ui();
                let info = self.tab_json(i);
                self.notify_extensions(
                    "tabs.onUpdated",
                    json!({ "tabId": info["id"], "changeInfo": { "url": url }, "tab": info }),
                );
                self.notify_extensions(
                    "webNavigation.onCommitted",
                    json!({ "tabId": info["id"], "url": url, "frameId": 0 }),
                );
                self.notify_extensions(
                    "webRequest.onCompleted",
                    json!({ "tabId": info["id"], "url": url, "statusCode": 200 }),
                );
            }
            Err(e) => eprintln!("[fx] navegação falhou: {e}"),
        }
    }

    fn handle_ui(&mut self, raw: &str) {
        let msg: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(_) => return,
        };
        if msg["source"].as_str() == Some("extension") {
            let ext_id = msg["extId"].as_str().unwrap_or("").to_string();
            self.handle_extension_api(&ext_id, raw);
            return;
        }
        let cmd = msg["cmd"].as_str().unwrap_or("");

        match cmd {
            "ready" => {
                self.layout();
                self.sync_ui();
            }
            "page-ready" => {
                // URL vazia: apenas sinaliza que a página acabou de iniciar,
                // sem substituir o endereço lógico (por exemplo `home:`).
                if let Some(t) = self.tabs.get(self.active) {
                    let id = t.id;
                    let _ = self.proxy.send_event(UserEvent::Loaded {
                        id,
                        url: String::new(),
                    });
                }
            }
            "new-tab" => self.add_tab(None),
            "close-tab" => {
                let id = msg["id"]
                    .as_u64()
                    .unwrap_or_else(|| self.tabs[self.active].id);
                self.close_tab(id);
            }
            "select" => {
                if let Some(id) = msg["id"].as_u64() {
                    self.select_tab(id);
                }
            }
            "tab-1" | "tab-2" | "tab-3" => {
                let n: usize = cmd.chars().last().unwrap().to_digit(10).unwrap() as usize;
                if let Some(t) = self.tabs.get(n - 1) {
                    let id = t.id;
                    self.select_tab(id);
                }
            }
            "navigate" => {
                if let Some(value) = msg["value"].as_str() {
                    self.navigate(value);
                }
            }
            "back" => {
                let _ = self.tabs[self.active].view.go_back();
                self.sync_ui();
            }
            "forward" => {
                let _ = self.tabs[self.active].view.go_forward();
                self.sync_ui();
            }
            "reload" => {
                let _ = self.tabs[self.active].view.reload();
                self.tabs[self.active].loading = true;
                self.sync_ui();
            }
            "home" => self.navigate(HOME_URL),
            "focus-address" => {
                let _ = self.chrome.evaluate_script("document.getElementById('address').focus(); document.getElementById('address').select();");
            }
            "minimize" => self.window.set_minimized(true),
            "maximize" => {
                let maximized = self.window.is_maximized();
                self.window.set_maximized(!maximized);
            }
            "close" => std::process::exit(0),
            "load-extension" => {
                if let Some(path) = msg["value"].as_str() {
                    self.load_extension(Path::new(path));
                }
            }
            "context-menu-click" => {
                let id = msg["id"].as_str().unwrap_or("");
                let ext_id = msg["extId"].as_str().unwrap_or("");
                if let Some(ext) = self.extensions.iter().find(|e| e.id == ext_id) {
                    let js = format!(
                        "if (window.__fxExt) window.__fxExt.menuClicked({}, {{}}, {});",
                        json!(id),
                        self.tab_json(self.active)
                    );
                    let _ = ext.view.evaluate_script(&js);
                    self.notify_extensions(
                        "contextMenus.onClicked",
                        json!({ "menuItemId": id, "tab": self.tab_json(self.active) }),
                    );
                }
            }
            "notification-click" => {
                let id = msg["id"].as_str().unwrap_or("");
                self.notify_extensions("notifications.onClicked", json!(id));
            }
            "toggle-extension" => {
                if let Some(id) = msg["id"].as_str()
                    && let Some(ext) = self.extensions.iter_mut().find(|e| e.id == id)
                {
                    ext.enabled = !ext.enabled;
                    let _ = ext.view.set_visible(false);
                    if !ext.enabled {
                        self.web_request_rules.retain(|r| r.ext_id != id);
                    }
                    self.sync_ui();
                }
            }
            "drag-start" => {
                if let Ok(base) = self.window.outer_position() {
                    let x = msg["x"].as_f64().unwrap_or(0.0) * self.scale;
                    let y = msg["y"].as_f64().unwrap_or(0.0) * self.scale;
                    self.dragging = Some((base, x, y));
                }
            }
            "drag-move" => {
                if let Some((base, sx, sy)) = self.dragging {
                    let x = msg["x"].as_f64().unwrap_or(0.0) * self.scale;
                    let y = msg["y"].as_f64().unwrap_or(0.0) * self.scale;
                    self.window.set_outer_position(PhysicalPosition::new(
                        base.x + (x - sx).round() as i32,
                        base.y + (y - sy).round() as i32,
                    ));
                }
            }
            "drag-end" => self.dragging = None,
            other => eprintln!("[fx] comando desconhecido: {other}"),
        }
    }
}

fn main() {
    // Utilitários de diagnóstico das fases 2 e 3.
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 {
        match args[1].as_str() {
            "--dump-html" => match std::fs::read_to_string(&args[2]) {
                Ok(html) => {
                    let doc = engine::parser::parse(&html);
                    let mut out = String::new();
                    doc.serialize(&mut out);
                    print!("{out}");
                }
                Err(e) => eprintln!("[fx] não foi possível ler {}: {e}", args[2]),
            },
            "--dump-css" => match std::fs::read_to_string(&args[2]) {
                Ok(css) => {
                    let sheet = engine::style::parse(&css);
                    for rule in &sheet.rules {
                        println!("{} {{", rule.selectors.join(", "));
                        for (name, value) in &rule.declarations {
                            println!("  {name}: {value};");
                        }
                        println!("}}");
                    }
                }
                Err(e) => eprintln!("[fx] não foi possível ler {}: {e}", args[2]),
            },
            "--render" if args.len() >= 5 => {
                match (
                    std::fs::read_to_string(&args[2]),
                    std::fs::read_to_string(&args[3]),
                ) {
                    (Ok(html), Ok(css)) => {
                        let gecko = gecko::GeckoEngine::new(&html, &css, 960.0);
                        let w = 960usize;
                        let h = (gecko
                            .shell
                            .frames
                            .frame(gecko.shell.frames.root)
                            .height
                            .ceil()
                            .max(200.0) as usize)
                            .min(4000);
                        match gecko.render_png(&args[4], w, h, [28, 27, 34, 255]) {
                            Ok(()) => println!(
                                "[gecko] guardado {} ({}x{}, {} comandos)",
                                args[4],
                                w,
                                h,
                                gecko.shell.display_list.len()
                            ),
                            Err(e) => eprintln!("[gecko] erro ao guardar PNG: {e}"),
                        }
                    }
                    (Err(e), _) | (_, Err(e)) => eprintln!("[fx] erro: {e}"),
                }
            }
            "--gecko-dump" if args.len() >= 4 => {
                match (
                    std::fs::read_to_string(&args[2]),
                    std::fs::read_to_string(&args[3]),
                ) {
                    (Ok(html), Ok(css)) => {
                        let gecko = gecko::GeckoEngine::new(&html, &css, 960.0);
                        print!("{}", gecko.shell.dump_frames());
                    }
                    (Err(e), _) | (_, Err(e)) => eprintln!("[fx] erro: {e}"),
                }
            }
            "--dump-layout" if args.len() >= 4 => {
                match (
                    std::fs::read_to_string(&args[2]),
                    std::fs::read_to_string(&args[3]),
                ) {
                    (Ok(html), Ok(css)) => {
                        let doc = engine::parser::parse(&html);
                        let sheet = engine::style::parse(&css);
                        let tree = engine::layout::layout(&doc, &sheet, 1280.0);
                        let mut out = String::new();
                        tree.dump(0, &mut out);
                        print!("{out}");
                    }
                    (Err(e), _) | (_, Err(e)) => eprintln!("[fx] erro: {e}"),
                }
            }
            _ => {}
        }
        if args[1].starts_with("--dump-") || args[1] == "--render" || args[1] == "--gecko-dump" {
            return;
        }
    }

    // Extensões passadas por linha de comando: --load-extension <pasta>
    let mut cli_extensions: Vec<PathBuf> = Vec::new();
    let mut i = 1;
    while i + 1 < args.len() {
        if args[i] == "--load-extension" {
            cli_extensions.push(PathBuf::from(&args[i + 1]));
            i += 2;
        } else {
            i += 1;
        }
    }

    let data_dir = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("FirefoxRS");

    let event_loop: EventLoop<UserEvent> = EventLoopBuilder::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Firefox RS")
        .with_decorations(false)
        .with_resizable(true)
        .with_inner_size(PhysicalSize::new(1280, 800))
        .build(&event_loop)
        .expect("[fx] não foi possível criar a janela");

    let scale = window.scale_factor();
    let size = window.inner_size();
    let width = size.width;
    let height = size.height;

    let chrome_proxy = proxy.clone();
    let chrome = WebViewBuilder::new()
        .with_html(chrome_html())
        .with_bounds(Rect {
            position: Position::Physical(PhysicalPosition::new(0, 0)),
            size: Size::Physical(PhysicalSize::new(width, (CHROME_HEIGHT * scale) as u32)),
        })
        .with_ipc_handler(move |req| {
            let _ = chrome_proxy.send_event(UserEvent::Ui(req.body().clone()));
        })
        .build_as_child(&window)
        .expect("[fx] não foi possível criar a interface");

    let mut browser = Browser {
        window,
        chrome,
        tabs: Vec::new(),
        active: 0,
        next_id: 1,
        width,
        height,
        scale,
        dragging: None,
        proxy,
        data_dir,
        extensions: Vec::new(),
        web_request_rules: Vec::new(),
        context_menus: Vec::new(),
        notifications: Vec::new(),
        next_download_id: 1,
        content_init: CONTENT_INIT.to_string(),
    };

    if let Ok(v) = wry::webview_version() {
        println!("[fx] motor de renderização: {v}");
    }
    println!("[fx] Firefox RS iniciado. Fase 1 — shell + WebView2 + WebExtensions.");

    // Restaurar extensões guardadas e carregar as passadas por CLI.
    let list_path = browser.data_dir.join("extensions.json");
    let saved: Vec<String> = std::fs::read_to_string(&list_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    for path in saved {
        browser.load_extension(Path::new(&path));
    }
    for path in &cli_extensions {
        browser.load_extension(path);
    }

    // (Os content scripts já foram acrescentados por `load_extension`.)

    browser.add_tab(None);

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::UserEvent(event) => match event {
                UserEvent::Ui(message) => browser.handle_ui(&message),
                UserEvent::ExtensionApi { ext_id, body } => {
                    browser.handle_extension_api(&ext_id, &body);
                }
                UserEvent::Title { id, title } => {
                    let mut changed = false;
                    if let Some(tab) = browser.tabs.iter_mut().find(|t| t.id == id)
                        && tab.title != title
                    {
                        tab.title = title;
                        changed = true;
                    }
                    if changed {
                        browser.sync_ui();
                    }
                }
                UserEvent::Loaded { id, url } => {
                    let mut changed = false;
                    if let Some(tab) = browser.tabs.iter_mut().find(|t| t.id == id) {
                        tab.loading = false;
                        if !url.is_empty()
                            && url != "about:blank"
                            && !url.starts_with("data:")
                            && !url.starts_with("http://wry.")
                        {
                            tab.url = url;
                        }
                        changed = true;
                    }
                    if changed {
                        browser.sync_ui();
                        let info = browser
                            .tab_json(browser.tabs.iter().position(|t| t.id == id).unwrap_or(0));
                        browser.notify_extensions(
                            "tabs.onUpdated",
                            json!({
                                "tabId": info["id"],
                                "changeInfo": { "status": "complete" },
                                "tab": info
                            }),
                        );
                        browser.notify_extensions(
                            "webNavigation.onCompleted",
                            json!({ "tabId": info["id"], "url": info["url"], "frameId": 0 }),
                        );
                    }
                }
            },
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                browser.width = size.width;
                browser.height = size.height;
                browser.scale = browser.window.scale_factor();
                browser.layout();
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
