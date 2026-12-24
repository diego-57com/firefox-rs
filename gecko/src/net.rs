//! Camada de rede do Gecko (`nsIChannel`, cache HTTP, cookies).
//!
//! Fase atual: HTTP/1.1 + HTTPS via `ureq`, cache em memória com validação
//! simples, cookie jar com `Set-Cookie`, e `NetworkLoader` que implementa
//! `ResourceLoader`. Fases seguintes: HTTP/2, HTTP/3, cache em disco, HSTS,
//! CORS e isolamento de processos.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Resource {
    pub url: String,
    pub mime: String,
    pub body: Vec<u8>,
    pub status: u16,
    pub headers: HashMap<String, String>,
}

impl Resource {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub trait ResourceLoader {
    fn load(&self, url: &str) -> Result<Resource, String>;
}

#[derive(Debug, Default)]
pub struct MemoryLoader {
    resources: HashMap<String, Resource>,
}

impl MemoryLoader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, url: &str, mime: &str, body: impl Into<Vec<u8>>) {
        self.resources.insert(
            url.to_string(),
            Resource {
                url: url.to_string(),
                mime: mime.to_string(),
                body: body.into(),
                status: 200,
                headers: HashMap::new(),
            },
        );
    }
}

impl ResourceLoader for MemoryLoader {
    fn load(&self, url: &str) -> Result<Resource, String> {
        self.resources
            .get(url)
            .cloned()
            .ok_or_else(|| format!("recurso não encontrado: {url}"))
    }
}

#[derive(Debug, Default)]
pub struct FileLoader;

impl ResourceLoader for FileLoader {
    fn load(&self, url: &str) -> Result<Resource, String> {
        let path = url.strip_prefix("file://").unwrap_or(url);
        if Path::new(path).is_absolute() && !path.contains("..") {
            let body = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            let mime = if path.ends_with(".html") || path.ends_with(".htm") {
                "text/html"
            } else if path.ends_with(".css") {
                "text/css"
            } else {
                "application/octet-stream"
            };
            Ok(Resource {
                url: url.to_string(),
                mime: mime.to_string(),
                body,
                status: 200,
                headers: HashMap::new(),
            })
        } else {
            Err(format!("caminho inválido: {url}"))
        }
    }
}

/// Entrada de cache HTTP em memória.
#[derive(Debug, Clone)]
struct CacheEntry {
    resource: Resource,
    stored: Instant,
    ttl: Duration,
}

#[derive(Debug, Default)]
pub struct HttpCache {
    entries: Mutex<HashMap<String, CacheEntry>>,
}

impl HttpCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, url: &str) -> Option<Resource> {
        let entries = self.entries.lock().unwrap();
        let e = entries.get(url)?;
        if e.stored.elapsed() < e.ttl {
            Some(e.resource.clone())
        } else {
            None
        }
    }

    pub fn put(&self, url: &str, resource: Resource, ttl: Duration) {
        self.entries.lock().unwrap().insert(
            url.to_string(),
            CacheEntry {
                resource,
                stored: Instant::now(),
                ttl,
            },
        );
    }

    pub fn invalidate(&self, url: &str) {
        self.entries.lock().unwrap().remove(url);
    }

    pub fn len(&self) -> usize {
        self.entries.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.lock().unwrap().is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub expires: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct CookieJar {
    cookies: Mutex<Vec<Cookie>>,
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    rest.split(&['/', ':', '?'][..])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn path_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    match rest.find('/') {
        Some(i) => rest[i..].to_string(),
        None => "/".to_string(),
    }
}

impl CookieJar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Processa cabeçalhos `Set-Cookie` de uma resposta.
    pub fn store_from_headers(&self, url: &str, headers: &HashMap<String, String>) {
        let domain = host_of(url);
        let set_cookie = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("set-cookie"));
        if let Some((_, raw)) = set_cookie {
            let mut name = None;
            let mut value = String::new();
            let mut path = "/".to_string();
            let mut cookie_domain = domain.clone();
            let mut max_age: Option<u64> = None;
            for (i, part) in raw.split(';').enumerate() {
                let part = part.trim();
                if i == 0 {
                    if let Some((n, v)) = part.split_once('=') {
                        name = Some(n.trim().to_string());
                        value = v.trim().to_string();
                    }
                } else if let Some((k, v)) = part.split_once('=') {
                    match k.trim().to_ascii_lowercase().as_str() {
                        "path" => path = v.trim().to_string(),
                        "domain" => {
                            cookie_domain = v.trim().trim_start_matches('.').to_ascii_lowercase()
                        }
                        "max-age" => max_age = v.trim().parse().ok(),
                        _ => {}
                    }
                }
            }
            if let Some(name) = name {
                let mut list = self.cookies.lock().unwrap();
                list.retain(|c| !(c.name == name && c.domain == cookie_domain && c.path == path));
                list.push(Cookie {
                    name,
                    value,
                    domain: cookie_domain,
                    path,
                    expires: max_age.map(Duration::from_secs).map(|d| Instant::now() + d),
                });
            }
        }
    }

    /// Devolve o valor do cabeçalho `Cookie` aplicável ao URL.
    pub fn header_for(&self, url: &str) -> Option<String> {
        let domain = host_of(url);
        let path = path_of(url);
        let now = Instant::now();
        let mut list = self.cookies.lock().unwrap();
        list.retain(|c| c.expires.map(|e| e > now).unwrap_or(true));
        let pairs: Vec<String> = list
            .iter()
            .filter(|c| {
                (domain == c.domain || domain.ends_with(&format!(".{}", c.domain)))
                    && path.starts_with(&c.path)
            })
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        if pairs.is_empty() {
            None
        } else {
            Some(pairs.join("; "))
        }
    }

    pub fn len(&self) -> usize {
        self.cookies.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.cookies.lock().unwrap().is_empty()
    }
}

