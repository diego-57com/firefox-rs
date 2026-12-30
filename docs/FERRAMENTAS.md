# Ferramentas, skills e verificação da migração

Este documento regista as ferramentas investigadas e instaladas para apoiar a
migração do Firefox para Rust, bem como a **confirmação objetiva** do estado
real (não está 100% funcional).

## Instalado nesta máquina

| Ferramenta | Versão | Função na migração | Estado |
|---|---|---|---|
| `git` (MinGit no PATH do utilizador) | 2.56.1 | Controlo de versões | ✅ |
| `gh` (GitHub CLI, winget) | 2.108.0 | Issues/PRs/releases/autenticação | ✅ instalado, ⚠️ sem login |
| `python` (winget) | 3.13.17 | Runner de `web-platform-tests`, drivers C do `rust-anything` | ✅ |
| `node` LTS (winget) | 26.15.1 | Verificação diferencial JS/TS, WPT/test262 | ✅ |
| `rust-anything` (release Windows, SHA-256 verificado) | 6.4.0 | **Verificação diferencial**: gravar comportamento do original, portar para Rust, `diff`/`gate` | ✅ `doctor`: todos os requisitos OK |
| `rust-anything` MCP (41 ferramentas) + skill OpenCode | 6.4.0 | Integração no agente (`analyze`, `bridge`, `record`, `diff`, `gate`, `app_*`, `obligations_*`) | ✅ instalado em `C:\Users\Diego\.config\opencode\` |
| `clippy` + `rustfmt` (rustup) | 1.100.1 | Gate de qualidade Rust | ✅ |
| `html5lib-tests` (suite oficial) | main | Conformidade do tokenizer/tree builder HTML5 | ✅ em `%USERPROFILE%\firefox-rs-tools\html5lib-tests` |

### Ligação ao repositório indicado (`erkamyaman/rust-anything`)

`https://github.com/erkamyaman/rust-anything` (MIT, 18.2k ★) é uma CLI de
**migração verificada passo a passo**: grava entradas/saídas do programa
original, porta uma unidade de cada vez para Rust e aplica um `gate` (fmt,
clippy `-D warnings`, testes, diff de casos gravados, *held-out* inputs).
Tem servidor MCP (`rust-anything mcp`), skill para agentes e fluxo *whole-app*
(`app_record` → `app_front_door` → `app_wire` → `app_lift`).

Antes: `rust-anything analyze .` devolvia **0 unidades portáveis**, porque o
código-fonte é Rust e o JS da UI/shim estava embutido em `ui/*.html` e
`src/extensions.rs` (via `include_str!`).

**Resolvido:** o JS foi extraído para `ui/chrome.js`, `ui/content_init.js`,
`ui/ext-shim.js` e `ui/api-helpers.js`, injetados em tempo de compilação via
`include_str!` (comportamento do WebView2 inalterado). `rust-anything analyze .\ui`
detecta agora 4 unidades, sendo `api-helpers.js` a primeira com exports
verificáveis.

### Primeira unidade com `gate` aprovado (`ui/rust/api-helpers-rs`)

Fluxo executado com a CLI oficial:
`bridge --kind napi --end-state bindings --allocator rusty_alloc` →
`record` → implementar `src/port.rs` → `build` → `diff` → `bench` → `gate`.

- **404/404 casos gravados** correspondem (100% de cobertura de linhas do original)
- **158 entradas *held-out*** (boundary) também correspondem
- `fmt`, `clippy -D warnings`, `cargo test`, `size` (131/131 linhas), `canary`,
  `api`, `behavior`, `recording`: **todos passaram**
- **Veredito literal do `gate`:** *"Matches the original on everything tried.
  Not shown by these tests: the conditions of api-helpers.js. rests on 1 error
  message not compared. This is a test result, not a proof. Other inputs may differ."*
- `bench`: 18,6× mais lento quando chamado através da ponte N-API (funções
  pequenas; o custo é a travessia, não o cálculo) → **não activar a ponte N-API
  para ganho de velocidade**.
- **Integrado no `.exe`:** o mesmo código está em `gecko/src/webext.rs`, sem
  ponte N-API, ligado aos handlers de extensões em `src/main.rs`; um teste do
  motor reexecuta os 404 casos gravados contra o binário.

## Suites e crates oficiais investigados (por subsystem)

