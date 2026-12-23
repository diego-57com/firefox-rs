//! Compatibilidade: o motor mudou-se para o crate `gecko/`.
//! Este módulo re-exporta os subsistemas para o browser e mantém a
//! normalização de URLs do shell.

#[allow(unused_imports)]
pub use gecko::{dom, frame, layout, net, paint, parser, pres_shell, style};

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

    if value.contains('.') && !value.contains(' ') {
        return format!("https://{value}");
    }

    format!("https://duckduckgo.com/?q={}", url_encode(value))
}

/// Formato simplificado do URL na barra de endereço, como o Firefox.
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
    fn scheme_is_preserved() {
        assert_eq!(
            normalize_url("http://localhost:8080"),
            "http://localhost:8080"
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
}
