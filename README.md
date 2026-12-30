# Firefox RS

Projeto de vibe coding de **longo prazo** com uma meta ambiciosa: **reconstruir o Firefox em Rust**,
começando pelo motor (`gecko/`) e pelo host de extensões WebExtensions, usando
o WebView2 provisoriamente onde o motor ainda não chega.

## Progresso estimado

| Subsistema | Cobertura aproximada |
|---|---|
| Shell / UI (Proton: ícones e tokens oficiais) | ~45% |
| WebExtensions (APIs, eventos, `webRequest`, `scripting`, `contextMenus`, `downloads`, `notifications`) | ~30% |
| Gecko: HTML/DOM (tokenizer WHATWG 100%; tree construction WPT 1967/1967 elegíveis, inclui fragmentos e scripting flag) | ~30% |
| Gecko: CSS / cascata | ~20% |
| Gecko: Layout / Frames / Reflow (flexbox, inline, incremental) | ~18% |
| Gecko: Pintura / DisplayList / fontes reais | ~15% |
| Gecko: JavaScript (`boa_engine` + bindings DOM, `<script>` inline) | ~4% |
| Gecko: Rede / cache / cookies (HTTP HTTPS, cache, CookieJar) | ~8% |
| Gecko: compositor / GPU / a11y | 0% (provisório via WebView2) |
| **Total do Firefox completo** | **~20%** |
| **Browser utilizável hoje (com WebView2)** | **~45%** |

## O que já funciona

**Fase 1 — Shell funcional:**
- Janela própria estilo Firefox (sem barra de título do Windows)
- Múltiplas abas, abrir/fechar/selecionar
- Barra de endereço: domínios viram `https://`, texto vira pesquisa
- Voltar, avançar, recarregar, página inicial
- Pesquisa integrada na nova aba
- Atalhos: `Ctrl+T`, `Ctrl+W`, `Ctrl+L`, `Ctrl+R`, `Ctrl+1..3`
- Arrasto da janela, minimizar/maximizar/fechar
- Estado centralizado no Rust; a interface é apenas uma "view"

**Fase 2 — Parser HTML + DOM (em curso):**
- Tokenizer HTML5 incremental (tags, atributos, entidades, comentários,
  doctype, instruções de processamento, CDATA em conteúdo foreign)
- Texto raw em `script`/`style`/`title`, elementos void, fecho implícito
- Conteúdo foreign SVG/MathML com namespaces, ajustes de nomes e pontos de
  integração HTML, e *breakout* para HTML
- `<template>` completo: *template contents* próprio, modos de inserção
  (`in template`), templates aninhados, foster parenting dentro do conteúdo e
  interação com `form`/`plaintext`, expostos como filhos na API pública
- Fragment parsing (`parse_fragment`): contextos HTML/SVG/MathML, *adjusted
  current node*, estados iniciais do tokenizer (RCDATA/RAWTEXT/script/plaintext
  sem *appropriate end tag*), regras de `select`/tabelas/`template`/foreign e
  `#document-fragment` a 100% (206 casos)
- *Scripting flag* (`parse_with_scripting` / `parse_fragment_with_scripting`):
  `<noscript>` em `head` (modo `in head noscript` quando desativado, RAWTEXT
  quando ativado), `<noscript>` em `body` e contexto de fragmento `noscript`
- Estrutura implícita `html`/`head`/`body`, serialização de volta a HTML
- Utilitário: `firefox-rs --dump-html ficheiro.html`

**Fase 3 — CSS + cascata:**
- Parser de regras, declarações, strings, funções e at-rules
- Seletores compostos e combinadores (` `, `>`, `+`), especificidade
- Cascata e herança de propriedades
- Utilitário: `firefox-rs --dump-css ficheiro.css`

**Fase 4 — Layout (início):**
- Box model (margin, border, padding), unidades `px`/`%`/`em`/`rem`
- Fluxo em bloco, `display: none`, quebra simples de linhas de texto
- Integração DOM + CSS → árvore de caixas com coordenadas
- Utilitário: `firefox-rs --dump-layout ficheiro.html ficheiro.css`

**Fase 5 — Pintura (início):**
- Display list + rasterizador software RGBA + exportação PNG (`png` crate)
- Cores CSS (`#rgb`, `#rrggbb`, `rgb()`, `rgba()`, nomes), fundos, bordas
- Texto real com fontes do sistema (`fontdue`), com fallback wireframe
- **Renderização 100% Rust, sem WebView2:**
  `firefox-rs --render ficheiro.html ficheiro.css saida.png`

