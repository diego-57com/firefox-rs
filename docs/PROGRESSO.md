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

## 2026-12-22 — Fase 3 concluída (base) + Fase 4 iniciada ✅

- `style.rs`: combinadores (` `, `>`, `+`), especificidade, herança
  - bugs corrigidos: `;` dentro de strings/funções, `]` em `[attr]`
- `layout.rs`: box model (`margin`, `border`, `padding`), unidades
  `px`/`%`/`em`/`rem`, fluxo em bloco, `display: none`, quebra de texto
- Comando `firefox-rs --dump-layout <html> <css>`
- 24 testes unitários a passar

## 2026-12-22 — Fase 5 (início): display list + PNG ✅

- `LayoutBox` passa a transportar estilos computados e texto
- `src/engine/paint.rs`: display list (fundos, bordas, blocos de texto),
  cores CSS, rasterização RGBA com alpha compositing, exportação PNG
- Comando `firefox-rs --render <html> <css> <png>`
- **Marco:** primeira imagem gerada apenas com o motor Rust (sem WebView2)
- 27 testes unitários a passar

## 2026-12-22 — Ícones oficiais do Firefox ✅

- Importados 15 SVG de `mozilla/gecko-dev` (MPL-2.0) para `assets/icons/`
  (logótipo `about-logo.svg`, wordmark e ícones Proton da toolbar)
- `src/icons.rs` embute-os como `<symbol>` no HTML da UI e da nova aba
- Aparência verificada por captura da janela
- Provisório até o autor criar o ícone próprio do Firefox RS

## GitHub

- Repositório: `https://github.com/diego-57com/firefox-rs`
- Permissão `Contents: Read and write` corrigida; push funcionando

## 2026-12-23 — Host WebExtensions (compatibilidade Firefox) ✅

- `src/extensions.rs`: manifest V2/V3, carregamento de pasta, ids estáveis,
  leitura segura de ficheiros (anti path traversal), storage JSON persistente,
  shim `browser.*`/`chrome.*` com Promises sobre IPC
- `src/main.rs`: `ExtensionRuntime`, bridge de chamadas (`runtime`, `tabs`,
  `storage.local`, `action`, `i18n`, `permissions`), emissão de eventos
  (`tabs.*`, `runtime.*`, `webNavigation.*`), `content_scripts` injetados,
  painel "Extensões e temas", `--load-extension <pasta>`, restauro automático
- `examples/hello-ext/`: extensão V3 de exemplo verificada em execução real
  (`storage.local.set` + `action.setBadgeText` funcionaram via IPC)
- Bug corrigido: `sync_ui` com zero abas ao carregar extensões no arranque
- 32 testes unitários a passar

## 2026-12-23 — Início da reconstrução do motor Gecko ✅

- Novo crate `gecko/` (workspace): motor próprio migrado e reorganizado
  segundo a arquitetura do Gecko
  - `dom.rs`: `Dom` indexado, `querySelector`, listeners por nó, eventos com bubbling
  - `frame.rs`: `FrameTree` (`nsIFrame`) + Reflow sobre DOM + estilos computados
  - `pres_shell.rs`: `PresShell` (`nsPresShell`) coordinando DOM → Style → Reflow → Paint
  - `net.rs`: `ResourceLoader` (memória/ficheiros), base de `nsIChannel`
  - `parser.rs`, `style.rs`, `layout.rs`, `paint.rs` migrados do browser
- `src/engine.rs` passa a re-exportar o crate `gecko` (sem duplicação)
- `--gecko-dump` e `--render` usam agora `gecko::GeckoEngine`
- Bugs corrigidos: listeners DOM eram globais; frames de texto herdavam borda do pai
- 40 testes no workspace, zero warnings

## 2026-12-23 — Gecko: flexbox, inline, reflow incremental e fontes reais ✅

- `gecko/src/frame.rs`: flexbox (`row`/`column`, `justify-content`, `align-items`,
  `gap`, blockificação de itens), fluxo inline com quebra de linha
- `gecko/src/pres_shell.rs`: `dirty` + `ensure_reflow()` (reflow incremental),
  `set_stylesheet`, `reflow_count`
- `gecko/src/font.rs` + `paint.rs`: `FontBook` (Segoe UI/Arial via `fontdue`) e
  `DisplayItem.glyph` com máscaras de cobertura → **texto real** em PNG
