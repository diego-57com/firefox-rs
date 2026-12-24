//! Ícones oficiais do Firefox (Mozilla, MPL-2.0), embutidos no binário.
//!
//! Fonte: https://github.com/mozilla/gecko-dev/tree/master/browser/themes/shared/icons
//! e browser/branding/official/content/about-logo.svg.
//! Usados provisoriamente até existir um ícone próprio do Firefox RS.

/// (id do `<symbol>`, viewBox, conteúdo SVG)
const ICONS: &[(&str, &str, &str)] = &[
    (
        "fx-back",
        "0 0 16 16",
        include_str!("../assets/icons/back.svg"),
    ),
    (
        "fx-forward",
        "0 0 16 16",
        include_str!("../assets/icons/forward.svg"),
    ),
    (
        "fx-home",
        "0 0 16 16",
        include_str!("../assets/icons/home.svg"),
    ),
    (
        "fx-menu",
        "0 0 16 16",
        include_str!("../assets/icons/menu.svg"),
    ),
    (
        "fx-new-tab",
        "0 0 16 16",
        include_str!("../assets/icons/new-tab.svg"),
    ),
    (
        "fx-bookmark",
        "0 0 16 16",
        include_str!("../assets/icons/bookmark.svg"),
    ),
    (
        "fx-bookmark-hollow",
        "0 0 16 16",
        include_str!("../assets/icons/bookmark-hollow.svg"),
    ),
    (
        "fx-shield",
        "0 0 16 16",
        include_str!("../assets/icons/tracking-protection.svg"),
    ),
    (
        "fx-reload",
        "0 0 16 16",
        include_str!("../assets/icons/reload.svg"),
    ),
    (
        "fx-close",
        "0 0 16 16",
        include_str!("../assets/icons/close.svg"),
    ),
    (
        "fx-plus",
        "0 0 16 16",
        include_str!("../assets/icons/plus.svg"),
    ),
    (
        "fx-minus",
        "0 0 16 16",
        include_str!("../assets/icons/minus.svg"),
    ),
    (
        "fx-search",
        "0 0 16 16",
        include_str!("../assets/icons/search-glass.svg"),
    ),
    (
        "fx-fox",
        "0 0 512 512",
        include_str!("../assets/icons/about-logo.svg"),
    ),
];

/// Converte um ficheiro SVG num `<symbol>` reutilizável.
fn to_symbol(id: &str, view_box: &str, svg: &str) -> String {
    let mut body = String::new();
    let mut rest = svg;
    // Remover comentários
    while let Some(start) = rest.find("<!--") {
        if let Some(end) = rest[start..].find("-->") {
            body.push_str(&rest[..start]);
            rest = &rest[start + end + 3..];
        } else {
            break;
        }
    }
    body.push_str(rest);

    if let Some(open_end) = body.find('>') {
        body = body[open_end + 1..].to_string();
    }
    if let Some(close) = body.rfind("</svg>") {
        body.truncate(close);
    }
    format!("<symbol id=\"{id}\" viewBox=\"{view_box}\">{body}</symbol>")
}

/// Bloco `<defs>` com todos os ícones oficiais para inserir no HTML da UI.
pub fn definitions() -> String {
    let mut out = String::from(
        "<svg width=\"0\" height=\"0\" style=\"position:absolute\" aria-hidden=\"true\"><defs>",
    );
    for (id, view_box, svg) in ICONS {
        out.push_str(&to_symbol(id, view_box, svg));
    }
    out.push_str("</defs></svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_include_official_icons() {
        let defs = definitions();
        assert!(defs.contains("id=\"fx-fox\""));
        assert!(defs.contains("id=\"fx-back\""));
        assert!(defs.contains("id=\"fx-reload\""));
        assert!(!defs.contains("context-fill"));
        assert!(!defs.contains("<!--"));
    }
}