**Motor Gecko (`gecko/`):**
- `Dom` com IDs estáveis, `querySelector` e eventos com bubbling
- `PresShell`: coordena DOM → cascata → `FrameTree` (Reflow) → `DisplayList` → PNG
- Reflow incremental, flexbox, fluxo inline, `FontBook`
- `ResourceLoader` (memória e ficheiros locais), base para rede/cache
- `net`: HTTP/HTTPS (`ureq`), cache HTTP, `CookieJar`, `NetworkLoader`
- `js`: runtime JavaScript (`boa_engine`) + bindings DOM (`window`, `document`,
  `console`, `setTimeout`/`clearTimeout`, `Promise`/job queue, `createElement`,
  `createTextNode`, `appendChild`, `removeChild`, `querySelector`/`querySelectorAll` com descendentes,
  `getElementById`, `textContent`, `id`, `className`, `classList`,
  `getAttribute`/`setAttribute`, `addEventListener`, `document.title`,
  `localStorage`, `sessionStorage`, `fetch` e `XMLHttpRequest` reais sobre `NetworkLoader`),
  execução de `<script>` inline com reflow após mutações
- `entities`: tabela oficial WHATWG (2231 entidades), correspondência mais
  longa, referências numéricas com remapeamento Windows-1252 e regras de atributo
- `tree`: construção de árvore HTML5 em arena (modos de inserção, *adoption
  agency*, *foster parenting*, *active formatting elements*, quirks mode,
  frameset-ok, ruby, select/`<selectedcontent>`, conteúdo foreign SVG/MathML
  com namespaces, ajustes de nomes, pontos de integração HTML e *breakout*,
  conteúdo de `<template>` com `TemplateContents` interno, `Mode::InTemplate`
  e pilha de modos de template, foster parenting no conteúdo do template e
  ponteiro de `form` isolado dentro de templates, fragment parsing com
  `fragment_context`/`adjusted_current` e regras de contexto por modo,
  *scripting flag* com modo `InHeadNoscript` e `<noscript>` RAWTEXT quando
  ativado) —
  **1967/1967 (100%)** nos casos elegíveis dos testes `.dat` da WPT (1725
  documentos + 206 fragmentos + 36 casos de `<noscript>`/scripting flag:
  DOCTYPE com quirks/limited-quirks, comentários, instruções de processamento,
  conteúdo foreign, template e fragmentos; 6 casos ignorados, todos
  `#script-on` com execução de `<script>` durante a análise)
- `parser`: tokenizer incremental (`Tokenizer`/`TokenizerState`) com mudanças de
  estado pedidas pelo tree builder (RCDATA/RAWTEXT/script/plaintext), incluindo
  `FragmentText` para contextos de fragmento sem *appropriate end tag*, secções
  CDATA em conteúdo foreign (em HTML viram comentário *bogus*), instruções de
  processamento `<?target data?>` (alvos `xml`/`xml-stylesheet` e sintaxe
  inválida viram comentários *bogus*; EOF descarta a PI incompleta),
  `Node::ProcessingInstruction` serializado como `<?target data?>`, namespace
  em `Node::Element` (`Html`/`Svg`/`MathMl`), serialização que só trata
  elementos HTML como void, `parse_fragment(html, ns, contexto)` e
  `parse_with_scripting`/`parse_fragment_with_scripting`
- `dom`/`frame`/`layout`: propagação do namespace dos elementos; elementos
  criados por script ficam no namespace HTML
- `webext`: funções puras do host verificadas por `rust-anything` (404 casos +
  158 held-out), integradas nos handlers `runtime.getURL`, `tabs.remove`,
  `contextMenus.create` e `notifications.create` do `.exe`
- `font`: cadeia de fallback (Segoe UI / Symbols / Emoji / DejaVu)
- 66 testes no workspace (`cargo test --workspace`)
- Diagnóstico: `--gecko-dump`, `--render`, `--dump-html`, `--dump-css`, `--dump-layout`

## Estrutura