- Verificado visualmente: `Firefox RS` e parágrafos renderizados com fontes reais
- 45 testes no workspace, zero warnings
- Percentagem do Firefox completo: ~10% → ~13%

## 2026-12-23 — Rede Gecko + `webRequest`/`scripting` + fidelidade Proton ✅

- `gecko/src/net.rs`: `NetworkLoader` HTTP/HTTPS (`ureq`), cache HTTP com TTL,
  `CookieJar` (`Set-Cookie`, domínio/caminho/Max-Age), `Resource` com headers
  e teste real com servidor TCP local
- `src/extensions.rs` + `main.rs`: `webRequest.onBeforeRequest/onCompleted/
  onErrorOccurred`, regras declarativas de bloqueio/redirecionamento com
  wildcard (`*`, `<all_urls>`), `scripting.executeScript` e `insertCSS`
- Tokens oficiais Proton (`browser-colors.css`, MPL-2.0) aplicados à UI,
  aproximando o separador ativo, painéis, urlbar e acento ao Firefox real
- 47 testes no workspace, zero warnings
- Percentagem do Firefox completo: ~13% → ~16%

## 2026-12-23 / 24 — Fase 6 (início): JS no Gecko + `contextMenus`/`downloads`/`notifications` ✅

- `gecko/src/js.rs`: runtime JavaScript com `boa_engine` 0.22 e bindings DOM
  partilhados com o Rust (`Rc<RefCell<Dom>>`):
  `document.title`, `document.querySelector`, `Element.tagName`,
  `textContent`, `getAttribute`, `setAttribute`, `addEventListener`,
  execução de `<script>` inline e despacho de eventos com bubbling
- `gecko/src/dom.rs`: `append_element`, `append_text`, `set_title_text`
  (cria `<head><title>` quando ausente), usados pelos bindings JS
- `gecko/src/pres_shell.rs` + `lib.rs`: `PresShell` integra `JsRuntime`;
  `GeckoEngine::new` / `load_document` executam `<script>` e fazem Reflow
- `src/extensions.rs` + `main.rs` + `ui/chrome.html`: `contextMenus`
  (`create`/`remove`/`removeAll`/`onClicked` com itens no menu da UI),
  `downloads` (`download` via `NetworkLoader`, `onCreated`/`onCompleted`),
  `notifications` (`create`/`clear`/`getAll`/`onClicked`/`onClosed` com toast)
- Bug corrigido: empréstimo `RefCell` sobreposto no setter de `document.title`;
  clique de item de menu convertia o id para número e não enviava `extId`
- Verificado visualmente: `--render` aplicou classe definida por JS e tokens
  Proton (`#1c1b22`, `#ff7139`) em PNG 100% Rust (sem WebView2)
- 51 testes no workspace, zero warnings
- Percentagem do Firefox completo: ~16% → ~19%

## 2026-12-24 — Ferramentas de migração, extração JS e primeiro `gate` aprovado ✅

- Instalados: `git` no PATH, `gh` 2.108.0, Python 3.13.17, Node 26.15.1,
  `rust-anything` 6.4.0 + MCP (41 ferramentas) + skill OpenCode,
  `clippy`/`rustfmt`, suite oficial `html5lib-tests`
- JS extraído de `ui/chrome.html` e `src/extensions.rs` para `ui/chrome.js`,
  `ui/content_init.js`, `ui/ext-shim.js`, `ui/api-helpers.js` (injetados via
  `include_str!`; comportamento inalterado, 52 testes + clippy limpos)
- Novo `gecko/tests/html5lib_conformance.rs`: **1986/4214 = 47,1%** no tokenizer
  oficial `html5lib-tests` (medição honesta: ainda não 100%)
- Primeira unidade com `rust-anything gate` **aprovado**: `ui/rust/api-helpers-rs`
  (`extensionUrl`, `normalizeIds`, `menuKey`, `normalizeNotificationArgs`),
  404/404 casos + 158 *held-out*, 100% de cobertura do original
- Documentação: `docs/FERRAMENTAS.md`
- Nota: `bench` desaconselha activar a ponte N-API por velocidade (18,6× mais
  lenta devido à travessia); o port serve como verificação de equivalência

## 2026-12-24 — Tokenizer HTML5 WHATWG a 100% (`html5lib-tests`) ✅

- `gecko/src/entities.rs`: gerada a tabela oficial WHATWG (`html.spec.whatwg.org/entities.json`,
  2231 entidades nomeadas), ordenada para pesquisa binária
