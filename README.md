# Firefox RS

Projeto de **longo prazo** com uma meta ambiciosa: **reconstruir o Firefox em Rust**,
começando pelo motor (`gecko/`) e pelo host de extensões WebExtensions, usando
o WebView2 provisoriamente onde o motor ainda não chega.

## Progresso estimado

| Subsistema | Cobertura aproximada |
|---|---|
| Shell / UI (aparência Firefox Proton) | ~35% |
| WebExtensions (APIs e eventos) | ~15% |
| Gecko: HTML/DOM | ~15% |
| Gecko: CSS / cascata | ~20% |
| Gecko: Layout / Frames / Reflow | ~10% |
| Gecko: Pintura / DisplayList | ~5% |
| Gecko: JavaScript | 0% (provisório via WebView2) |
| Gecko: Rede / cache / cookies | 0% (provisório via WebView2) |
| Gecko: compositor / GPU / a11y | 0% (provisório via WebView2) |
| **Total do Firefox completo** | **~10%** |
| **Browser utilizável hoje (com WebView2)** | **~35%** |

## Realidade (importante)

O Firefox verdadeiro é o **Gecko**: ≈30 milhões de linhas, maioritariamente C++,
com 25 anos de trabalho e milhares de engenheiros. Nem a Mozilla conseguiu
reescrevê-lo em Rust (o projeto Servo ficou pelo caminho). Portanto:

- **Meta:** chegar, ao longo de anos, a um browser completo escrito em Rust.
- **Hoje (Fase 1):** um browser **real e funcional** em Rust, com interface
  inspirada no Firefox. O motor de renderização é o **WebView2 do Edge**
  (via `wry`), não o Gecko. Isto dá-nos uma base que funciona já, enquanto
  construímos as peças do motor em Rust.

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
- Tokenizer HTML5 (tags, atributos, entidades, comentários, doctype)
- Texto raw em `script`/`style`/`title`, elementos void, fecho implícito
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
- Texto como wireframe tipográfico (glyph blocks, até integração de fontes)
- **Primeira renderização 100% Rust, sem WebView2:**
  `firefox-rs --render ficheiro.html ficheiro.css saida.png`

**Motor Gecko (`gecko/`):**
- `Dom` com IDs estáveis, `querySelector` e eventos com bubbling
- `PresShell`: coordena DOM → cascata → `FrameTree` (Reflow) → `DisplayList` → PNG
- `ResourceLoader` (memória e ficheiros locais), base para rede/cache
- 40 testes no workspace (`cargo test --workspace`)
- Diagnóstico: `--gecko-dump`, `--render`, `--dump-html`, `--dump-css`, `--dump-layout`

## Estrutura

```
firefox-rs/                  # workspace Cargo
├── Cargo.toml
├── gecko/                   # MOTOR Gecko em Rust (crate independente)
│   ├── src/
│   │   ├── dom.rs           # DOM indexado + eventos (bubbling)
│   │   ├── parser.rs        # Tokenizer HTML5 + construção de árvore
│   │   ├── style.rs         # CSS, selectores, cascata, herança
│   │   ├── layout.rs        # Box model, fluxo, unidades
│   │   ├── frame.rs         # Árvore de Frames (nsIFrame) + Reflow
│   │   ├── pres_shell.rs    # PresShell (coordena DOM→Style→Reflow→Paint)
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

## Ícones

Os ícones em `assets/icons/` são os **oficiais do Firefox**, obtidos de
`mozilla/gecko-dev` (MPL-2.0, ver `assets/icons/LICENSE.md`) e usados
**provisoriamente** até existir um ícone próprio do Firefox RS.
São embutidos no HTML via `src/icons.rs`.

## Licença

Código próprio. Dependências: MIT/Apache-2.0 (`tao`, `wry`, `serde_json`, `png`).
Ícones oficiais Mozilla: MPL-2.0 (`assets/icons/LICENSE.md`).
