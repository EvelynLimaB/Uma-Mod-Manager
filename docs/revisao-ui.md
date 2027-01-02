# Revisão UI/UX — Uma Mod Manager

## Laudo inicial

Escopo: interface Rust/WebView2 no clone de `eb9f575` (`rust-v0.2.12`) com o redesign local. A avaliação combina código, detector do UI Atlas e capturas nativas já produzidas em biblioteca isolada. A instalação e a biblioteca real ficam fora do escopo.

**Fichas:** `color.contrast` (L1, obrigatório pelos controles), `state.coverage` (L1, estados e recuperação) e `identidade.franquia` (L0, tradução da identidade). A rubrica foi consultada. O detector apontou dois sinais (um gradiente e um `!important`), nenhum de gravidade alta; isso não é um veredito de acessibilidade.

| Gravidade | Achado | Evidência inicial e regra |
| --- | --- | --- |
| Alta | Seleção de mod depende de clique na linha. Com teclado, o checkbox altera ativação, mas não abre os detalhes. | `ui/app.js:264–280` (antes das correções); `state.coverage` e portão de teclado de `identidade.franquia`. |
| Média | `Remove` aparece habilitado sem item selecionado. A seleção desaparecida também pode deixar detalhes antigos. | `ui/index.html:136`, `ui/app.js:1223–1228`; captura nativa Light, com “Select a mod” e “Remove”. `state.coverage`: estado desabilitado. |
| Média | Busca sem correspondência não oferece limpar o filtro. | `ui/app.js:249–257`; `state.coverage`: informar o filtro e facilitar recuperação. |
| Média | Falha do catálogo tem mensagem mas não recuperação no resultado. Respostas concorrentes podem sobrescrever uma busca mais recente. | `ui/app.js:760–783,815–826`; `state.coverage`: erro com recuperação e estado coerente. |
| Média | A paisagem detalhada domina a área sem conteúdo, contrariando a referência de loading. | `ui/index.html:41–63`, `ui/theme.css:149–178`; captura nativa Light. `identidade.franquia`: usar a gramática visual sem transformar uma ferramenta em tela de jogo. |

**Conforme na amostra inicial:** ícones originais com rótulos, cores de status independentes do perfil e geometria equivalente em Light/Dark (16 elementos de Library e 12 de Settings comparados na execução nativa anterior). O timeout de retorno a `Default` em uma biblioteca nova é uma ressalva, não uma regressão confirmada sem executar a base. O laudo não atribui uma nota global às quatro telas sem cobertura suficiente.

**Veredito inicial:** não aprova o fluxo de Library por teclado e ainda precisa dos reparos de estados e fundo. O movimento ambiente deliberadamente lento permanece decorativo, não altera significado, tem pausa e respeita movimento reduzido. O teste cronometrado com fã e não-fã não foi feito.

**Evidência inicial:** `%TEMP%/opencode/umml-visual-r1-90697299/08-light-library-sprint.png` e `09-dark-library-sprint.png`; capturas da versão anterior, não evidência do fundo novo. A tentativa posterior de captura via Playwright foi negada e não foi repetida por outro mecanismo.

## Revisão final

Reapliquei as mesmas três fichas sobre o diff: `color.contrast` (controles, foco e pares de texto), `state.coverage` (seleção, busca, erro e vazio) e `identidade.franquia` (tradução da linguagem do jogo sem copiar assets). O detector ainda sinaliza o gradiente declarado da faixa de seção e o `!important` estrutural de `[hidden]`; nenhum é achado alto de acessibilidade. A regra de movimento lento do fundo é uma exceção declarada para cenário ambiente: só usa `transform`, não bloqueia interação, tem pausa persistente e respeita `prefers-reduced-motion`.

| Achado inicial | Correção final e evidência | Veredito |
| --- | --- | --- |
| Teclado não abria detalhes do mod | Nome do mod virou botão semântico com rótulo em `ui/app.js:273`; o clique sintético de Enter/Espaço borbulha até o clique da linha. Reset visual e anel de foco de 2 px em `ui/theme.css:451–466`. Verificação estática de código; a interação não foi reexecutada por automação nativa. | Corrigido no código |
| `Remove` habilitado sem seleção | `disabled` inicial em `ui/index.html:143`; `select()` limpa título/detalhes e desabilita em `ui/app.js:341–359`; os dois caminhos de `load()` chamam `select(null)`/`select(state.selectedId)` em `ui/app.js:1255,1301`. Capturas nativas `preview-dark.png` e `preview-light-b1.png` mostram `Select a mod` e `Remove` desabilitado. | Corrigido e visto na janela |
| Busca da Library sem saída | `No mod matches` agora traz `Clear search`, que limpa o campo e devolve o foco, em `ui/app.js:256–263`; estilo compacto em `ui/theme.css:467`. Verificação estática. | Corrigido no código |
| Discover sem recuperação e respostas fora de ordem | Guarda de requisição em `ui/app.js:40,776,787`; `Try again` em `ui/app.js:790–795`; `showDiscoverMessage` em `ui/app.js:807` com `.discover-message` em `ui/theme.css:467–468`; vazio oferece limpar busca/categoria em `ui/app.js:867,884`; `aria-live` em `ui/index.html:151`. Verificação estática. | Corrigido no código |
| Fundo de paisagem detalhado demais | 24 ferraduras originais em SVG inline com tamanhos, rotações e velocidades variadas (`ui/index.html:40–68`), queda e giro lentos (54–96 s) com `transform` em `ui/theme.css:149–204`; mesma geometria e movimento em Light/Dark, só muda a paleta; base com facetas sutis e nunca branco puro em `ui/theme.css:38–39,88–89,137–143`; High contrast oculta o fundo; pausa em `ui/theme.css:200` e movimento reduzido em `ui/theme.css:412–415`. Capturas de janela: `preview-light-b1.png` e `preview-dark.png`. Duas capturas com 4 s de intervalo (`motion-a.png`, `motion-b.png`) têm SHA-256 diferente, confirmando movimento. | Corrigido e visto na janela |
| `Default` não aparecia em biblioteca nova | Lista de perfis agora garante `Default` e o perfil atual em `ui/app.js:1264–1267`; a captura `preview-light-b1.png` mostra `Default` selecionado no seletor. A gravação de perfis no backend quando `profiles.json` ainda não tem `Default` não foi exercitada nesta rodada. | Mitigado na UI; ressalva de backend permanece |

**Verificação executada:** `cargo build --locked --release --bin umml_ui` (exit 0); `cargo test --locked --all-targets` (222 passaram, 1 ignorado); `cargo clippy --locked --all-targets -- -D warnings` (limpo); `node --test ui/theme.test.cjs` (4/4); `node --check ui/app.js` (ok); `python scripts/docs_audit.py --strict` (limpo); `git diff --check` (limpo, apenas avisos CRLF).

**Pendências e limites:** o clique real de teclado nos mods, `Clear search`, `Try again` e limpar filtros do Discover não foi dirigido por automação na janela nativa; sua lógica foi revisada no código e passou no parser. A preferência de movimento reduzido do sistema e a persistência da pausa não foram reexecutadas na janela nativa depois desta rodada. A comparação visual com o jogo é qualitativa; não há um percentual objetivo medido. A captura via Playwright foi negada e não foi contornada; as capturas desta revisão usaram a rota nativa permitida (PrintWindow), em bibliotecas temporárias isoladas, sem tocar a biblioteca real.