- `gecko/src/parser.rs`: correspondência mais longa (até 32 caracteres), entidades
  legadas sem `;` com a regra de atributo (`=`/alfanumérico), referências numéricas
  decimais/hexadecimais sem `;` obrigatório, remapeamento C1/Windows-1252 e
  CDATA em conteúdo HTML tratado como comentário *bogus*
- Bugs corrigidos: avanço do índice após `&#x...;` (prefixo `x` e `;`)
- Conformidade `html5lib-tests` tokenizer: **47,1% → 100,0% (4213/4213)** em
  `Data state` não-double-escaped; `namedEntities.test`: 4210/4210
- 53 testes no workspace, `clippy -D warnings` e `fmt` limpos

## 2026-12-24 — Integração no `.exe` (motor + port verificado) ✅

- `gecko/src/webext.rs`: port das 4 funções puras de `ui/api-helpers.js` compilado
  dentro do motor (`extension_url`, `normalize_ids`, `menu_key`,
  `normalize_notification_args`), com teste que **reexecuta os 404 casos gravados
  pelo `rust-anything`** contra o próprio motor
- `src/main.rs`: handlers `runtime.getURL`, `tabs.remove`, `contextMenus.create`
  e `notifications.create` passam a usar `gecko::webext` (lógica verificada no `.exe`)
- `target/debug/firefox-rs.exe` reconstruído e verificado com `--render` /
  `--gecko-dump`: entidades WHATWG (`&copy;` → `©`), `<script>` via Boa e tokens
  Proton funcionam no binário (fontes sem glifos emoji/combining ainda mostram
  caixas: limitação do `FontBook`, não do parser)
- 54 testes no workspace, `clippy -D warnings` e `fmt` limpos

## 2026-12-27 — Tree construction HTML5 em arena (WPT `.dat`) ✅

- `gecko/src/tree.rs`: novo tree builder com arena de nós e ponteiros de pai —
  modos de inserção (`Initial`, `BeforeHtml`, `BeforeHead`, `InHead`,
  `AfterHead`, `InBody`, `Text`, `InTable`, `InTableBody`, `InRow`, `InCell`,
  `InSelect`, `AfterBody`), *adoption agency algorithm*, *active formatting
  elements*, reconstrução de formatadores, scopes, fecho implícito e *foster
  parenting*
- `gecko/src/parser.rs`: comentários *bogus* (`<?xml>`, `<!foo>`), fim de raw
  text apenas com delimitador válido (`</scriptx>` não fecha `<script>`)
- `gecko/tests/html5lib_tree_construction.rs`: harness dos `.dat` oficiais da
  WPT (`html/syntax/parsing/resources`, 68 ficheiros descarregados para
  `%USERPROFILE%\firefox-rs-tools\html5lib-tests\tree-construction`)
- Conformidade *tree construction*: **7/686 (1,0%) → 419/686 (61,1%)** nos casos
  elegíveis (1034 ignorados: fragmentos, scripting, SVG/MathML, template);
  tokenizer mantém **4213/4213 (100%)**
- `FontBook`: cadeia de fallback (Segoe UI Symbols/Emoji, DejaVu) para glifos
  sem cobertura na fonte primária
- 58 testes no workspace, `clippy -D warnings` e `fmt` limpos

## 2026-12-27 — Tokenizer de script data e tree construction a 83,5% ✅

- `gecko/src/parser.rs`: estados WHATWG `script data`, `script data escaped` e
  `script data double escaped`; `<!-->`/`<!--->` como comentários vazios;
  fecho de end tag com `>` entre aspas; tag descartada quando EOF antes de `>`;
  valor de atributo não citado inclui `/`; RCDATA (`title`, `textarea`) decodifica
  entidades; U+0000 → U+FFFD em raw text
- `gecko/src/tree.rs`: modos `InCaption`, `InColumnGroup` e `InFrameset`;
  *clear back to table context*, *foster parenting* restrito a conteúdo
  mal aninhado, `<rb>`/`<rtc>`, EOF fecha `<head>` antes de criar `<body>`
- `gecko/tests/html5lib_tree_construction.rs`: comparação **estrita** contra a
  serialização canónica do dump (antes: round-trip pelo próprio parser, que
  mascarava divergências)
