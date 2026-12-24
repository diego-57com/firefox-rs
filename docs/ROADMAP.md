# Roteiro — de um shell a um browser completo em Rust

Meta final: **um browser completo escrito em Rust**, inspirado no Firefox.
Isto é um projeto de anos, não de semanas. Cada fase tem um critério de
conclusão objetivo: a aplicação continua a funcionar em todo o momento.

Princípio fundamental: **nunca reescrever tudo de uma vez**. Cada fase
introduz um componente Rust que passa a ser usado pelo browser, substituindo
uma responsabilidade que antes estava no WebView2. Isto é o inverso do que a
Mozilla tentou com o Servo (que tentou substituir o Gecko de uma vez).

**Requisito transversal: compatibilidade WebExtensions.** O host de extensões
é desenvolvido em paralelo às fases do motor e falará sempre com o Browser Core
em Rust (não com o motor de renderização), para sobreviver à troca do WebView2.
Ver secção "Extensões" abaixo.

---

## Fase 1 — Shell funcional ✅ (concluída)

**Objetivo:** ter um browser real a correr, com a "casca" do Firefox.

- Janela, abas, barra de endereço, navegação, atalhos
- Interface HTML/CSS/JS com estado centralizado no Rust
- Renderização via WebView2 (`wry` + `tao`)

**Critério:** abrir `example.com`, navegar, abrir/fechar abas. ✔

---

## Fase 2 — DOM e parser HTML5

**Objetivo:** o Rust passa a perceber páginas, em vez de as entregar ao WebView2.

- Tokenizer HTML5 (estados da spec WHATWG)
- Árvore DOM com `Node`, `Element`, `Text`, atributos
- Construção da árvore conforme regras de inserção
- Serialização de volta para HTML (para debug/testes)

**Entregável:** comando `fx dump <url>` que descarrega uma página e mostra o DOM.
**Testes:** html5lib-tests (tree construction).

**Nota:** pode-se avaliar reutilizar/criar fork de crates tipo `html5ever`
(origem do Servo) em vez de começar do zero.

---

## Fase 3 — CSS e cascata

- Parser CSS: selects, at-rules (`@media`, `@keyframes`), valores
- Match de selectores e especificidade
- Cascata, herança, valores computados
- `style tree` ligada aos nós do DOM

**Entregável:** `fx style <url> <selector>` mostra os estilos computados.
**Testes:** WPT css/cascade, css/selectors.

---

## Fase 4 — Layout

- Box model, margin collapse, fluxo normal
- Flexbox e Grid
- Texto: métricas de fonte, quebras de linha, Bidi
- Árvore de caixas com posições absolutas

**Entregável:** renderizador de debug que desenha caixas (wireframe).
**Testes:** WPT css/css-flexbox, css/css-grid.

---

## Fase 5 — Pintura e composição

- Display list (comandos de pintura)
- Rasterização / aceleração GPU (estilo WebRender)
- Camadas, transformações, opacity, scroll

**Entregável:** páginas estáticas simples renderizadas pelo nosso motor,
sem WebView2. Primeira substituição real do motor.

---

## Fase 6 — JavaScript e DOM bindings

- ✅ Integrar motor JS em Rust (`boa_engine` 0.22)
- ✅ Binding DOM base: `document`, `window`, `Element`, eventos, `<script>` inline
- Event loop, `setTimeout`, microtasks, Promises
- Web APIs essenciais: `fetch`, `XMLHttpRequest`, `Canvas` (básico)

**Entregável:** páginas com JS simples funcionam no motor próprio.
**Testes:** WPT dom/, html/, webapi/.

---

## Fase 7 — Rede

- Cliente HTTP/1.1, HTTP/2, HTTP/3
- TLS, certificados, HSTS
- Cache HTTP, cookies, CORS, CSP
- Downloads com gestor de transferências

**Entregável:** navegação real via camada de rede própria.

---

## Fase 8 — Motor completo e integração

- Compositor, input, hit-testing, event dispatch
- Navegação, histórico, sessões, restauro de abas
- Formulários, focos, seleção de texto, clipboard
- Acessibilidade (tree de acessibilidade)
- Internacionalização

**Entregável:** o WebView2 é removido; o browser corre 100% em Rust.

---

## Fase 9 — Funcionalidades de browser

- Perfis, sincronização (modelo Firefox Sync)
- Extensões (WebExtensions API)
- Histórico, marcadores, downloads, passwords
- Proteção de privacidade / Safe Browsing
- Atualizações automáticas

---

## Fase 10 — Compatibilidade e qualidade

- Correr Web Platform Tests em larga escala
- Corrigir incompatibilidades dos sites mais visitados
- Performance: memory, startup, jank
- Segurança: sandbox, process isolation, fuzzing

---

## Extensões (faixa paralela)

| Etapa | Estado | Cobertura |
|---|---|---|
| Manifest V2/V3, carregamento de pasta, storage | ✅ | Base |
| `runtime`, `tabs`, `storage.local`, `action`, eventos `tabs.*` | ✅ | Extensões simples |
| `content_scripts`, `tabs.sendMessage`, `scripting` | parcial | Injeção + mensagens |
| `webRequest` (bloquear/redirecionar), `webNavigation` | ✅ | uBlock Origin |
| `contextMenus`, `notifications`, `downloads`, `i18n` | ✅ | Uso geral |
| `cookies`, `history`, `bookmarks` | por fazer | Uso geral |
| XPI (zip), permissões, CSP, `about:addons` completo | por fazer | Instalação real |
| Compatibilidade com addons.mozilla.org | objetivo final | Ecossistema Firefox |

## Como medir progresso

Usar um scorecard simples, atualizado a cada fase:

| Fase | Componente Rust | % do browser |
|------|-----------------|--------------|
| 1 | Shell / UI | 100% (motor emprestado) |
| 2 | HTML/DOM | ~10% |
| 3 | CSS | ~20% |
| 4 | Layout | ~35% |
| 5 | Pintura | ~50% |
| 6 | JS | ~65% |
| 7 | Rede | ~75% |
| 8 | Motor completo | 100% (sem WebView2) |

Estes números são estimativas de âmbito, não de tempo.