| Necessidade | Recurso oficial | Aplicação em `gecko/` |
|---|---|---|
| HTML5 tokenizer/tree construction | `html5lib/html5lib-tests`, `servo/html5ever` | `parser.rs` (tokenizer próprio, 4214/4214 = 100%) + `tree.rs` (1967/1967 = 100% dos casos elegíveis, incluindo SVG/MathML, atributos com namespace, template/`content`, fragmentos e `<noscript>`/scripting flag) |
| CSS parsing/cascata/seletores | `servo/cssaparser`, `servo/selectors`, **Stylo** (já usado dentro do Firefox real) | `style.rs` |
| Layout/Frames | Servo layout, `euclid`, `taffy` (flexbox/grid) | `frame.rs`, `layout.rs` |
| JavaScript | `boa_engine` (✅ já integrado), `deno_core`/V8, `rquickjs` | `js.rs` |
| Texto/fontes | `cosmic-text`, `harfbuzz_rs`, `fontdue` (✅) | `font.rs`, `paint.rs` |
| Compositor/GPU | `webrender`, `skia-safe`, `wgpu` | por implementar |
| Rede | `ureq` (✅), `rustls`, `h2`, `quinn` (HTTP/2, HTTP/3) | `net.rs` |
| Conformidade Web | `web-platform-tests/wpt` (WPT), `tc39/test262` (JS) | validação futura |
| Compatibilidade WebExtensions | `webextensions` tests do `mozilla/gecko-dev` | `src/extensions.rs` |

## Confirmação: está 100% funcional? **Não.**

Medições executadas nesta máquina (2026-12-30):

| Verificação | Resultado |
|---|---|
| `cargo test --workspace` | ✅ 66/66 testes (64 unitários + 2 conformidade) |
| `cargo clippy --workspace --all-targets -- -D warnings` | ✅ 0 erros, 0 avisos |
| `cargo fmt --all -- --check` | ✅ limpo |
| `rust-anything doctor` | ✅ tudo o que é obrigatório está instalado |
| `html5lib-tests` tokenizer (`cargo test -p gecko --test html5lib_conformance -- --nocapture`) | ✅ **4214/4214 = 100,0%** em `Data state` incluindo `doubleEscaped` (36 casos fora desse âmbito) |
| WPT tree construction (`.dat`, `cargo test -p gecko --test html5lib_tree_construction -- --nocapture`) | ✅ **1967/1967 = 100,0%** dos casos elegíveis (comparação estrita; 6 ignorados, todos `#script-on` com execução de `<script>` durante a análise) |
| Renderização 100% Rust (`--render`) | ✅ PNG com fontes reais, tokens Proton e `<script>` executado por Boa |
| Navegação real / sites complexos | ❌ ainda depende de WebView2 |
| Compositor, GPU, a11y, input/hit-testing | ❌ 0% no motor próprio |
| Grid, tabelas, `position`, CSS moderno | ❌ por implementar |
| Motor JS completo + Web APIs (`fetch`, XMLHttpRequest, `localStorage`, `sessionStorage`, Canvas…) | ✅ alargada: `localStorage`/`sessionStorage`, `fetch` real com Promise, `XMLHttpRequest` básico, `console`/`setTimeout`/`Promise`, mutations DOM, eventos |

Estimativa atual: **~20% do Firefox completo em Rust**, **~45% de browser
utilizável hoje** com o WebView2 provisório. A meta 1:1 ainda está longe; o
`rust-anything` fornece o método para medi-la com rigor unidade a unidade
(`record` → `diff` → `gate`), em vez de estimativas manuais.

## Como reproduzir

```powershell
# instalar/verificar ferramentas
rust-anything doctor

# conformidade HTML5 (suite em %USERPROFILE%\firefox-rs-tools\html5lib-tests)
cargo test -p gecko --test html5lib_conformance -- --nocapture
cargo test -p gecko --test html5lib_tree_construction -- --nocapture

# verificação diferencial da primeira unidade JS (ui/api-helpers.js)
rust-anything analyze .\ui
rust-anything diff .\ui\rust\api-helpers-rs
rust-anything gate .\ui\rust\api-helpers-rs

# qualidade + testes
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# renderização 100% Rust (sem WebView2)
.\target\debug\firefox-rs.exe --render .\exemplo.html .\exemplo.css .\saida.png
```

## Autenticação GitHub

O commit local está feito, mas o `push origin main` foi cancelado ao pedir
credenciais (`credential helper 'manager' told us to quit`). Para concluir:

```powershell
gh auth login
git push origin main
```