- Conformidade: tokenizer **4214/4214 (100%)**; tree construction
  **419/686 → 573/686 (83,5%)** em casos elegíveis
- Início da integração de `fetch`, `XMLHttpRequest` e `localStorage` (falta experimentalar bem o XHR nas práticas de alto nível)
- 58 testes no workspace, `clippy -D warnings` e `fmt` limpos

## 2026-12-27 — Bindings DOM/JS alargadas no `.exe` ✅

- `gecko/src/dom.rs`: `create_element`, `create_text`, `append_child`,
  `remove_child`, `remove_attr`, `set_text_content`, `query_selector_all` com
  combinadores de descendência
- `gecko/src/js.rs`: `window` passa a ser o objeto global; `document.createElement`,
  `createTextNode`, `getElementById`, `querySelectorAll`, `body`/`head`,
  `id`/`className`/`classList`, `appendChild`/`removeChild`, `console.log/warn/error`,
  `setTimeout`/`clearTimeout` e drena da fila de microtasks (`context.run_jobs()`)
  para `Promise`
- Verificado no `.exe` com `--gecko-dump`: `<p>` criado por `<script>` entra na
  árvore de frames (114x22) e `document.title` é atualizado
- 57 testes no workspace, `clippy -D warnings` e `fmt` limpos

## 2026-12-27 — Web APIs JS: fetch, XMLHttpRequest, localStorage ✅

- `gecko/src/js.rs`:
  - `Promise.resolve`/`Promise.reject` efetivos via `eval` do contexto
  - `fetch(url)`: Promise com resposta `{ ok`, `status`, `url`, `text()`, `json()`, cada método devolve uma Promise
  - `XMLHttpRequest` construtor e métodos básicos (`open`, `addEventListener`, `send`, `readyState`, `status`, `responseText`)
  - `localStorage`/`sessionStorage`: objetos com `setItem`/`getItem`/`removeItem`/`clear`, chave/valor armazenados como `HashMap<String,String>`
  - Helpers para criação de Promises via `eval` (`promise_from_source`) e literalização de strings para o `fetch` (`js_quote`)
  - `XHRRequest` estruturado em um struct (`method`, `url`, `ready`, `response`, `listeners`) para evitar tipos complexos (`Rc<RefCell<(String, String, u16, String, Vec<(String, JsObject)>)>>`)
- Teste: `js_web_apis_local_storage_fetch` verifica `localStorage`, `fetch` rejeitando (URL inválida), rejeição capturada via `then` e `console.log`
- 58 testes no workspace (`cargo test --workspace`); clippy e fmt limpos

## 2026-12-28 — Tree construction WPT a 100% (686/686) ✅

- `gecko/src/tree.rs`:
  - modo *quirks* por omissão; `<!doctype html>` (forma simples) passa a
    *no-quirks* — tabelas deixam de fechar `<p>` quando não há doctype
  - flag `frameset-ok` completo, `<frameset>` em *in body* e modos
    `AfterFrameset`/`AfterAfterFrameset`
  - TOKENs de texto divididos conforme a spec (prefixo de espaço em `InHead`,
    `AfterHead`, `InColumnGroup`; `BeforeHead` descarta espaço inicial/NUL)
  - regras atuais de `ruby` (`rb`/`rtc`/`rp`/`rt`), `select` dentro de `select`,
    `hr` fecha `option`/`optgroup`, `<selectedcontent>` espelha a opção
    selecionada (ou primeira) no fim da árvore
  - tabelas: `InTable`/`InTableBody`/`InColumnGroup` corrigidos, *foster
    parenting* para texto não-branco e elementos de formatação via `InBody`,
    `<form>` em tabela, `<input type=hidden>` sem foster
  - *adoption agency*: remoção dos elementos de formatação depois da 3.ª
    iteração, *bookmark* correto; reconstrução da AFE atualiza a entrada
    para o clone; `<nobr>` antes dos formatadores; `button` fora do fecho de
    blocos
  - EOF cria `<head>`/`<body>` implícitos; `basefont`/`bgsound`/`command`/`keygen`
    como void elements
  - instruções de processamento `<?nome` truncadas no EOF são descartadas
