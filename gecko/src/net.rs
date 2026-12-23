//! Camada de recursos do Gecko (base para `nsIChannel` / cache / cookies).
//!
//! Fase inicial: abstração de carregamento síncrono com implementações
//! em memória e para ficheiros locais. Fases seguintes: HTTP/2, cache,
//! cookies, CORS e HSTS.

use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Resource {
    pub url: String,
    pub mime: String,
    pub body: Vec<u8>,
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
            })
        } else {
            Err(format!("caminho inválido: {url}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_loader() {
        let mut l = MemoryLoader::new();
        l.insert("about:home", "text/html", "<p>ok</p>");
        assert_eq!(l.load("about:home").unwrap().text(), "<p>ok</p>");
        assert!(l.load("about:missing").is_err());
    }

    #[test]
    fn file_loader_rejects_traversal() {
        let l = FileLoader;
        assert!(l.load("file://C:/Windows/../segredo.txt").is_err());
    }
}