```
firefox-rs/                  # workspace Cargo
├── Cargo.toml
├── gecko/                   # MOTOR Gecko em Rust (crate independente)
│   ├── src/
│   │   ├── dom.rs           # DOM indexado + eventos (bubbling)
│   │   ├── entities.rs      # Tabela WHATWG de entidades nomeadas (2231)
│   │   ├── parser.rs        # Tokenizer HTML5 + entidades
│   │   ├── tree.rs          # Construção de árvore HTML5 (arena, modos, adoption)
│   │   ├── style.rs         # CSS, selectores, cascata, herança
│   │   ├── layout.rs        # Box model, fluxo, unidades
│   │   ├── frame.rs         # Árvore de Frames (nsIFrame) + Reflow
│   │   ├── pres_shell.rs    # PresShell (coordena DOM→Style→Reflow→Paint)
│   │   ├── webext.rs        # Helpers WebExtensions verificados (gate 404/404)
│   │   ├── font.rs          # FontBook + rasterização de glifos (fontdue)
│   │   ├── js.rs            # Runtime JS (Boa) + bindings DOM
│   │   ├── paint.rs         # DisplayList + rasterizador RGBA/PNG
│   │   └── net.rs           # ResourceLoader (memória/ficheiros)
│   └── tests/               # Integração do motor
├── src/
│   ├── main.rs              # loop de eventos, janelas, abas, IPC
│   ├── engine.rs            # re-exports do crate gecko + URL
│   ├── extensions.rs        # Host WebExtensions (manifest, shim, storage)
│   └── icons.rs             # Ícones oficiais do Firefox (provisórios)
├── examples/hello-ext/      # Extensão WebExtensions de exemplo
├── assets/icons/            # Ícones oficiais Mozilla (MPL-2.0)
├── ui/
│   ├── chrome.html          # barra de interface (HTML/CSS/JS)
│   └── home.html            # página de nova aba
└── docs/
    ├── ROADMAP.md           # fases do projeto
    ├── ARQUITETURA.md       # arquitetura alvo
    └── PROGRESSO.md         # registo de marcos
```

## Extensões WebExtensions (novo)

O browser inclui um **host de extensões WebExtensions** ligado ao Browser Core
em Rust:

- `manifest.json` V2 e V3 (background scripts/page/service_worker, content_scripts)
- `browser.*` e `chrome.*` com Promises sobre IPC
- APIs: `runtime`, `tabs`, `storage.local`, `action`/`browserAction`, `i18n`, `permissions`
- Eventos: `tabs.onCreated/onRemoved/onUpdated/onActivated`, `runtime.onInstalled/onMessage`, `webNavigation.onCommitted/onCompleted`
- Storage persistente por extensão em `%LOCALAPPDATA%\FirefoxRS\extensions\<id>\storage.json`
- `webRequest.onBeforeRequest/onCompleted` + bloqueio/redirecionamento declarativo
- `scripting.executeScript` / `insertCSS`
- `contextMenus.create/remove/removeAll/onClicked`, `downloads.download/onCreated/onCompleted`,
  `notifications.create/clear/getAll/onClicked/onClosed`
- Painel "Extensões e temas" no menu (listar, ativar/desativar, carregar pasta)
- Carregamento por CLI: `firefox-rs.exe --load-extension <pasta>`
- Extensão de exemplo funcional: `examples/hello-ext/`

## Como correr (Windows)

Requisitos: Rust (edition 2024, Rust ≥ 1.92) e Microsoft Edge/WebView2 Runtime.

**Executável já compilado:**
```
C:\Users\Diego\Documents\Projeto Padrão\firefox-rs\target\debug\firefox-rs.exe
```
(ou `.\run.ps1` para compilar e abrir)

Com extensão de exemplo:
```powershell
.\target\debug\firefox-rs.exe --load-extension ".\examples\hello-ext"
```

Para build otimizado:

```powershell
cargo build --release
.\target\release\firefox-rs.exe
```

## Como funciona

A interface é HTML/CSS/JS desenhada como o Firefox e corre dentro de uma
`WebView` filha (`build_as_child`). Cada aba é outra `WebView` filha posicionada
abaixo da barra de ferramentas. A comunicação usa o canal IPC do `wry`:

```js
window.ipc.postMessage(JSON.stringify({ cmd: 'navigate', value: 'example.com' }));
```

O Rust recebe o JSON, executa a ação e devolve o estado completo à interface:

```js
window.__fx.applyState({ tabs: [...], url: '...', canBack: true, ... });
```

Assim, a verdade está sempre no Rust — importante quando o motor for
substituído nas fases seguintes.

## Documentação

- [Roteiro (fases)](docs/ROADMAP.md)
- [Arquitetura alvo](docs/ARQUITETURA.md)
- [Ferramentas, skills e verificação da migração](docs/FERRAMENTAS.md)

## Ícones

Os ícones em `assets/icons/` são os **oficiais do Firefox**, obtidos de
`mozilla/gecko-dev` (MPL-2.0, ver `assets/icons/LICENSE.md`) e usados
**provisoriamente** até existir um ícone próprio do Firefox RS.
São embutidos no HTML via `src/icons.rs`.

## Licença

Código próprio. Dependências: MIT/Apache-2.0 (`tao`, `wry`, `serde_json`, `png`, `boa_engine`).
Ícones oficiais Mozilla: MPL-2.0 (`assets/icons/LICENSE.md`).