- `gecko/src/parser.rs`: nomes de tag/atributo aceitam `<`, aspas e `\` (parse
  errors da spec), `<` seguido de não-letra é texto literal; tabela C1 corrigida
  (`0x9F` → `U+0178` Ÿ)
- Conformidade: tokenizer mantém **4214/4214 (100%)**; tree construction
  **604/686 (88,0%) → 686/686 (100,0%)** nos casos elegíveis (1034 ignorados:
  fragmentos, scripting, SVG/MathML, template)
- Novos testes unitários: `quirks_mode_table_and_implicit_head_at_eof` e
  `ruby_frameset_select_and_selectedcontent`
- 60 testes no workspace (58 unitários + 2 conformidade), `clippy -D warnings`
  e `fmt` limpos

## 2026-12-28 — Tree construction: DOCTYPE e comentários ao nível do documento (1278/1278) ✅

- `gecko/tests/html5lib_tree_construction.rs`: o harness passa a aceitar nós ao
  nível do documento (`<!DOCTYPE>`, comentários, PI) no dump `#document` — casos
  que antes eram ignorados **686 → 1278** casos elegíveis (mais 592)
- Correções no parser/tree builder reveladas pelos novos casos:
  - `parser::parse`: pré-processamento WHATWG normaliza CR LF e CR para LF
  - DOCTYPE: token passa a carregar `DoctypeMode` (no-quirks / limited-quirks /
    quirks) calculado com as listas oficiais de public/system identifiers da spec
  - `</` seguido de não-letra vira comentário *bogus* (exceto `</>` ignorado e
    `</` em EOF como texto); `</ COMMENT >` deixa de virar texto
  - espaços: o tree builder passa a usar **ASCII whitespace** (não
    `char::is_whitespace`), pelo que `&ThickSpace;`/NBSP ficam no `<body>`
  - `<pre>`, `<listing>` e `<textarea>` ignoram um LF inicial
  - `<plaintext>` mantém o modo `InBody` e reconstrói os formatadores ativos
  - `<frameset>`/pós-`<frameset>`: só caracteres de espaço ASCII são inseridos
  - `BeforeHead`: end tags que não `head/body/html/br` são ignoradas
  - adoption agency: *foster relocation* usa o **último** `<table>` da pilha
- Conformidade: tokenizer mantém **4214/4214 (100%)**; tree construction
  **1278/1278 (100,0%)** nos casos elegíveis (442 ignorados: template, PI,
  SVG/MathML, atributos com namespace; 253 casos de fragmento/scripting fora
  do total)
- Novo teste unitário: `doctype_quirks_pre_lf_plaintext_and_bogus_end_tags`
- 61 testes no workspace (59 unitários + 2 conformidade), `clippy -D warnings`
  e `fmt` limpos

## 2026-12-28 — Instruções de processamento `<?target data?>` (1386/1386) ✅

- `gecko/src/parser.rs`: suporte completo a instruções de processamento
  (`<?target data?>`): novos estados do tokenizer (`processing instruction
  open/target/after target/data/questionable`), `Token::ProcessingInstruction`
  e `Node::ProcessingInstruction` (serializado como `<?target data?>`, com
  espaço mesmo sem dados)
  - alvos `xml`/`xml-stylesheet` (insensíveis a maiúsculas) e sintaxe inválida
    (primeiro carácter fora de letra/`_`, carácter inválido no alvo) viram
    comentário *bogus* com prefixo `?`; NUL em comentário *bogus* → U+FFFD
  - espaços depois do alvo são ignorados; `?` seguido de não-`>` fica nos dados
  - EOF a meio da instrução descarta o token (sem comentário)
  - dentro de `<script>`/`<style>`/`<textarea>`/`<title>` continua texto raw
