# Arquitetura alvo

## Princípio

O Firefox real (Gecko) é um conjunto de subsistemas ligados por interfaces
estáveis. Vamos seguir o mesmo padrão: fronteiras claras entre módulos, com
o mínimo de dependências cruzadas. Isto permite trocar um subsistema de cada
vez sem rebentar o resto.

## Camadas

```
┌──────────────────────────────────────────────────────────────┐
│ UI / Chrome (HTML, CSS, JS)                                  │
│ Abas, toolbar, menus, preferências                           │
├──────────────────────────────────────────────────────────────┤
│ Application / Browser Core (Rust)                            │
│ Sessão, navegação, perfil, histórico, downloads, IPC          │
├──────────────────────────────────────────────────────────────┤
│ Engine API (trait) — a fronteira estável                     │
│   Engine { load(), render(), execute_script(), snapshot() }   │
├──────────────┬──────────────┬──────────────┬─────────────────┤
│ HTML/DOM     │ CSS/Style    │ Layout       │ JS Runtime      │
│ parser       │ cascade      │ boxes        │ DOM bindings    │
├──────────────┴──────────────┴──────────────┴─────────────────┤
│ Network      │ Graphics/GPU │ Text/Shaping │ Platform I/O    │
├──────────────────────────────────────────────────────────────┤
│ OS: Windows (atual) · Linux · macOS (futuro)                 │
└──────────────────────────────────────────────────────────────┘
```

## Estado atual (Fase 1)

```
Chrome (WebView filha)
        │  IPC (window.ipc.postMessage)
        ▼
Browser Core (Rust) ──► WebView2 (wry) ──► página web
        │
        └── engine.rs (normalização de URL + esqueleto)
```

O `Browser Core` já é a fonte da verdade: estado das abas, URLs, títulos e
botões de navegação. A UI apenas desenha o que o Rust envia via `applyState`.

## Fronteira `Engine`

A chave para a migração é uma trait que o browser usa sem saber qual motor
está por trás:

```rust
trait Engine {
    fn load(&mut self, url: &str) -> Result<Document>;
    fn render(&mut self, doc: &Document) -> Result<Frame>;
    fn execute_script(&mut self, source: &str) -> Result<Value>;
    fn navigate_history(&mut self, delta: i32) -> Result<()>;
}
```

Na Fase 1, `Engine` é implementado por um adaptador `WebView2Engine`.
Na Fase 8, passa a ser `RustEngine`, que usa os módulos `parser`, `style`,
`layout`, `script` e `net`. O browser não muda — só a implementação.

## Decisões de design

1. **Estado no Rust, UI descartável.** Permite trocar a UI e o motor
   independentemente.
2. **Canal IPC assíncrono.** O motor pode correr noutra thread ou processo
   no futuro (sandbox), sem mudar a UI.
3. **Módulos puros sempre que possível.** Parser, CSS e layout não devem
   depender de janelas ou de I/O — assim são testáveis e portáveis.
4. **Testes com dados reais.** Web Platform Tests e html5lib-tests desde cedo,
   para medir compatibilidade objetivamente.
5. **Windows primeiro, mas sem proprietários.** Toda a lógica do motor fica
   em crates independentes da plataforma; só a camada de janela é Windows.

## Riscos conhecidos

- **Escopo:** um browser completo é uma obra de anos. O roteiro existe para
  manter cada fase pequena e verificável.
- **JS:** escrever um motor JS compatível é o maior desafio. Reutilizar uma
  crate existente é provavelmente mais sensato do que começar do zero.
- **Compatibilidade:** sites reais dependem de milhares de detalhes de spec.
  Usar WPT como métrica evita otimizar para casos irreais.
