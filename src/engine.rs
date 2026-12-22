//! Núcleo do motor — ponto de partida para a substituição progressiva do
//! WebView2 por componentes escritos em Rust.
//!
//! Na Fase 1 este módulo só normaliza URLs. Os módulos `parser`, `style`,
//! `layout`, `script` e `net` estão esboçados com as fronteiras que um motor
//! tipo Gecko/Servo precisa. Cada fase do ROADMAP preenche um destes módulos.

/// Codifica uma string para uso em query string (application/x-www-form-urlencoded).
fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push('+'),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Transforma o que o utilizador escreveu na barra de endereço num URL.
///
/// - `exemplo.pt`           -> `https://exemplo.pt`
/// - `http://...`           -> mantém
/// - texto com espaços      -> pesquisa no DuckDuckGo
/// - `home:`                -> página inicial local
pub fn normalize_url(input: &str) -> String {
    let value = input.trim();

    if value.is_empty() || value.eq_ignore_ascii_case("about:home") {
        return super::HOME_URL.to_string();
    }

    if value.eq_ignore_ascii_case("home:") || value.eq_ignore_ascii_case("home") {
        return super::HOME_URL.to_string();
    }

    let lower = value.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
    {
        return value.to_string();
    }

    // Parece um domínio: navegar diretamente.
    if value.contains('.') && !value.contains(' ') {
        return format!("https://{value}");
    }

    // Caso contrário é uma pesquisa.
    format!("https://duckduckgo.com/?q={}", url_encode(value))
}

/// Formato simplificado do URL na barra de endereço, como o Firefox:
/// `https://www.github.com/diego/` -> `github.com/diego/`
pub fn display_url(url: &str) -> String {
    let mut s = url;
    for scheme in ["https://", "http://", "file://"] {
        if let Some(rest) = s.strip_prefix(scheme) {
            s = rest;
            break;
        }
    }
    if let Some(rest) = s.strip_prefix("www.") {
        s = rest;
    }
    if s == "home:" {
        return String::new();
    }
    if let Some(rest) = s.strip_suffix('/') {
        if !rest.contains('/') {
            return rest.to_string();
        }
    }
    s.to_string()
}

// ---------------------------------------------------------------------------
// Esqueleto do motor (Fase 2+)
// ---------------------------------------------------------------------------

/// Tokenizer HTML5 + construção de árvore DOM (Fase 2).
pub mod parser;

/// Parser CSS, seletores e cascata (Fase 3).
pub mod style;

/// Layout: converte a árvore de estilos numa árvore de caixas com posições.
#[allow(dead_code)]
pub mod layout {
    /// TODO(Fase 4): box model, fluxo normal, flexbox, grid e texto.
    pub fn layout(_tree: &crate::engine::parser::Node) {}
}

/// Runtime de JavaScript.
#[allow(dead_code)]
pub mod script {
    /// TODO(Fase 5): integrar um motor JS (por exemplo Boa ou deno_core)
    /// e expor a binding DOM.
    pub fn evaluate(_source: &str) {}
}

/// Camada de rede (HTTP/HTTPS, cache, cookies).
#[allow(dead_code)]
pub mod net {
    /// TODO(Fase 6): cliente HTTP, cache HTTP, cookies e segurança de origem.
    pub fn fetch(_url: &str) {}
}

#[cfg(test)]
mod tests {
    use super::normalize_url;

    #[test]
    fn domains_get_https() {
        assert_eq!(normalize_url("example.com"), "https://example.com");
    }

    #[test]
    fn searches_use_duckduckgo() {
        assert_eq!(
            normalize_url("como fazer pão"),
            "https://duckduckgo.com/?q=como+fazer+p%C3%A3o"
        );
    }

    #[test]
    fn display_url_is_simplified() {
        assert_eq!(super::display_url("https://www.github.com/"), "github.com");
        assert_eq!(
            super::display_url("https://github.com/diego/"),
            "github.com/diego/"
        );
        assert_eq!(super::display_url("home:"), "");
    }

    #[test]
    fn scheme_is_preserved() {
        assert_eq!(
            normalize_url("http://localhost:8080"),
            "http://localhost:8080"
        );
    }
}