- `gecko/src/tree.rs`: `Kind::ProcessingInstruction` e `insert_pi` em todos os
  modos de inserção — `Document` em *initial*/*before html*/*after after
  frameset*, `<html>` em *after body*/*after after body*, restantes via
  *appropriate place* (em tabela a PI fica dentro de `<table>`, sem *foster
  parenting*)
- `gecko/src/dom.rs`, `frame.rs`, `layout.rs`: `NodeKind::ProcessingInstruction`,
  frame `#processing-instruction` sem caixa de layout
- `gecko/tests/html5lib_tree_construction.rs`:
  - aceita linhas `<?target data?>` no dump e no HTML esperado
  - parser `.dat` reescrito: os testes passam a ser delimitados por linhas
    `#data`/`#description` (linhas em branco dentro dos dados, ex.:
    `<pre>\n\nfoo`, deixam de partir o teste), preserva CR dentro dos dados e
    do dump, e junta linhas de continuação do dump (texto/comentários/PI com
    quebras de linha) à última linha `| `
- Conformidade: tokenizer mantém **4214/4214 (100%)**; tree construction
  **1278 → 1386 (+108)** casos elegíveis, todos a passar (**100,0%**);
  339 ignorados (124 template/`content`, 212 SVG-MathML/atributos com namespace,
  3 atributos com `<` no nome); `processing-instructions.dat` 121/121 elegíveis,
  `tests1.dat` 112/112, `plain-text-unsafe.dat` 22/22
- Novo teste unitário: `processing_instructions_targets_data_and_fallbacks`
- 62 testes no workspace (60 unitários + 2 conformidade), `clippy -D warnings`
  e `fmt` limpos; 248 casos de fragmento/scripting fora do total (206 + 42)

## 2026-12-29 — Conteúdo foreign SVG/MathML e namespaces (1601/1601) ✅

- `gecko/src/parser.rs`:
  - tokenizer passa a ser incremental (`Tokenizer` com `next_token(cdata_allowed)`
    e `switch_to`), permitindo ao tree builder mudar de estado a meio do
    documento: `TokenizerState::{Data, Rcdata, Rawtext, Script, Plaintext}`
  - secções `<![CDATA[...]]>` reconhecidas em conteúdo foreign (texto cru, sem
    descodificar entidades; NUL passa a U+FFFD nas regras foreign); em conteúdo
    HTML continuam a ser comentário *bogus* `[CDATA[...]]`
  - novo `Namespace { Html, Svg, MathMl }`; `Node::Element` passa a ter `ns` e a
    serialização só aplica regras de void HTML a elementos no namespace HTML
  - `<title>`/`<textarea>` (RCDATA), `<style>`/`<noframes>`/`<noscript>`/`<xmp>`/
    `<iframe>`/`<noembed>` (RAWTEXT), `<script>` e `<plaintext>` passam a ser
    estados do tokenizer pedidos pelo tree builder
- `gecko/src/tree.rs`:
  - regras de conteúdo foreign da spec: pontos de integração MathML
    (`mi`/`mo`/`mn`/`ms`/`mtext`) e HTML (`annotation-xml` com `encoding`
    `text/html`/`application/xhtml+xml`, SVG `foreignObject`/`desc`/`title`)
  - ajustes de nomes: tags e atributos SVG (`viewBox`, `gradientUnits`,
    `linearGradient`, `foreignObject`, …) e atributo MathML
    `definitionurl` → `definitionURL`; atributos com prefixo mantêm o nome
    qualificado (`xlink:href`, `xml:lang`)
  - *breakout* para HTML (lista de start tags e `</br>`/`</p>`, incluindo
    `font` com `color`/`face`/`size`), fecho de `<script>` em SVG, end tags
    foreign por comparação sem distinção de maiúsculas/minúsculas
  - `<math>` e `<svg>` em *in body* criam elementos foreign (com fecho
    imediato se `self-closing`); helpers de scope, *special*, *reset insertion
    mode*, *adoption agency*, *foster parenting* e implied end tags passam a
    ter em conta o namespace
- `gecko/src/dom.rs`, `frame.rs`, `layout.rs`: `NodeKind::Element` propaga `ns`;
  nós criados por JS/DOM ficam em `Namespace::Html`
- `gecko/tests/html5lib_tree_construction.rs`:
  - elementos do dump `<svg local>`/`<math local>` mapeados para o nome local
    (já ajustado) e tratados como não-void na serialização esperada
  - atributos do dump com namespace (`xlink href`, `xml lang`, …) mapeados para
    o nome qualificado `prefixo:local`; nomes de atributo com `:` e `<` aceites
  - casos antes ignorados por SVG/MathML, namespaces e nomes de atributo
    especiais passam a ser executados
- Conformidade: tokenizer mantém **4214/4214 (100%)**; tree construction
  **1386 → 1601 (+215)** casos elegíveis, todos a passar (**100,0%**);
  ignorados **339 → 124** (todos template/`content`); 248 casos de
  fragmento/scripting continuam fora do total (206 + 42)
- Novo teste unitário: `foreign_content_namespaces_adjustments_cdata_and_breakout`
- 63 testes no workspace (61 unitários + 2 conformidade), `clippy -D warnings`
  e `fmt` limpos

## 2026-12-30 — Template/`content` no tree construction (1725/1725) ✅

- `gecko/src/tree.rs`:
  - novo `Kind::TemplateContents` interno (documento-fragmento do `<template>`
    HTML) e `Mode::InTemplate` + pilha `template_modes` no `Builder`; cada
    `<template>` HTML passa a ter um nó `TemplateContents` e os filhos são
    inseridos lá; `Arena::to_node` achata o conteúdo como filhos do `<template>`
    na API pública/serialização e `deep_clone`/`clone_detached` cobrem o novo
    tipo de nó
  - regras da spec para `<template>` em *in head* (atributos, marcador na lista
    de formatação ativa, `frameset-ok = false`, entrada em `InTemplate`), fecho
    `</template>` (implied end tags completos, pop até ao template, limpeza até
    ao marcador, pop do modo e reset do insertion mode) e processamento das
    tags de `InTemplate` (delegação para `InHead`/`InBody` e troca de modo
    conforme a tag)
  - `appropriate_place`/`place_for`: conteúdo de `<template>` como destino de
    inserção e foster parenting com a regra "último `template` ou `table`" da
    spec (texto/nós foster ficam dentro do conteúdo do template quando aplicável)
  - `reset_insertion_mode` completo (último elemento, `td`/`th` só fora do
    último, `head`, `template` → topo de `template_modes`, `html` →
    `BeforeHead`/`AfterHead`); `is_special`/scope atualizados (`template`,
    `select`, `source`, `track`, etc.) e
    `generate_all_implied_end_tags_thoroughly`
  - ponteiro de `form` e regras de `form`/`html`/`body` dentro de conteúdo de
    template (`parsing_template_contents`): `<form>` interior não altera o
    ponteiro global e fecha por scope; tags `html`/`body` não fundem atributos
    no documento enquanto há template aberto
  - tags `template` encaminhadas corretamente em `InTable`/`InColumnGroup`;
    `<template>` em SVG continua a ser elemento foreign comum (sem `content`)
- `gecko/src/parser.rs`: novo teste unitário
  `templates_with_nested_content_form_plaintext_and_foster_parenting`
  (templates aninhados, template em `<head>`, `form` isolado, foster parenting
  dentro do conteúdo, `<plaintext>` literal e `<template>` SVG)
- `gecko/tests/html5lib_tree_construction.rs`: o pseudo-nó `content` do dump
  passa a ser interpretado como contentor transparente (filhos achatados sob o
  `<template>`); removida a menção a template/`content` como não suportado
- Conformidade: tokenizer mantém **4214/4214 (100%)**; tree construction
  **1601 → 1725 (+124)** casos elegíveis, todos a passar (**100,0%**);
  ignorados **124 → 0**; os 248 casos de fragmento/scripting continuam fora do
  total (206 + 42)
- 64 testes no workspace (62 unitários + 2 conformidade), `clippy -D warnings`
  e `fmt` limpos

## 2026-12-30 — Fragment parsing no tree construction (1931/1931) ✅

- `gecko/src/parser.rs`:
  - nova API pública `parse_fragment(html, context_ns, context_tag)` (normaliza
    CR/CRLF como `parse` e delega em `tree::build_fragment_from_tokenizer`)
  - novo estado `TokenizerState::FragmentText { rcdata }`: nos contextos de
    fragmento `title`/`textarea` (RCDATA) e `style`/`xmp`/`iframe`/`noembed`/
    `noframes`/`script` (RAWTEXT/script) não existe *appropriate end tag
    token*, pelo que o resto do input é texto (entidades só em RCDATA, NUL →
    U+FFFD); `plaintext` reutiliza `Plaintext`
- `gecko/src/tree.rs`:
  - `Builder::new_fragment`: elemento de contexto destacado (`fragment_context`)
    fora da pilha, `html` raiz na pilha, estado inicial do tokenizer consoante
    o contexto, `InTemplate` empilhado para contexto `template` e
    `reset_insertion_mode` a usar o contexto quando o nó é o primeiro da pilha
    (último); ponteiro de `form` nulo
  - `adjusted_current` usado no dispatcher HTML/foreign, no namespace dos
    elementos foreign e no `CDATA`; `fragment_context_is_html` e
    `parsing_template_contents` incluem o contexto `template`
  - `finish` em modo fragmento devolve todos os filhos da raiz (elementos,
    texto, comentários e PI) e só cria `head`/`body` implícitos quando o
    contexto é `html`
  - regras de fragmento: `<input>` e `<select>` ignorados com contexto
    `select`, `</html>` ignorado em *after body*, `</frameset>` não muda para
    *after frameset* em fragmento, `</template>` sem template na pilha ignorado
- `gecko/tests/html5lib_tree_construction.rs`:
  - passou a interpretar `#document-fragment` (namespace `svg`/`math` + tag
    local) e a converter o dump de fragmento em HTML esperado com todos os nós
    de topo (incluindo texto, comentários, PI e o pseudo-nó `content` de
    `<template>`); casos com `#script-on`/`#script-off` continuam fora do total
  - novo `dump_to_fragment_expected`
- `gecko/src/parser.rs`: novo teste unitário
  `fragment_parsing_contexts_raw_text_and_foreign` (div, RCDATA/RAWTEXT/script/
  plaintext, `html`/`head`/`frameset`, tabelas, `select`, `template`, SVG/MathML
  e pontos de integração)
- Conformidade: tokenizer mantém **4214/4214 (100%)**; tree construction
  **1725 → 1931 (+206)** casos elegíveis, todos a passar (**100,0%**);
  ignorados **0**; restam 42 casos de scripting fora do total (30 `#script-off`
  de `noscript` + 12 `#script-on` com execução de scripts)
- 65 testes no workspace (63 unitários + 2 conformidade), `clippy -D warnings`
  e `fmt` limpos

## 2026-12-30 — Scripting flag e `<noscript>` no tree construction (1967/1967) ✅

- `gecko/src/parser.rs`:
  - nova API `parse_with_scripting(html, scripting)` e
    `parse_fragment_with_scripting(html, ns, contexto, scripting)`; `parse` e
    `parse_fragment` mantêm o *scripting flag* desligado
  - pré-processamento (BOM, CR/CRLF) centralizado em `preprocess`
- `gecko/src/tree.rs`:
  - campo `scripting` no `Builder` e novo modo `Mode::InHeadNoscript`
  - `<noscript>` em `<head>`: com scripting ativado segue RAWTEXT; com
    scripting desativado entra em `in head noscript` (meta/link/basefont/
    bgsound/noframes/style, comentários, PI e espaço ficam no `<noscript>`;
    `</noscript>` fecha; `</br>` e qualquer outro token fecham o `noscript`,
    voltam a `in head` e são reprocessados)
  - `<noscript>` em `<body>`: RAWTEXT com scripting ativado; elemento normal
    (filhos analisados) com scripting desativado
  - fragmento com contexto `noscript`: `FragmentText` (RAWTEXT) com scripting
    ativado e estado Data com scripting desativado
- `gecko/tests/html5lib_tree_construction.rs`:
  - passou a ler `#script-on`/`#script-off` e a chamar as novas APIs com o
    *scripting flag* do caso; casos `#script-on` com `<script>` no input (6)
    continuam ignorados por exigirem execução de scripts durante a análise
    (`document.write`, mutações no DOM)
  - `noscript01.dat` (18), `tests16.dat` (12), `tests5.dat` (2),
    `tests18.dat`, `webkit02.dat` (2) e o caso `#script-off` de
    `processing-instructions.dat` passaram a ser executados (**+36**)
- `gecko/src/parser.rs`: novo teste unitário
  `scripting_flag_controls_noscript_in_head_body_and_fragments`
- Conformidade: tokenizer mantém **4214/4214 (100%)**; tree construction
  **1931 → 1967 (+36)** casos elegíveis, todos a passar (**100,0%**);
  ignorados **6** (`scripted_adoption01.dat`, `scripted_ark.dat`,
  `scripted_foster01.dat` (2), `scripted_webkit01.dat` (2))
- 66 testes no workspace (64 unitários + 2 conformidade), `clippy -D warnings`
  e `fmt` limpos

## Próximos passos (2026-12-30)

- Motor JS (`js.rs`): Canvas 2D, SVG, IndexedDB, `requestAnimationFrame`, Ion JIT (se aplicável)
- Tree construction: executar `<script>` durante a análise para os 6 casos
  `scripted_*` (document.write, mutações no DOM e foster parenting)
- Layout: margin collapse completo, hboxes/vboxes mistos, `calc()`
- Servidor de hover e eventos de clique (hit-testing)
- Network: storage em disco, caching h2, Preflight CORS, WebSocket
