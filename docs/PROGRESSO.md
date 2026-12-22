# Registo de progresso

## 2026-12-21 / 22 — Fase 1: shell funcional ✅

- Toolchain Rust 1.100.1 instalada (MSVC + Windows SDK)
- Projeto `firefox-rs` criado com `tao` 0.38 + `wry` 0.58
- Janela sem decoração nativa, arrastável, com botões minimizar/maximizar/fechar
- Interface estilo Firefox em HTML/CSS/JS com comunicação IPC
- Abas múltiplas, barra de endereço, voltar/avante/recarregar/página inicial
- Atalhos: `Ctrl+T`, `Ctrl+W`, `Ctrl+L`, `Ctrl+R`, `Ctrl+1..3`
- Normalização de URLs + pesquisa DuckDuckGo
- `engine.rs` com fronteiras para os módulos do motor (Fase 2+)
- Documentação: `README.md`, `ROADMAP.md`, `ARQUITETURA.md`
- Verificado: compilação, 3 testes unitários, arranque real com WebView2 159

## 2026-12-22 — Fase 2 (início): parser HTML + DOM ✅

- `src/engine/parser.rs`: tokenizer HTML5 + construção de árvore DOM
  - tags, atributos quotation/unquoted, entidades (`&amp;`, `&#65;`, `&#x1F600;`)
  - comentários, doctype, elementos void, fecho implícito de `<p>`
  - texto raw em `script`/`style`/`title`/`textarea`
  - estrutura implícita `html`/`head`/`body`, serialização HTML
- Comando `firefox-rs --dump-html <ficheiro>` para inspecionar o DOM
- 11 testes unitários a passar
- Bug corrigido: `<body>` implícito não era criado após fechar `<head>`

## 2026-12-22 — Aparência Firefox Proton ✅

- Reescrita da `ui/chrome.html`: tema escuro Proton, separador ativo fundido
  com a toolbar, ícones SVG (voltar, avançar, recarregar, casa, escudo,
  cadeado, estrela, menu, controlos de janela), favicon em gradiente
- `ui/home.html` reescrita no estilo `about:newtab` (barra de pesquisa + Atalhos)
- URL simplificada na barra (`github.com` em vez de `https://github.com/`)
- Botão de página inicial adicionado à toolbar
- Verificado por captura de ecrã da janela

## 2026-12-22 — Fase 3 (início): CSS + cascata ✅

- `src/engine/style.rs`: parser de folhas de estilo
  - regras, selectores, declarações, strings, funções `url(...)`, at-rules
  - separador de declarações que respeita strings e parênteses (bug corrigido)
  - seletores compostos (`tag`, `.classe`, `#id`, `[attr=valor]`)
  - especificidade e cascata básica
- Comando `firefox-rs --dump-css <ficheiro>`
- 16 testes unitários a passar, build sem warnings

## Próximos passos

- Fase 2: mais tree construction (tabelas, formulários), html5lib-tests
- Fase 3: combinadores (` descendant`, `>`, `+`), `@media`, herança
- Fase 4: layout (box model, fluxo, flexbox)