/// Carregador de rede completo: cache → HTTP(S) → cookies.
pub struct NetworkLoader {
    pub cache: HttpCache,
    pub cookies: CookieJar,
    timeout: Duration,
}

impl Default for NetworkLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkLoader {
    pub fn new() -> Self {
        Self {
            cache: HttpCache::new(),
            cookies: CookieJar::new(),
            timeout: Duration::from_secs(15),
        }
    }

    pub fn fetch(&self, url: &str) -> Result<Resource, String> {
        if let Some(cached) = self.cache.get(url) {
            return Ok(cached);
        }
        let mut req = ureq::get(url).timeout(self.timeout);
        if let Some(cookie) = self.cookies.header_for(url) {
            req = req.set("Cookie", &cookie);
        }
        let resp = req.call().map_err(|e| format!("{url}: {e}"))?;
        let status = resp.status();
        let mut headers = HashMap::new();
        for name in resp.headers_names() {
            if let Some(val) = resp.header(&name) {
                headers.insert(name.to_ascii_lowercase(), val.to_string());
            }
        }
        self.cookies.store_from_headers(url, &headers);
        let mime = headers
            .get("content-type")
            .and_then(|v| v.split(';').next())
            .unwrap_or("application/octet-stream")
            .to_string();
        let mut body = Vec::new();
        resp.into_reader()
            .read_to_end(&mut body)
            .map_err(|e| format!("erro ao ler corpo: {e}"))?;

        // TTL simples: 60s para respostas 200 cacheáveis
        let ttl = if status == 200 && !headers.contains_key("no-store") {
            Duration::from_secs(60)
        } else {
            Duration::ZERO
        };
        let resource = Resource {
            url: url.to_string(),
            mime,
            body,
            status,
            headers,
        };
        if ttl > Duration::ZERO {
            self.cache.put(url, resource.clone(), ttl);
        }
        Ok(resource)
    }
}

impl ResourceLoader for NetworkLoader {
    fn load(&self, url: &str) -> Result<Resource, String> {
        if url.starts_with("file://") || (!url.contains("://") && Path::new(url).is_absolute()) {
            return FileLoader.load(url);
        }
        if url.starts_with("http://") || url.starts_with("https://") {
            return self.fetch(url);
        }
        Err(format!("protocolo não suportado: {url}"))
    }
}

use std::io::Read;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn memory_and_file_loaders() {
        let mut mem = MemoryLoader::new();
        mem.insert("about:home", "text/html", "<p>ok</p>");
        assert_eq!(mem.load("about:home").unwrap().text(), "<p>ok</p>");
        assert!(mem.load("about:missing").is_err());
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("index.html");
        std::fs::write(&f, "<h1>local</h1>").unwrap();
        assert_eq!(
            FileLoader
                .load(&format!("file://{}", f.display()))
                .unwrap()
                .text(),
            "<h1>local</h1>"
        );
    }

    #[test]
    fn cookie_jar_parses_and_sends() {
        let jar = CookieJar::new();
        let mut headers = HashMap::new();
        headers.insert(
            "set-cookie".into(),
            "sid=abc123; Path=/; Max-Age=3600".into(),
        );
        jar.store_from_headers("https://example.com/login", &headers);
        assert_eq!(jar.len(), 1);
        assert_eq!(
            jar.header_for("https://example.com/page").as_deref(),
            Some("sid=abc123")
        );
        assert_eq!(jar.header_for("https://other.com/page"), None);
    }

    #[test]
    fn http_fetch_and_cache_with_local_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            // Apenas 1 pedido HTTP: o segundo `fetch` deve vir do cache.
            let (mut stream, _) = listener.accept().unwrap();
            {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let body = "Olá do Gecko";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nSet-Cookie: k=v; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });
        let loader = NetworkLoader::new();
        let url = format!("http://{addr}/teste");
        let r = loader.fetch(&url).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.text(), "Olá do Gecko");
        assert_eq!(loader.cookies.header_for(&url).as_deref(), Some("k=v"));
        // Segunda chamada vem do cache (servidor só respondeu uma vez)
        let r2 = loader.fetch(&url).unwrap();
        assert_eq!(r2.text(), "Olá do Gecko");
        assert_eq!(loader.cache.len(), 1);
        server.join().unwrap();
    }
}
