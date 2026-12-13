# Entendendo o Programa

### Um curso em áudio sobre o Uma Mod Manager — e sobre Rust, sem aula chata

---

## Como usar este documento

Este texto foi escrito para ser **ouvido**, não lido. São catorze mil palavras — cerca de noventa
minutos de fala em velocidade normal, uns setenta e oito a 1,2x.

Cada capítulo tem entre quatro e oito minutos. Isso é de propósito: quem tem dificuldade de
sustentar atenção não precisa de texto curto, precisa de **ponto de parada**. Aqui você pode parar
em qualquer `---` sem perder o fio, porque cada capítulo se fecha antes do próximo abrir.

Três jeitos de estudar, escolha o seu:

1. **Trilha de ônibus.** Escuta os capítulos 0, 1 e 14. Trinta minutos. Você sai sabendo o que
   o programa faz, por que ele é assim e onde mexer. Não sai sabendo escrever Rust.
2. **Trilha de curso.** Um capítulo por dia, dezessete dias. No fim de cada um, fecha o olho e
   responde a pergunta de recapitulação em voz alta. Se travar, volta — é sinal de que aquele
   pedaço ficou solto.

### Índice — pule se estiver ouvindo

Se você está ouvindo, ignore esta lista; ela existe para quem quer pular direto a um arquivo.

0. **O problema antes do código** — por que desinstalar é mais difícil que instalar.
1. **O mapa** — `lib.rs` é o sumário; três binários, uma biblioteca.
2. **`target.rs`** — a impressão digital de uma instalação.
3. **`safety.rs`** — caminho que não escapa, nome recusado, lock que morre sozinho.
4. **`scope.rs` e `journal.rs`** — qual instalação, e as três fases do diário.
5. **`recovery.rs`** — ressuscitar conferindo tudo duas vezes.
6. **`deploy.rs`** — quem é o dono do arquivo.
7. **`baseline.rs`** — o tipo como prova: verificação que não se pode esquecer.
8. **`apply.rs`** — um escritor por vez, quinze passos.
9. **`claims.rs`** — um perfil vira exigências, e conflito bloqueia.
10. **`import.rs`** — confiar desconfiando, caps injetados.
11. **`meta.rs`, `bundle.rs`, `prepare.rs`** — traduzir bytes sem quebrar.
12. **`provider.rs` e `install_detect.rs`** — olhar para fora sem confiar.
13. **`ui_api.rs`, `ui_bridge.rs` e os binários** — três portas, uma casa.
14. **A janela e o bug das capas** — medir, errar a medida, e achar a causa.
15. **Como o projeto prova que funciona** — 158 testes, mutação, máquina limpa.
16. **Como você incrementa** — a receita de quatro passos e três exercícios.

O arquivo fica em `docs/ENTENDENDO_O_PROGRAMA.md`, no repositório. Cada título de capítulo leva o
nome do arquivo de código que ele explica, então serve como índice para consulta depois.
3. **Trilha de quem vai incrementar.** Capítulos 1, 3, 7, 11, 13 e 14. Os outros você consulta
   quando o código te chamar: cada capítulo leva o nome do arquivo no título, então dá para
   pular direto quando precisar.

Uma promessa e um aviso.

A promessa: nenhum capítulo diz "confie em mim". Todo número aqui foi medido, e quando algo
não foi, a palavra **hipótese** aparece. Você vai perceber que isso é um hábito do projeto, não
um enfeite de texto.

O aviso: eu vou usar analogias, e vou dizer onde cada uma quebra. Analogia sem esse aviso é
armadilha — a pessoa leva a analogia a sério, o código discorda, e ela conclui que não sabe
programar. Não é falta de capacidade. É analogia rodando solta.

---


## Capítulo 0 — O problema antes do código

### A pergunta que ninguém faz

Todo mundo pergunta como instalar um mod. A pergunta que realmente importa é outra:
**como se desinstala um mod quando o jogo já reescreveu os arquivos em cima?**

Essa é a pergunta que dá origem ao programa inteiro. E a resposta é desconfortável: você só
consegue desfazer aquilo que você comprovadamente escreveu.

O jogo, ao abrir, reescreve um arquivo chamado `meta`. Ele muda o conteúdo. Ele não pede licença.
Se o seu gerenciador de mods decidisse "só restauro se a versão do jogo bater", ele iria se
recusar a desfazer exatamente no momento em que você mais precisa desfazer. Pensa na ironia:
o botão de socorro quebrado porque o mundo mudou depois do acidente.

Então a regra do projeto é outra. Não é a versão do jogo que autoriza desfazer.
**É a posse.** O programa guarda, para cada arquivo que ele escreveu, uma impressão digital —
um hash. Na hora de restaurar, ele compara. Se o arquivo ainda é o que ele escreveu, ele
restaura. Se mudou, não era dele para mexer.

Guarda essa frase, porque ela volta em vários capítulos:

> Desfazer depende de posse, não de versão.

### As três falhas que a reescrita veio consertar

O projeto tem duas árvores de código: a antiga, em Python, e esta, em Rust. A árvore em Python
**não foi apagada**. Ela está congelada ali de propósito, e tem um papel específico: é o
**oráculo de comportamento**. Ou seja: quando você tem dúvida sobre o que o Rust deve fazer numa
situação esquisita, você roda a situação no Python e obedece ao resultado. Não porque Python é
melhor, mas porque ele já sobreviveu a anos de uso real e carrega decisões que ninguém documentou.

Isso é uma decisão de engenharia, e é uma decisão que economiza meses. Reescrever "do zero, do
meu jeito" é como trocar o encanamento da casa e decidir reinventar onde ficam os canos. Você
vai descobrir cada função escondida da casa antiga só quando a água não subir.

O que o Rust veio consertar:

**Primeira falha: falhar tarde e em silêncio.** Script que trata tudo como texto, que descobre
que o caminho não existia só na terceira etapa, depois de já ter mexido no jogo.

**Segunda falha: falhar no meio.** Um programa que copia mil arquivos e morre no 700 não tem
volta. O jogo fica num estado que não é o original nem é o mod. Ninguém sabe o que aconteceu.
E o usuário, com razão, culpa o programa.

**Terceira falha: confiar sem verificar.** Arquivo baixado é conteúdo de terceiro. Ele pode ser
malicioso, pode ter vinte gigabytes, pode ter um nome que o Windows não aceita. Um programa que
trata download como "só um zip" é um programa que um dia vai ser usado de arma contra o próprio
usuário.

Rust entra por causa dessas três, e não por moda. A linguagem te obriga a declarar o que pode dar
errado — e o compilador não deixa você esquecer. Isso não é garantia de programa correto. É
garantia de que a pergunta "o que acontece se isso falhar?" foi feita antes de rodar.

### O que você vai encontrar do outro lado

Uma pasta com 19 arquivos de código. Um programa de linha de comando. Uma janela nativa. Um
servidor que agentes de IA usam para operar o mesmo programa. E 158 testes automáticos.

Nenhum desses 19 arquivos existe por gosto pessoal. Cada um deles responde a uma pergunta
específica, e eu vou te mostrar qual, em ordem. A ordem não é alfabética nem por tamanho:
é **perigo primeiro**. Os arquivos que podem destruir a instalação de alguém vêm antes dos
arquivos bonitos.

### Recapitulação

- Desfazer depende de posse, não de versão do jogo.
- O Python congelado é o oráculo: ele decide o comportamento esperado.
- Rust não foi escolha estética; foi escolha para falhar cedo, falhar inteiro ou não falhar.

### Gancho para o próximo

Dezenove arquivos. Um deles é só um índice. Vamos começar por ele, porque é o que ensina a coisa
mais importante de um projeto Rust: **a biblioteca e o programa não são a mesma coisa**.

---


## Capítulo 1 — O mapa: `lib.rs` é o sumário

### Uma biblioteca, três programas

Aqui está uma confusão que trava quase todo mundo que abre um projeto Rust grande.

Você vê três arquivos em `src/bin/`: `umml.rs`, `umml_ui.rs` e `umml-mcp.rs`. E vê outros
dezessete arquivos soltos em `src/`. Qual é o programa verdadeiro?

Resposta: **nenhum deles é.** O programa verdadeiro é `src/lib.rs`.

Em Rust, um projeto pode ser duas coisas ao mesmo tempo: uma **biblioteca** (`lib.rs`) e vários
**binários** (`src/bin/*.rs`). Os binários são só cascas. A inteligência mora na biblioteca,
e cada binário é uma porta de entrada diferente para a mesma casa.

Comparação: pense num prédio. A biblioteca é o prédio. Os binários são as portas — porta de
serviço, porta da frente, porta dos fundos. Ninguém "entra no prédio da porta"; a porta não é o
prédio. Mas pela porta da frente entram visitas, pela de serviço entra carga, e a dos fundos é
onde o vigia circula.

Onde a analogia quebra: as portas de um prédio fazem a mesma coisa. Aqui, não. O `umml` fala
texto na linha de comando, o `umml_ui` desenha uma janela, e o `umml-mcp` conversa JSON com um
agente de IA. Portas diferentes, protocolos diferentes. O que elas **compartilham** é o prédio:
o mesmo motor, as mesmas regras, o mesmo lock.

E isso não é organização por estética. É o que impede o seguinte desastre: a janela permitir
aplicar mods com o jogo aberto, e a linha de comando não. Se cada porta tivesse a sua cópia da
regra, uma delas ia divergir. Aqui, a regra é uma função só, e as três portas chamam ela.

### O sumário

O `lib.rs` deste projeto faz uma coisa só: **declara módulos**. Uma lista de `mod` e alguns
`pub use`. Se você quiser saber do que o programa é feito, esse arquivo te dá a resposta em
vinte linhas.

Isso é uma convenção que vale a pena adotar no seu próprio código. Quem abre o projeto pela
primeira vez não começa pelo arquivo mais interessante: começa pelo índice. Dê um índice a ele.

### A ordem de leitura é "perigo primeiro"

A documentação do projeto lista os arquivos em ordem, e a justificativa é literalmente essa:
primeiro os que podem danificar uma instalação, depois os que decodificam, depois as superfícies.

Por que essa ordem e não a ordem do fluxo do usuário? Porque o fluxo do usuário te leva pelo
caminho fácil — clique, instala, aplica. O perigo mora nos becos: e se o arquivo já não for o
nosso? E se o caminho tentar sair da pasta do jogo? E se o processo morrer no meio?

Se você aprender o programa pelo caminho fácil, você vai incrementar no caminho fácil, e o
caminho fácil é onde os bugs nascem. Quem escreve gerenciador de mods e não estudou os becos
primeiro vai, com sorte, só perder o tempo de alguém. Sem sorte, perde os mods.

### Nomes que valem saber desde já

Rust tem três palavras que aparecem em todo arquivo e que assustam sem motivo.

**`mod`** é um módulo. Um arquivo pode ser um módulo. É divisória, não é classe.

**`pub`** é visibilidade. Sem `pub`, o item só existe dentro do módulo dele. Isso não é
burocracia: é a diferença entre "pode usar" e "pode depender". Tudo que é público é uma promessa
que você vai ter que carregar depois.

**`use`** é atalho de nome. Não carrega nada em tempo de execução. É abreviação, tipo apelido.

E uma coisa que não existe aqui, e é intencional: não há classe, não há herança, não há objeto.
Existem **estruturas** (dados) e **funções** (comportamento). Quando o projeto precisa que algo
se comporte como "um monte de coisas com a mesma cara", ele usa `enum` — e o capítulo 4 é sobre
isso, porque é ali que mora a parte mais bonita da linguagem.

### O que quebraria se a biblioteca não existisse

Se os três binários fossem três projetos separados: três cópias da regra de "jogo aberto não
recebe escrita", três cópias da verificação de posse, três chances de divergir. E, no dia em que
divergissem, o usuário perderia os mods por uma delas e não pela outra. Ninguém ia descobrir qual.

### Recapitulação

- O programa é a biblioteca; os binários são portas.
- `lib.rs` é o sumário; leia por ele.
- A ordem de leitura é perigo primeiro, porque é no beco que o bug nasce.

### Gancho para o próximo

Agora que sabemos que existe uma casa, vamos ao primeiro cômodo — e é o cômodo mais estranho de
todos, porque ele não guarda arquivo nenhum. Ele guarda **uma impressão digital**.

---


## Capítulo 2 — `target.rs`: a identidade de uma instalação

### O problema que parece trivial e não é

O programa precisa responder: "este mod está instalado em qual jogo?"

Parece bobo. Você tem uma pasta do jogo. Pronto.

Só que não. O mesmo computador pode ter duas cópias do jogo: uma no SSD, uma num HD externo.
Um amigo pode ter o jogo na Steam, outro na versão standalone. E — o caso que quebra tudo —
**a letra da unidade muda**. Hoje é `D:`, amanhã o HD externo aparece como `E:`.

Se o programa identificar a instalação pelo caminho em texto, ele vai achar que é outra
instalação. E aí ele faz a pior coisa possível: restaura o baseline errado por cima, ou pior,
decide que não tem baseline nenhum e recusa desfazer.

### A solução: um nome que não muda

A identidade não é o caminho cru. É:

> o hash SHA-256 do caminho canônico, cortado nos primeiros vinte caracteres.

Três decisões escondidas nessa frase, e as três importam.

**Canônico** quer dizer: resolvido. Sem `..`, sem link simbólico no meio, com a forma que o
sistema operacional considera definitiva. Dois textos diferentes que apontam para a mesma pasta
passam a ter o mesmo nome. Isso mata a variação de digitação e a variação de link.

**Hash** quer dizer: transformado em número de tamanho fixo. Vinte caracteres em hexadecimal.
Isso te dá duas coisas. A primeira, um nome curto e seguro para usar como pasta. A segunda —
e essa é a boa —, uma identidade que você **não consegue inventar por acidente**. Se a pasta não
existir, o hash não existe. Identidade não é chute.

**Cortado em vinte** é escolha de tamanho. Vinte caracteres hexadecimais dão oitenta bits.
Colisão acidental é ficção científica nessa escala. E o nome ainda cabe confortavelmente em
nome de pasta do Windows.

O que isso te dá: você pode mover o jogo de `D:` para `E:` e o programa reconhece. Você pode
copiar o jogo e o programa reconhece que é uma instalação **diferente** — porque o caminho mudou,
portanto o hash mudou. As duas coisas ao mesmo tempo, sem nenhuma tabela de exceções.

### Os blocos de Rust que aparecem aqui

**`String` e `&str`.** Essa é a primeira pedra no sapato de todo mundo, então vamos resolver por
analogia útil.

`String` é um caderno. Você é dono do caderno, pode escrever mais folhas, pode rasgar. Ele mora
em algum lugar da memória e tem tamanho variável.

`&str` é a **página de um caderno que é de outra pessoa**, que você está segurando embrulhada num
plástico. Você pode ler, mas não pode escrever nem arrancar folha. É uma *visão emprestada* de
um pedaço de texto.

Na prática: toda função que só precisa **ler** recebe `&str`. Toda estrutura que precisa
**guardar** o texto recebe `String`. Ler não pede posse; guardar pede.

Onde a analogia quebra: `&str` não tem nada a ver com "texto menor". Uma `&str` pode apontar para
uma página de dez megabytes. O que muda não é tamanho, é **direito de escrita** e **quem
garante que o caderno continua existindo**. Esse segundo ponto é o `lifetime`, e ele é o preço
que você paga para não ter coletor de lixo.

**Função pura.** `target.rs` é cheio delas: funções que recebem dados e devolvem valor, sem tocar
em disco, sem ler variável global, sem imprimir nada. Em Rust, isso não é estilo — é testabilidade.
Uma função pura você testa sem preparar nada, sem rede, sem arquivo. Você chama com uma entrada e
compara a saída. É por isso que este arquivo tem testes pequenos e rápidos: não tem o que
preparar.

### Por que a identidade precisa ser derivada, e nunca arbitrária

Existe uma tentação de guardar "id 1, id 2, id 3" num banco. O problema: se o arquivo do banco se
perder, os ids perdem o sentido. E se dois programas rodarem ao mesmo tempo, cada um inventa um id
diferente para a mesma pasta.

Derivar a identidade do próprio dado faz com que ela seja **reproduzível**. Qualquer processo, a
qualquer momento, calcula o mesmo nome para a mesma pasta. Sem coordenação, sem registro central.
Isso é deterministicidade, e é um tema que volta no programa inteiro: mesma entrada, mesmo
resultado, sempre.

### Recapitulação

- Identidade é hash do caminho canônico, vinte caracteres. Não se inventa, se deriva.
- `String` guarda, `&str` lê. Guardar pede posse; ler não.
- Função pura não toca o mundo, então testa sem preparar.

### Gancho para o próximo

Identidade resolvida. Agora a pergunta que dá medo: o que impede um mod malicioso de escrever
fora da pasta do jogo? A resposta é um arquivo pequeno e teimoso, e ele é o próximo.

---


## Capítulo 3 — `safety.rs`: o arquivo que impede desastre

### A pergunta central

Um pacote de mod é conteúdo de terceiro. Ele tem nomes de arquivo escolhidos por outra pessoa.
O que acontece se essa pessoa escolher um nome chamado `..\..\..\Windows\System32\algo.dll`?

Se a resposta for "o programa copia e o Windows deixa", você acabou de escrever um instalador de
malware. Não por maldade — por descuido.

`safety.rs` existe para essa resposta nunca ser "deixa".

### Três defesas, três nomes

**Primeira: o caminho relativo não pode sair da raiz.** O programa pega o caminho que veio do
pacote, junta com a pasta do jogo, resolve, e confere se o resultado **começa com** a pasta do
jogo. Se não começar, recusa. Não corrige, não "tenta de novo com outro nome". Recusa.

Recusar em vez de corrigir é decisão. Corrigir parece gentil e é veneno: você transforma um
ataque em "funcionou parcialmente", e o usuário nunca fica sabendo que o pacote tentou sair.

**Segunda: nomes que o Windows não aceita são recusados.** Você sabia que `CON`, `PRN`, `AUX`,
`NUL`, `COM1`, `LPT1` são nomes reservados no Windows desde 1981? Você não pode criar um arquivo
com esses nomes, nem com extensão. Também não pode terminar um nome com ponto ou espaço — o
Windows aceita a chamada, e depois o arquivo some.

Um pacote feito no Linux pode ter esses nomes, porque Linux nunca reclamou deles. Sem essa
defesa, o programa copia metade do mod, encontra um `CON`, falha, e deixa o jogo com metade de um
mod aplicado.

**Terceira: um lock de escrita.** Só um processo escreve por vez. O nome técnico é **advisory
lock**: um arquivo especial que o programa tenta criar de forma exclusiva. Se já existe, alguém
está trabalhando — o segundo espera ou desiste com "ocupado".

Repare na palavra *advisory*. O sistema operacional **não** impede ninguém de escrever. A trava é
um acordo entre processos educados. Serve para o caso real: você clica em Aplicar na janela e,
sem querer, roda o comando de aplicar no terminal. Dois escritores, um estrago.

E tem um detalhe de robustez que vale ouro: se o programa morrer travado, o lock fica órfão. Por
isso existe prazo de validade — passados dez minutos, o próximo processo assume que o dono morreu
e toma o lock. Sem isso, um travamento deixaria o programa inutilizável até o reboot.

### `Result` e o operador `?`

Aqui está o coração de Rust, e ele é mais simples do que a fama.

Em Rust não existe exceção escondida. Uma função que pode falhar **diz que pode falhar**, no tipo
de retorno. `Result<Coisa, Erro>` significa: ou vem `Coisa`, ou vem `Erro`. Nunca os dois.
Nunca nenhum dos dois.

Pense num formulário de banco. Ou o dinheiro sai e vem o comprovante, ou não sai e vem o motivo
da recusa. Não existe "deu certo, mas não sei". E o mais importante: o comprovante e a recusa são
objetos diferentes. Você não pode usar um como se fosse o outro sem escrever `unwrap`, que é a
palavra mais honesta da linguagem — significa "eu aposto que não falha, e se falhar eu quebro".

E o operador `?` é a abreviação do tédio. Cada linha que termina em `?` significa: "se deu erro,
devolve esse erro para quem me chamou; se deu certo, segue com o valor". Sem ele, você escreveria
um `match` de cinco linhas em cada operação. Programas reais têm centenas dessas. O `?` é o que
torna isso legível.

O que `?` **não** faz: ele não esconde o erro. Ele **propaga**. Quem chama decide o que fazer. O
programa só engole erro se alguém escrever isso explicitamente, e aí a culpa é de quem escreveu.

### `Path` e `PathBuf`

Dois tipos para caminho, e a diferença é a mesma de `&str` para `String`.

`Path` é a visão emprestada. `PathBuf` é o dono, o que você pode crescer. Eles existem porque
caminho **não é texto**. No Windows o separador é `\`, e caminhos podem ter prefixos de unidade e
caminhos longos. Tratar caminho como string e sair concatenando com barra é o jeito artesanal de
criar bug — e o jeito mais comum de vazar pasta.

`PathBuf::push` sabe juntar. `canonicalize` sabe resolver. E como o tipo é diferente de texto, o
compilador te impede de passar caminho onde se espera texto e vice-versa. Isso parece burocracia
até o dia em que impede você de chamar a função errada.

### `Drop`: o que roda quando a coisa acaba

Rust não tem coletor de lixo, mas tem um conceito ainda melhor: quando um valor sai do escopo,
o código de limpeza dele roda. Automaticamente. Sem `try/finally`, sem esquecer.

O lock usa isso. Não existe função "liberar lock" para alguém esquecer de chamar. Existe uma
implementação de `Drop` no guarda do lock. Quando o guarda morre — no fim da função, num retorno
de erro, num `?` que propagou — o `Drop` roda e o lock é liberado. **A liberação é garantida pela
forma do código, não pela disciplina de quem escreve.**

Guarda essa ideia, porque ela é o motivo de o programa conseguir prometer "não deixa lixo no
meio": as garantias estão na estrutura, não na memória de quem programou.

### Onde a analogia quebra

Falei que `Result` é como formulário de banco. A analogia quebra num ponto importante: banco tem
atendente humano que pode decidir. Aqui não tem ninguém. `Result` é só um tipo. A "decisão" é
escrita, em código, com `match` ou `?`. Não existe intuição salvando o programa.

### Recapitulação

- Caminho relativo que sai da raiz é recusado, não corrigido.
- Nomes reservados do Windows são recusados antes de virar bagunça.
- `?` propaga erro; `Drop` limpa sozinho. Garantia por estrutura, não por disciplina.

### Gancho para o próximo

Temos identidade e temos defesa. Mas ainda falta o mais difícil de todos: **como saber onde
paramos** depois que a energia cai no meio da cópia.

---


## Capítulo 4 — `scope.rs` e `journal.rs`: diário de bordo

### O que é "no meio"

Todo programa sério que mexe em arquivos enfrenta a mesma cena: o processo morre no arquivo
número setecentos de mil. Não morre por preguiça — morre porque acabou a bateria, porque o
usuário matou no gerenciador de tarefas, porque o HD USB foi arrancado.

O que existe no disco naquele instante? Setecentos arquivos do mod novo, trezentos do antigo, e
uma pasta que não é nenhuma das duas coisas. Isso é o estado em que ninguém consegue raciocinar.

A solução é antiga como a computação: **escreva o que você vai fazer antes de fazer**.

### `scope.rs`: qual instalação é esta, neste momento

Antes de tudo, o programa precisa de um conceito: a combinação de

> qual jogo (o `target` do capítulo 2) mais a impressão digital dos metadados daquele jogo.

Por que os metadados entram na conta? Porque o jogo tem versão. Você pode ter o mesmo caminho com
duas versões diferentes do jogo ao longo do tempo — atualizou, mudou. O mod preparado para uma
versão pode não servir na outra.

Então "escopo" é: esta instalação, **neste estado**. É o que permite ao programa dizer "o mod que
você preparou era para outro estado do jogo" em vez de aplicar e deixar o jogo quebrado.

E tem uma sutileza de projeto aqui: o escopo é uma **estrutura de dados**, não um conjunto de
variáveis globais espalhadas. Isso significa que ele pode ser passado, comparado, guardado,
testado. Se fosse global, cada teste teria que resetar o mundo.

### `journal.rs`: a máquina de estados

O diário tem três fases e **não existe quarta**:

**Snapshotting** — "estou fotografando o que existe hoje".
**Applying** — "estou escrevendo".
**Committed** — "terminei de escrever, e o resultado é este".

Grave essas três palavras em ordem. Elas são o esqueleto do programa.

O motivo de existir uma fase de fotografia separada da fase de escrita é a diferença entre "não
sei o que havia antes" e "sei o que havia antes". Se o diário já diz `Applying`, o programa sabe
que pode ter acontecido estrago e sabe **o que** comparar. Se dissesse só "comecei", não haveria
como distinguir "não comecei" de "comecei e estraguei".

O que o diário guarda: um número de versão do formato, o identificador da transação, o `target`,
a fase, e um **manifesto** — uma tabela que mapeia cada caminho relativo para duas coisas: se o
arquivo existia antes, e o hash que ele tinha. Isso é a fotografia.

Repare que o manifesto guarda `existed`. Isso é um bit de ouro: existir e estar vazio são coisas
diferentes. Apagar um arquivo que o jogo criou sozinho é tão errado quanto deixar um que o mod
pôs. Sem esse bit, "restaurar" vira "apagar o que não estava escrito", e o jogo perde arquivo
legítimo.

### `enum` com dados: a parte mais bonita

Em Rust, `enum` não é "lista de constantes". Cada variante pode **carregar dados**, e cada
variante pode carregar dados **diferentes**.

Comparação: um `enum` é um formulário com caixas de tamanhos diferentes. A caixa "fase" tem um
campo. A caixa "erro de caminho inválido" tem um campo com o caminho. A caixa "erro de jogo
aberto" não tem campo nenhum. O formulário é um só; o conteúdo depende de qual caixa foi marcada.

Onde a analogia quebra: em linguagem com classe, você faria uma hierarquia — classe base `Erro` e
subclasses. Aqui não tem herança nem ponteiro para base. O `match` substitui a hierarquia. E isso
é melhor do que parece, porque `match` é **exaustivo**: o compilador te obriga a tratar cada
variante. Você não pode esquecer um caso. Em hierarquia de classe, esquecer um caso é o normal.

E quando alguém adiciona uma variante nova no futuro? O código antigo **para de compilar** até
alguém decidir o que fazer com ela. Isso é o compilador trabalhando de graça como revisor de
código. É o motivo de o projeto conseguir ter três interfaces sem que uma fique para trás.

### Determinismo na prática

O diário também ensina uma escolha pequena e importante: o nome da transação é único — derivado,
não aleatório. E o caminho do diário é estável.

Por quê? Porque teste automático precisa de previsibilidade. Se o nome da pasta mudasse a cada
execução por sorteio, o teste que verifica "o diário foi escrito" teria que adivinhar o nome. Um
gerador aleatório é uma dependência invisível: ele faz o mesmo código dar resultados diferentes
sem que ninguém tenha mudado nada. Programa que mexe em disco não pode se dar esse luxo.

### Recapitulação

- Três fases: fotografar, escrever, confirmar. Não existe quarta.
- O manifesto guarda hash **e** se o arquivo existia. Os dois importam.
- `enum` com dados mais `match` exaustivo: o compilador vira revisor de completude.

### Gancho para o próximo

Se o programa morre na fase `Applying`, alguém precisa voltar e arrumar. Esse alguém é
`recovery.rs` — e ele faz a coisa mais desconfiada do projeto: verifica tudo duas vezes.

---


## Capítulo 5 — `recovery.rs`: ressuscitar sem confiar em ninguém

### A cena

Você abriu o programa de novo depois do travamento. Existe um diário dizendo `Applying`. O que
você faz?

A resposta ingênua: "restauro a fotografia". A resposta correta é mais chata e mais segura:
"restauro, mas **confiro** cada passo, e se a realidade não bate com o diário, eu paro e conto".

### Por que conferir duas vezes não é paranoia

Primeira conferência: o diário é coerente? O manifesto aponta para arquivos que existem? A
transação é da mesma instalação?

Segunda conferência: o que eu estou prestes a escrever é o que o diário dizia? Depois de
escrever, o arquivo ficou com o hash esperado?

Parece redundante. Não é, porque entre as duas conferências aconteceu a coisa mais comum do
mundo: o tempo passou. O arquivo mudou. O antivírus mexeu. O usuário editou à mão. O jogo
atualizou sozinho na Steam enquanto o programa estava fechado.

Se você restaura sem conferir o estado **atual**, você sobrescreve a mudança de outra pessoa. Isso
é o pior tipo de bug: o que apaga trabalho alheio. E o pior de todos é aquele que apaga trabalho
alheio com a interface dizendo "restaurado com sucesso".

### A regra que sobra: só desfaço o meu

Aqui a regra do capítulo 0 volta, agora com dentes.

O programa guarda em `active.json` a lista do que ele escreveu, com hash. Na hora de recuperar, ele
compara o hash do arquivo em disco com o hash registrado.

- Bate: o arquivo é o que nós escrevemos. Podemos restaurar por cima, sem culpa.
- Não bate: alguém mudou. **Não é nosso.** Não toca. Reporta.

Isso resolve dois mundos ao mesmo tempo. Se o jogo reescreveu os metadados ao abrir, o arquivo
não bate, e o programa não estraga — só avisa. Se um mod foi atualizado por fora, mesmo resultado.

E tem uma consequência elegante: o programa não precisa saber a versão do jogo para desfazer. Ele
precisa saber **se ele mesmo escreveu aquilo**. Uma condição que ele pode verificar localmente,
sem perguntar para ninguém, sem tabela de compatibilidade, sem atualização de banco de dados.

### O erro que quase todo mundo comete aqui

A tentação é usar a versão como critério. "Só restauro se o jogo for a versão 2.3."

Por que isso falha? Porque o jogo muda de versão **depois** de você aplicar o mod, e o seu
trabalho de restauração é justamente para o momento em que as coisas já mudaram. Você construiu
uma porta que só abre quando ninguém precisa passar. É o tipo de decisão que parece conservadora
e é, na prática, abandono.

### Como isso vira teste

Existe uma fixture — um cenário montado de propósito — chamada "recuperação interrompida". O teste
cria um diário em `Applying`, coloca o disco num estado intermediário, roda a recuperação e
verifica que o resultado é o estado original.

Isso é diferente de testar função. Você está testando **um desastre**. E a única forma honesta de
testar desastre é reproduzir o desastre.

Junto com ela existem outras cinco fixtures, e cada uma é um desastre diferente: baseline velho,
arquivo mudado por fora, alvo órfão, incompatibilidade declarada, grupo de opções bloqueado. Se
você for incrementar o programa, essas seis são a sua rede: qualquer mudança que quebre uma delas
está mexendo em terreno que já custou caro.

### Onde a analogia quebra

"Ressuscitar" sugere que o programa traz o passado de volta. Não traz. Ele **reconstrói** um estado
a partir de anotações e de verificação. Se as anotações estiverem erradas e o disco concordar com
elas, ele vai restaurar errado com toda a confiança do mundo. O que protege não é a boa intenção:
é o hash. É por isso que o hash é verificado duas vezes em pontos diferentes do caminho.

### Recapitulação

- Diário em `Applying` autoriza recuperação, mas cada passo é conferido contra o disco.
- Só desfazemos o que tem hash nosso. Mudou, não toca.
- Desastre se testa reproduzindo desastre, não simulando função.

### Gancho para o próximo

Chegamos ao ponto em que o programa finalmente toca o jogo. E aqui existe uma pergunta que quase
ninguém faz e que decide se o usuário perde os mods ou não: **quem é o dono de um arquivo?**

---


## Capítulo 6 — `deploy.rs`: quem é o dono do arquivo

### A armadilha do "original"

Todo gerenciador de mods precisa guardar o arquivo original antes de substituir. O nome técnico é
**baseline**: a linha de base, o estado vanilla, o "antes".

A pergunta que separa um gerenciador bom de um gerenciador perigoso é: **quando** você troca esse
baseline?

O reflexo é: "sempre que eu aplicar, atualizo o baseline com o que estava lá". Parece
razoável — o baseline fica sempre fresco, sempre igual ao disco.

Está errado, e o erro é grave. Pensa comigo. Você aplicou o mod do cabelo azul. Depois aplicou o
mod do vestido. Na segunda aplicação, o arquivo em disco **já era o do mod do cabelo azul**.
Se você atualizar o baseline com ele, você acabou de gravar bytes de mod como se fossem vanilla.

Agora desinstala tudo. O que volta? Um vestido de pixels que nunca existiu no jogo original.

Por isso a regra do projeto é seca: **o baseline é capturado uma vez**. Atualizar é uma operação
explícita, nunca um efeito colateral de aplicar. Efeito colateral silencioso em gerenciador de
mods é como remédio com contraindicação escondida no rodapé.

### Os arquivos que o `deploy` escreve

O layout é simples de propósito, porque você vai precisar olhar para ele com o Explorer aberto
algum dia:

- `baseline/<caminho relativo>` — os bytes vanilla daquele arquivo;
- ao lado, um registro de hash, para saber se o que está guardado é realmente o que foi guardado;
- e uma marca de "este arquivo não existia", porque **não existir** é um estado que precisa ser
  restaurado também.

Aquele terceiro item merece um segundo. Se o mod adicionou um arquivo novo, "restaurar" ele
significa **apagar**. Se você só sabe restaurar conteúdo, você nunca consegue desfazer uma adição.
É por isso que existe a marca de ausência — e é por isso que o capítulo do diário insistiu no
mesmo ponto. Duas vezes, em dois lugares diferentes, o programa guarda o fato de que algo *não
estava lá*. Isso não é redundância, é o mesmo erro evitado em duas camadas.

### O documento de baseline e a recusa

Junto com os bytes, existe um documento que registra **de qual instalação** e **de qual versão de
metadados** aquele baseline veio.

E aqui está a decisão que eu quero que você roube para o seu próprio código: baseline sem
fingerprint é **recusado**. Não é aceito com aviso. Não é aceito "assumindo". Recusado.

Por que tanta rigidez? Porque a alternativa é o pior cenário possível: restaurar o vanilla de
*outra* instalação por cima do seu jogo. Isso parece funcionar — o jogo até abre — e deixa um
arquivo que é de uma versão diferente, corrompendo algo que você não vai descobrir até daqui a
duas semanas, quando o jogo travar num loading específico e você culpar o driver de vídeo.

Fail closed. Essa é a expressão. Quando falta informação para decidir com segurança, o sistema
**nega**, em vez de adivinhar. Em gerenciador de mods, negar é sempre mais barato que adivinhar.

### Capturar antes de copiar

No caminho de escrita, a ordem é: primeiro a fotografia do arquivo atual, depois a cópia do mod.

Essa ordem parece óbvia escrita assim, e é fácil inverter sem perceber quando você está codando.
Se você copia primeiro, o "atual" que você ia fotografar já virou o mod. Você perdeu o original
para sempre, sem nenhum erro aparecer na tela. O programa diria "aplicado com sucesso", e estaria
tecnicamente correto e moralmente errado.

Ordem em código de sistema não é estilo. Ordem é correção.

### Onde a analogia quebra

Falei em "fotografia". Uma fotografia é fiel. Um baseline **não** é fiel ao jogo original do
fabricante: ele é fiel ao estado do seu disco no momento da captura. Se você já tinha um mod
aplicado antes de usar este programa, o seu "vanilla" tem esse mod dentro. O programa não tem como
saber. Ele só promete te devolver o estado em que ele te encontrou.

### Recapitulação

- Baseline se captura uma vez; atualizar é explícito e nunca efeito colateral.
- "Arquivo não existia" também é um estado para restaurar.
- Fail closed: sem fingerprint, recusa. Negar é mais barato que adivinhar.

### Gancho para o próximo

Agora uma ideia que vai parecer exagero e não é: `baseline.rs` usa o **sistema de tipos** para
impedir que alguém chame a restauração sem ter verificado antes. Não é comentário, não é regra de
revisão. É o compilador.

---


## Capítulo 7 — `baseline.rs`: o tipo como prova

### O problema do "você lembra de verificar?"

Toda verificação que depende de alguém lembrar vai falhar um dia. Não por incompetência: por
segunda-feira.

Você escreve uma função que restaura. E escreve no comentário: "chame `verify` antes". Um ano
depois, alguém novo no projeto escreve outro caminho de restauração, não lê o comentário, e o bug
existe. O comentário era boa intenção, não garantia.

Rust permite transformar boa intenção em garantia estrutural. E `baseline.rs` faz exatamente isso.

### Dois tipos em vez de um

Existe o tipo do baseline não verificado, e existe o tipo do baseline **verificado**. São tipos
**diferentes**. A função que restaura só aceita o segundo.

Como você consegue o segundo? Só por uma função: a de verificação. Não existe outro caminho. Não
tem construtor público que fabrique o tipo verificado a partir do nada.

Consequência: a restauração sem verificação **não compila**. Não é "não deveria". Não compila.

Isso tem nome no mundo da programação: *typestate* — o tipo carrega o estado, e a máquina de
estados fica no sistema de tipos. Vale memorizar porque você vai reconhecer em vários projetos
sérios, e é uma das coisas que Rust faz melhor que quase toda linguagem.

Onde a analogia quebra: esse token não prova nada sobre o mundo real. Ele prova que **o código
chamou a verificação**. Se a verificação estiver com bug, você tem um token bonito e um resultado
errado. Tipo não substitui teste; tipo elimina categoria inteira de erro de programação.

### `Sha256Hex`: digest que não é texto

Existe também um tipo para o hash, e ele só nasce pela função que valida o formato.

Por que não usar texto e conferir depois? Porque "depois" é sempre "em algum lugar". A regra
passa a depender de todos os pontos do programa lembrarem. Com tipo próprio, um digest malformado
não consegue existir como valor. A verificação acontece na porta de entrada, uma vez.

E tem uma ligação direta com o diário: o registro de snapshot usa um opcional no campo de hash.
Por quê? Porque **string vazia não é digest**. No Python, campo vazio virava `""` e o código
tinha que checar "é vazio ou é hash?" em cada leitura. Aqui, ou tem `Some(hash)`, ou não tem hash
nenhum. O `Option` torna a diferença entre "ausente" e "vazio" impossível de confundir.

### `StaleBaseline`: o erro com nome

Quando o baseline é de outra versão, o programa não diz "erro". Ele devolve um erro **específico**,
com nome próprio.

Isso parece detalhe. É o que decide se a mensagem na tela vai ser útil. "Ocorreu um erro" é a
mesma mensagem para senha errada e para disco cheio. Erro nomeado permite que a interface diga:
"o baseline guardado é de outra versão do jogo; capture de novo". Um usuário consegue agir com
isso. Ninguém consegue agir com "erro".

### Verificar antes de copiar

`restore` confere o payload contra o digest **antes** de tocar no disco. Se o arquivo guardado
corrompeu — HD com setor ruim, sync interrompido, antivírus que "quis ajudar" — a restauração
falha antes de estragar. E o estado atual do jogo continua o que era.

Isso é a mesma filosofia de novo, agora no nível do byte: não escreva nada que você não tenha
verificado hoje.

### Recapitulação

- Dois tipos no lugar de um comentário: a restauração sem verificação não compila.
- Digest é tipo, não texto. `Option` distingue ausente de vazio.
- Erro nomeado é o que permite mensagem útil na tela.

### Gancho para o próximo

Tipos impedem erro de programação. Mas não impedem o erro mais humano de todos: **duas pessoas
usando o programa ao mesmo tempo**. É o capítulo da ordem, e é o mais longo do curso — porque é
onde tudo junto finalmente roda.

---


## Capítulo 8 — `apply.rs`: um escritor por vez

### O que "aplicar" significa de verdade

Aplicar um perfil é responder: quais arquivos de mod devem estar no jogo, agora? E depois fazer o
disco concordar.

Repare que a frase tem duas partes. A primeira é **decidir**. A segunda é **executar**. Quase todo
bug de gerenciador nasce de misturar as duas: decisão tomada no meio da execução, quando o disco
já mudou e você está lendo um estado que não é mais verdade.

O programa separa. Existe a resolução (o capítulo dos claims) e existe a transação (este).

### A fila dos quinze passos

Vou listar o que acontece, na ordem em que acontece, porque essa ordem é a própria tese deste
capítulo. Sem números de linha — o nome da função basta para você achar.

Um. Olha se a resolução está bloqueada. Está bloqueada? Para aqui, antes de tocar em qualquer
coisa.

Dois. Lê o escopo real: esta instalação, este estado de metadados.

Três. **Toma o lock.** Um escritor por vez, o lock do capítulo 3. E note: ele é tomado antes de
verificar o resto. O programa prefere segurar o lock durante um trabalho que vai ser recusado do
que descobrir no meio que havia outra pessoa escrevendo.

Quatro. Confere se o fingerprint declarado no claim bate com o que o jogo realmente tem.

Cinco. **Recupera transação interrompida.** Antes de qualquer trabalho novo. Se sobrou bagunça da
execução anterior, ela é desfeita agora. Isso é o capítulo 5 entrando em cena no ponto exato.

Seis. Confere o escopo do baseline, contra a marca de instalação.

Sete. Lê o `active.json` e monta o conjunto de arquivos afetados: os claims do perfil, mais tudo
que já está ativo. Por quê a união? Porque aplicar não é só adicionar. Arquivo que estava ativo e
saiu do perfil precisa **voltar** ao vanilla. Esquecer essa união é o bug clássico: o usuário
desmarca um mod, aplica, e o mod continua lá.

Oito. Cria o diretório da transação, com nome único.

Nove. Escreve o diário na fase **Snapshotting**.

Dez. Faz a fotografia: para cada arquivo afetado, copia atomicamente e calcula o hash. Alimenta o
manifesto.

Onze. Muda o diário para **Applying**. A partir daqui, o programa está dizendo para o futuro: "se
eu morrer, houve mutação".

Doze. Para cada arquivo: calcula o hash do que eu vou escrever; se já está igual, não escreve
nada — e se não há baseline para adotar, recusa em vez de assumir; senão, **captura o original,
copia, e verifica depois de copiar**.

Treze. Escreve o `active.json` atomicamente. Esse é o registro de posse — a fonte da verdade de
"quem escreveu o quê".

Catorze. Muda o diário para **Committed**.

Quinze. Apaga o diretório da transação.

### O passo doze é o coração

Olha a ordem dentro do passo doze outra vez: capturar, copiar, verificar.

Três operações. Cada uma pode falhar de um jeito diferente, e cada falha tem consequência
diferente. Capturar antes garante que o original exista mesmo se a cópia falhar no meio. Verificar
depois garante que a cópia não foi parcial.

E o caso "já está igual" é onde mora uma sutileza que custou caro em algum momento: se o arquivo
que está em disco já é exatamente o que você quer escrever, o programa não escreve. Isso evita
desgaste inútil e evita mexer no arquivo à toa. Mas se **não existe baseline** para esse arquivo,
ele não pode simplesmente "adotar" o que está lá como sendo o original — porque o que está lá pode
ser o mod de outra pessoa. A decisão é recusar.

### O lock morre sozinho

O guarda do lock é um valor local. Ele vive até o fim da função. No fim da função — deu certo ou
deu erro — ele sai do escopo, o `Drop` roda, o lock é liberado.

Não existe linha de código dizendo "liberar lock". Isso é design, não economia de digitação.
Código de limpeza escrito à mão é código que alguém esquece no caminho de erro. E caminho de erro
é exatamente onde esquecer é fatal: o programa ficaria travado para sempre, e o usuário
reinstalaria o app achando que resolveu.

### Duas funções de aplicar, e por quê

Existe a versão que aplica claims, e existe a versão que aplica **vazio**: um perfil sem mods.

Por que ter uma função só para isso? Porque "voltar ao vanilla" é uma operação que precisa passar
pelo mesmo protocolo: recuperar, checar escopo, diário, commit, limpeza. Se você escrever um
caminho separado e mais simples para o vazio, você criou um caminho **sem** as garantias — e a
operação mais usada para sair de encrenca é justamente ela.

Isso é um princípio: o caminho de emergência não pode ser o caminho menos testado.

### Onde a analogia quebra

Falei em "fila de quinze passos", o que sugere esteira com alguém no comando. Não tem. Quem
garante que a ordem é essa é o código, e o código pode ser mudado por qualquer pessoa amanhã.
A ordem sobrevive por dois motivos: tem teste que quebra se mudar, e tem comentário que explica
por quê. Se você for incrementar, essa é a linha que não se move sem entender.

### Recapitulação

- Decidir e executar são fases separadas.
- Recuperação vem antes do trabalho novo; lock vem antes de tudo.
- Capturar, copiar, verificar — nessa ordem. E o caminho "vazio" passa pelo mesmo protocolo.

### Gancho para o próximo

Faltou uma pergunta no meio do caminho: quem decidiu **quais** arquivos aplicar? A resposta é o
arquivo de claims, e ele tem um guarda de trânsito que eu quero te apresentar: o bloqueio.

---


## Capítulo 9 — `claims.rs`: um perfil vira exigências

### Traduzindo a palavra

Um perfil é uma lista de mods que a pessoa quer. Um claim é uma **exigência sobre um arquivo**.

A diferença é a mesma entre pedido e contrato. "Quero o mod do vestido" é pedido. "O arquivo
`character/chara0001/body` deve ter este hash, e este conteúdo está no pacote tal" é exigência.

O programa precisa da segunda forma porque a primeira não é verificável. Um perfil te diz a
intenção; um conjunto de claims te diz o que fazer, arquivo por arquivo.

### O guarda de trânsito

Aqui está a regra que mais previne dor de cabeça: **dois mods disputando o mesmo arquivo é um
bloqueio**.

Não é "o último ganha". Não é "aplica os dois e o jogo decide". É bloqueio: o programa recusa
aplicar e explica quem está brigando por quê.

Por que tão duro? Porque o resultado de "o último ganha" é um jogo que abre com metade da textura
do mod A e metade do mod B, e um usuário que não tem a menor ideia de qual dos dois está com
problema. A mensagem fácil ("aplicado") esconde um estado impossível de diagnosticar.

Recusar parece pior no momento e é melhor no dia seguinte. Isso é uma constante em software de
sistema: a dor pequena e imediata compra a ausência da dor grande e difusa.

### Declarado versus medido

O claim carrega um **fingerprint declarado**: qual estado de jogo ele espera.

Na hora de aplicar, o programa compara o declarado com o **medido** — o que a instalação
realmente é.

Se não bate, o programa avisa com erro nomeado: este mod foi preparado para outro estado do jogo.

Por que declarar em vez de descobrir? Porque "descobrir" exige adivinhar, e adivinhar em binário
não tem como dar certo. O pacote sabe para o que foi feito; o programa pergunta em vez de supor.

### A biblioteca já existente

Um detalhe de estratégia que vale ouro para quem vai portar sistema: o Rust **lê** a biblioteca
escrita pelo build antigo. Ele não exige migração.

Isso é decisão de engenharia de produto, não preguiça. Permite testar o motor novo no jogo real
antes de portar importação e preparo. Se você esperasse tudo ficar pronto para testar qualquer
coisa, você descobriria os erros fundamentais tarde demais — com centenas de linhas em cima de uma
premissa errada.

Portar por dentro, mantendo o contrato de dados antigo, é como trocar o motor do carro com o carro
ainda rodando. Mais desconfortável de escrever, muito mais seguro de descobrir erro.

### Onde a analogia quebra

"Guarda de trânsito" sugere alguém decidindo caso a caso. Não tem ninguém. O bloqueio é uma
condição calculada: dois claims apontando para o mesmo caminho relativo, no mesmo perfil. Se você
quiser incrementar e relaxar essa regra, o lugar existe e é nomeado — e aí você assume o
diagnóstico ruim que vem junto.

### Recapitulação

- Perfil é intenção; claim é exigência verificável sobre arquivo.
- Dois mods no mesmo arquivo bloqueiam. Recusar agora evita estado indiagnosticável depois.
- Declarado se compara com medido; não se adivinha.
- O motor novo lê a biblioteca do antigo de propósito: testar cedo vale mais que pureza.

### Gancho para o próximo

Agora, o arquivo que recebe coisas do mundo externo — pasta, zip, sete-zip — e precisa sobreviver
a um pacote hostil sem quebrar a máquina de ninguém.

---


## Capítulo 10 — `import.rs`: confiar desconfiando

### O que entra pela porta

Importar é pegar uma pasta ou um arquivo compactado e colocá-lo na biblioteca do programa.

Aqui entra conteúdo de **terceiro**. Um uploader desconhecido fez aquele arquivo. Ele pode ter
sido feito com boa intenção e ainda assim ter vinte mil arquivos, porque o cara compactou a pasta
inteira do projeto por engano.

Então a primeira decisão é: **caps**. Limites.

O programa define teto de entradas e teto de bytes — e os valores são da ordem de vinte mil
arquivos e oito gigabytes. Não é para implicar com mod pequeno; é para o programa não tentar
extrair um arquivo que, descompactado, seria maior que o disco.

Esse é o ataque mais chato de explicar e o mais fácil de sofrer: a **bomba de descompactação**. Um
arquivo de dez megabytes que vira cem gigabytes quando extraído. O programa morre, o disco enche,
e ninguém entende o que aconteceu, porque o arquivo "era pequeno".

### O detalhe que ensina Rust

Os limites **não são constantes lidas de dentro da função**. Eles são **injetados**: existe uma
estrutura de caps que a função recebe.

Por quê? Porque teste. Se o limite é uma constante de vinte mil, para testar o comportamento no
limite você precisa criar vinte mil arquivos. O teste fica lento, e teste lento é teste que ninguém
roda.

Com injeção, o teste passa `Caps { entradas: 3 }`, cria quatro arquivos, e verifica a recusa em
milissegundos. O comportamento testado é o mesmo; o custo é zero.

Em linguagem com injeção de dependência por framework, isso é cerimônia. Aqui é só um parâmetro.
E o nome do padrão vale saber: **injeção de parâmetro**. Você não precisa de contêiner de injeção
para escrever código testável — precisa de funções que aceitam o que variam.

### Nomes, de novo

O import precisa sanitizar o nome do mod para virar pasta. Sanitizar significa: tirar o que o
Windows não aceita, normalizar, e recusar o que não dá para transformar em nome seguro.

E aqui volta o capítulo 3: recusar, não corrigir criativamente. Um programa que "conserta" o nome
de um pacote hostil está fazendo trabalho de atacante de graça.

### Imutabilidade: por que reimportar é recusado

A biblioteca guarda versões em pastas separadas. Reimportar o mesmo mod na mesma versão é
**recusado**, não substituído.

Pensa no que substituir significaria. Você aplicou o mod. O jogo tem os bytes daquele mod. Aí você
reimporta "a mesma versão" — e ela é diferente, porque o uploader trocou o arquivo sem mudar a
versão. Agora o baseline, o `active.json` e o disco têm três opiniões diferentes sobre o que é o
arquivo.

Recusar mantém a história intacta. Se a pessoa quer a versão nova, ela importa como versão nova.

Uma biblioteca de mods não é pasta de downloads. É **registro**. Registro que se reescreve não
serve para restaurar nada.

### Onde a analogia quebra

"Confiar desconfiando" soa como paranoia generalizada. Não é. O programa confia no formato e
desconfia do tamanho e do nome. Ele não tenta detectar malware — isso não é trabalho dele e ele
faria mal. Ele só garante que o que ele mesmo faz (ler, copiar, descompactar) não vai derrubar a
máquina nem sair da pasta.

Saber o que **não** é sua responsabilidade é parte de projetar bem. Um gerenciador que promete
antivírus embutido está prometendo o que não consegue cumprir.

### Recapitulação

- Caps contra bomba de descompactação: limite de entradas e de bytes.
- Limites injetados, não constantes: teste rápido testa o mesmo comportamento.
- Reimportar é recusado, porque biblioteca é registro, não pasta de download.
- Não é papel do programa detectar malware; é papel dele não estourar a máquina.

### Gancho para o próximo

Metade do caminho. Agora vem a parte que parece mágica e não é: decodificar o arquivo do mod para
o formato que o jogo realmente lê. É onde o programa deixa de ser gerenciador de arquivos e vira
tradutor.

---


## Capítulo 11 — `meta.rs`, `bundle.rs`, `prepare.rs`: traduzir sem quebrar

### O problema em uma frase

O arquivo que o mod traz **não** é o arquivo que o jogo lê. Ele é parecido, tem o mesmo conteúdo
útil, e está codificado de um jeito que o jogo não aceita.

Então o programa precisa fazer três perguntas, em ordem:

Um: qual é o nome interno deste pacote? Dois: esse nome corresponde a qual arquivo do jogo? Três:
como eu transformo os bytes?

Três arquivos, uma pergunta cada. E essa divisão não é organização: é depuração. Quando algo dá
errado, saber **qual das três** falhou é a diferença entre cinco minutos e uma tarde.

### `bundle.rs`: ler o nome

Um arquivo de mod é um *AssetBundle* do Unity — o formato que o motor da Unity usa para empacotar
asset. Dentro dele existe uma tabela, e nela está o nome do pacote.

O programa lê **só** o que precisa: a classe cento e quarenta e dois, que é a classe de AssetBundle.
O resto é ignorado.

Ler só o necessário não é preguiça. É superfície de ataque menor. Todo parser que tenta entender
tudo é um parser que quebra com entrada estranha. Aqui, entrada estranha deve produzir erro, nunca
pânico.

E "nunca pânico" tem consequência prática: pânico em Rust aborta o processo (ou desenrola, mas o
resultado é o mesmo para o usuário: fechou). Um mod malformado não pode fechar o gerenciador no
meio de uma escrita. Então o parser devolve `Result` em cada leitura de byte, e existe teste
específico com bundle hostil — um arquivo truncado, com tamanho absurdo declarado no cabeçalho.

Esse teste é um dos seis adversariais mais profundos do projeto. Ele existe porque alguém, um dia,
vai baixar um mod corrompido. Isso não é hipótese remota: é rotina.

### `meta.rs`: a tabela que o jogo esconde

O jogo mantém um banco de dados — SQLite — que mapeia caminho de asset para pacote. E ele é
**criptografado**, com uma variante de SQLite que aceita chave na própria URI de conexão.

Duas consequências de projeto, e a segunda é a boa.

Primeira: para abrir, você precisa da chave. Segunda: **a chave muda**. Ela roda com a manutenção
do jogo.

Aqui a tentação é embutir a chave no código compilado. E é o que muita gente faz. O problema
aparece no dia em que a chave muda: todo mundo que baixou o programa fica sem funcionar, e a única
saída é uma versão nova. Você transformou uma mudança de dados em um release emergencial.

A decisão do projeto é o oposto: a chave é **fornecida pelo chamador**. Ela não mora no motor. Ela
chega por parâmetro — na linha de comando é a flag de chave, na janela vem das configurações — e
se estiver velha, o programa produz erro **acionável**: diz que a chave provavelmente mudou e o que
fazer. Não entra em pânico, não pede build novo.

O nome disso é separar política de mecanismo. O mecanismo (abrir SQLite criptografado) é do motor.
A política (qual é a chave de hoje) é do mundo lá fora, e muda sem aviso.

### `prepare.rs`: a transformação

A cadeia, em quatro passos:

Ler o nome do pacote. Procurar esse nome na tabela. Descobrir o caminho de destino e a chave de
decodificação daquele pacote. Decodificar.

A decodificação é uma operação simples chamada XOR: byte a byte, você combina o conteúdo com uma
sequência derivada da chave. Não é criptografia séria — é ofuscação. E isso muda tudo sobre como
você deve tratá-la: não é um segredo a proteger, é uma transformação a reproduzir.

O detalhe que mais confunde quem começa: existem **dois** offsets diferentes. Um diz de onde o
nome do pacote começa a ser lido; outro diz a partir de **qual byte** o conteúdo codificado
começa — e esse é duzentos e cinquenta e seis. Antes disso, o arquivo está no formato do Unity e
não deve ser tocado.

E o critério de aceitação é o mais duro possível: **igualdade byte a byte** com o arquivo que o
build antigo gerou. Não é "o jogo abriu". Não é "parece certo". É comparação binária.

Por que tão exigente? Porque "o jogo abriu" é um teste que passa com noventa e nove por cento do
arquivo correto. A textura pode estar trocada, o modelo pode estar com um osso no lugar errado, e
o jogo abre. Só o byte a byte pega isso.

### `library.rs`: a fábrica

O último dessa turma é o que faz o trabalho em lote: pega cada pacote de um mod importado,
decodifica, e grava no cache de preparados, registrando os hashes na biblioteca.

E ele tem uma regra de honestidade: cada pacote ou vira alvo preparado, ou é **reportado** como
falha. Não existe "seguiu em frente sem avisar". O relatório diz quantos passaram, quantos
falharam e por quê.

Isso importa porque o usuário precisa saber que o mod dele foi preparado **parcialmente**. Meia
instalação silenciosa é o começo de um bug de textura roxa.

### Onde a analogia quebra

"Tradutor" sugere julgamento, interpretação. Aqui não tem nenhum. O programa não entende o
conteúdo: ele aplica uma transformação bit a bit e confere o resultado contra um arquivo de
referência. Se a referência sumir, o programa não tem opinião — e é por isso que o critério byte a
byte é registrado como teste, não como intuição.

### Recapitulação

- Três perguntas separadas: nome, destino, transformação. Três arquivos, um erro isolado por vez.
- Chave fornecida pelo chamador: mudança de dado não vira release emergencial.
- Aceitação é igualdade byte a byte, porque "o jogo abriu" é um teste frouxo.

### Gancho para o próximo

Agora o programa olha para fora. Duas coisas externas: o catálogo da internet e a pasta do jogo no
seu disco. Duas lições diferentes — e uma delas é sobre o que **não** fazer com conteúdo de
terceiro.

---


## Capítulo 12 — `provider.rs` e `install_detect.rs`: olhar para fora

### A tela que não é um site

A tela de descoberta mostra mods com capa, título, autor, downloads. O reflexo é: "então a janela
abre o site dentro dela".

**Não abre.** E essa decisão define a arquitetura.

O programa consulta a **API** do provedor — a interface de dados, feita para programas — e desenha
o resultado com o próprio HTML e CSS. A janela nunca renderiza HTML de terceiro.

Por que a diferença importa tanto? Porque HTML de terceiro dentro da sua janela é código de
terceiro rodando com os privilégios da sua janela. E a sua janela fala com o motor. Que escreve na
pasta do jogo.

Ou seja: um script malicioso numa página de catálogo poderia, em tese, chamar comandos do
gerenciador. Você construiu um navegador com acesso ao disco e colocou a internet dentro dele.

Com a API, o pior caso é dado ruim: um título estranho, uma capa gigante. Dado não executa.

Essa é a razão pela qual existe o protocolo interno da janela, sem porta e sem servidor HTTP. Cada
porta aberta no computador é uma porta que alguém pode bater.

### Browse e busca são endpoints diferentes

Detalhe que parece irrelevante e não é: navegar o catálogo e pesquisar usam **endpoints
diferentes** da API. O programa monta as duas URLs em funções separadas, nomeadas.

Por quê se importar? Porque a primeira vez que você tenta "só adicionar um filtro na busca" e o
filtro funciona na navegação e não na pesquisa, você perde uma tarde. E porque produção de URL é
lógica testável: dá para verificar que a URL contém os parâmetros certos sem tocar na rede.

Isso é um hábito que vale roubar: **monte URL em função pura, chame a rede em outra função**. O
teste roda offline, rápido, sempre. A rede fica no lugar onde ela é inevitável.

### A guarda de segurança mais simples do projeto

As capas vêm de imagens hospedadas em um domínio específico. E o programa **recusa** buscar
qualquer URL que não comece com aquele domínio. Além disso, teto de tamanho por imagem.

Isso é uma allowlist de host. Duas linhas de código, e elas impedem que um campo manipulado no
catálogo faça o programa baixar de um servidor arbitrário — ou baixar dez gigabytes alegando ser
uma capa.

E tem um efeito colateral bom: a imagem é baixada pelo **motor**, guardada no cache local, e
servida para a página pelo protocolo interno. A página nunca pede imagem remota. Se a internet
cair, as capas já vistas continuam lá.

### NSFW desligado por padrão

O catálogo pode conter conteúdo adulto. A decisão de produto: um interruptor, **desligado** na
primeira execução, e a escolha é salva.

E a implementação ensina algo sobre confiar em fonte de dados: o programa não inspeciona imagem
para decidir se algo é adulto. Ele usa a marcação que o **uploader** fez na submissão.

Isso é um proxy, e proxy tem limite explícito: uploader que não marca, passa. O programa não tem
visão computacional e não vai ter. A documentação diz isso com essas palavras, porque prometer
filtro perfeito e entregar proxy é a receita para o usuário perder a confiança no dia em que o
filtro falhar.

Além disso: entrada oculta **não é renderizada**, então nem o pedido de capa é feito. Filtro que
só esconde visualmente ainda baixa a imagem — e ainda gasta dados de quem não queria aquilo.

### `install_detect.rs`: achar sem perguntar

O build antigo pedia para o usuário navegar até a pasta do jogo. O novo **procura**.

Procura onde? Onde um jogador de verdade teria: as bibliotecas do Steam declaradas nos arquivos de
configuração, e os caminhos usuais de instalação. Se não achar, aí sim pergunta.

Isso é decisão de experiência, e é das mais baratas de implementar com efeito grande. Pedir caminho
na primeira execução é o momento em que o usuário desiste. Ele não sabe o que é "Persistent".

E repare na disciplina: o módulo só lê e reporta o que existe. Quem chama decide se registra. Um
módulo que descobre e grava ao mesmo tempo é um módulo que você não consegue testar sem sujar o
disco.

### Onde a analogia quebra

"Olhar para fora" sugere que o programa é passivo. Não é: ele baixa, guarda, filtra e cacheia. A
ideia certa é outra — ele **não confia** no que vem de fora para decidir estrutura. O que vem de
fora é dado; a forma é sempre dele.

### Recapitulação

- API em vez de site: dado não executa; HTML de terceiro é código rodando com seus privilégios.
- Allowlist de host e teto de tamanho: duas linhas que fecham um buraco grande.
- NSFW é proxy da marcação do uploader, e o programa diz isso em vez de fingir perfeição.
- Detectar em vez de perguntar: o primeiro minuto decide se o usuário continua.

### Gancho para o próximo

Agora a parte que faz o projeto parecer maior do que é: **três portas para a mesma casa**. Linha
de comando, janela e um servidor para agentes de IA. E o truque é que não são três programas.

---


## Capítulo 13 — `ui_api.rs`, `ui_bridge.rs` e os binários: três portas, uma casa

### A regra

Existe **um** lugar onde as regras vivem. As três interfaces chamam esse lugar.

Se cada interface tivesse a sua versão de "posso aplicar?", uma delas permitiria aplicar com o
jogo aberto. Você não descobriria no teste; descobriria com um usuário.

Então: uma função de verdade, três jeitos de chamar.

### Camada um: funções tipadas

As funções tipadas recebem dados de verdade — texto, número, caminho — e devolvem estrutura de
dados. Não devolvem JSON. Não imprimem nada. Não abrem janela.

A vantagem é teste: você testa o comportamento sem simular interface.

E existe uma razão mais profunda: **JSON é formato, não contrato**. Se a sua regra de negócio mora
em JSON, você não tem tipos; você tem dicionários e esperança. A tipagem mora aqui; o JSON é a
borda.

### Camada dois: a ponte

A ponte recebe uma mensagem, com três campos: um identificador, o nome do comando, e os argumentos.
Devolve sempre a mesma forma: ou deu certo e vem o dado, ou deu errado e vem o motivo.

O identificador existe por um motivo simples: a janela pode ter várias requisições em voo. Sem
identificador, a resposta de uma poderia ser exibida na outra. Já viu programa em que você clica em
duas coisas e a informação aparece em lugar errado? É isso.

São trinta comandos nessa ponte, e a lista é a interface do programa. Se você quer saber o
que o programa faz, essa lista é a resposta completa — mais do que o menu, porque inclui coisas que
a janela chama nos bastidores.

Um detalhe de arquitetura que vale como lição: essa ponte **morava dentro do binário da janela** e
foi movida para a biblioteca. O motivo está escrito no comentário do arquivo, e é brutal de
honesto: dentro do binário, só era possível testar clicando.

Mover código testável para fora da casca é uma das refatorações com melhor retorno que existem. Não
muda comportamento, não muda tela, e transforma "abra o app e clique" em "rode os testes".

### Camada três: as portas

**Linha de comando.** Subcomandos com nomes iguais aos conceitos do motor: importar, preparar,
planejar, aplicar, restaurar, detectar, listar, atualizar. E uma opção de saída em JSON em todos
eles, o que permite outro programa falar com ela.

Duas regras de ouro que a CLI implementa e que eu quero que você note. A primeira: o jogo precisa
estar **fechado** para aplicar, e a checagem está na linha de comando também, não só na janela. A
segunda: sem comando, imprime a ajuda e sai com código de erro. Programa bem-comportado não fica
parado esperando entrada eternamente.

**A janela.** Um binário pequeno: cria a janela, serve os arquivos da interface, recebe mensagens
da página, chama a ponte, devolve. Toda decisão de comportamento está fora dele.

**O servidor MCP.** Aqui está a decisão mais interessante das três. É um servidor para **agentes de
IA** operarem o gerenciador. Fala JSON-RPC, uma mensagem por linha, e o canal padrão de saída
carrega **só** protocolo — todo diagnóstico vai para o canal de erro. Motivo: um `println` perdido
corrompe o fluxo e o agente recebe lixo.

E, o mais importante: existem vinte e seis ferramentas. Doze são de leitura. Quatorze escrevem. E
as de escrita vêm **desligadas** por padrão; só funcionam com uma flag explícita de permissão.

Isso é privilégio mínimo aplicado a agente. Um agente que só quer consultar não precisa poder
aplicar mods. Se ele alucinar, o dano é uma consulta estranha, não um jogo corrompido.

Repare na simetria: o agente **não** tem um caminho novo para o disco. Ele chama a mesma ponte que
a janela chama, com as mesmas trinta operações, sujeito às mesmas travas. Uma superfície nova
sem um motor novo.

### A frase que resume o projeto

Existe uma frase na documentação que eu quero que você leve: **a superfície que produz não é a
superfície que avalia**.

Quem escreve o código não dá o veredito sobre ele. No projeto, isso aparece como teste que roda
sozinho, script de verificação em máquina limpa, e sendo eu mesma obrigada a medir antes de
afirmar. Você pode adotar isso mesmo trabalhando sozinho: escreva a mudança, e depois **tente
refutá-la**, com um teste, com um número, com uma execução. Cérebro que acabou de escrever é
péssimo juiz do que escreveu.

### Onde a analogia quebra

"Três portas" sugere que qualquer uma pode ser fechada sem afetar as outras. Não pode: todas passam
pelo mesmo motor e pelo mesmo lock. Fechar a janela não fecha o motor; e se o motor mudar de
comportamento, as três portas mudam juntas. É acoplamento deliberado — e é o que impede divergência.

### Recapitulação

- Uma regra, três portas. Divergência entre interfaces é bug garantido.
- JSON é borda; tipo é contrato.
- MCP com escrita desligada por padrão: privilégio mínimo para agente.
- Quem produz não avalia.

### Gancho para o próximo

Falta a história que eu considero a mais útil do projeto inteiro — porque é sobre um bug que passou
por tudo: testes, CI, revisão. E foi encontrado olhando a tela.

---


## Capítulo 14 — A janela e o bug das capas vazias

### O que a janela é

Um binário pequeno que cria uma janela nativa e coloca dentro dela um motor de navegador — o
WebView2, que é o mesmo motor do Edge.

Por que navegador e não interface nativa? Porque a interface é HTML e CSS, que qualquer pessoa
consegue editar. Trocar a cor de um botão não exige recompilar nada. E o custo — um motor de
navegador embutido — já está pago no Windows.

Os arquivos da interface são **embutidos no binário**. O programa é um arquivo só; não existe pasta
que o usuário possa mover e quebrar. E existe uma flag para apontar para uma pasta em vez disso,
para quem está desenvolvendo front-end e quer salvar e ver na hora.

E os arquivos são servidos por um protocolo interno. Sem servidor HTTP. Sem porta. Sem token. A
página não tem como falar com nada além do programa.

### O bug

Na tela de descoberta, tudo aparecia: título, autor, botão. Menos a capa. Vazia.

O registro dizia que o pedido de capa tinha dado certo. O arquivo estava no cache. E a imagem não
aparecia.

Aqui é onde a maioria das pessoas faz a coisa errada: mexe em três lugares ao mesmo tempo e
descobre que "funcionou" sem saber por quê. Não foi o caminho. O caminho foi medir.

### A medição que eu errei

Vou contar o erro porque ele ensina mais que o acerto.

Para descobrir se o pedido de imagem chegava ao programa, eu adicionei um registro de diagnóstico.
O comando que fazia essa edição **falhou** — texto não encontrado no arquivo. Eu vi a mensagem,
segui em frente, compilei, rodei, e o diagnóstico mostrou zero pedidos.

Conclusão que eu tirei: "o pedido não chega". Conclusão correta: **o diagnóstico não existia**.
Zero pedidos era zero instrumentação. Um instrumento que não foi instalado devolve zero com a
mesma cara de um instrumento que mediu zero.

Essa é uma armadilha clássica de depuração, e ela tem uma defesa simples: **confirme que o
instrumento funciona antes de acreditar na medida**. Plante um caso que você sabe que deveria
aparecer. Se não aparecer, o problema é o instrumento, não o programa.

### A causa real

Desta vez medindo de verdade, a documentação do motor revelou o fato.

No Windows, o protocolo customizado não é registrado como protocolo. Existe um desvio: o motor
reescreve a **URL de navegação** de `umml://localhost/index.html` para
`http://umml.localhost/index.html`, e registra a interceptação para o padrão `http://umml.localhost`.

Só a navegação.

Então a página abre. O CSS carrega. O JavaScript carrega. Tudo funciona, porque essas referências
são **relativas** — o navegador resolve contra a origem da página, que é a origem reescrita, e o
pedido bate no padrão registrado.

Mas a capa estava escrita como URL absoluta, com o protocolo original. E esse protocolo, no
Windows, **não tem interceptação nenhuma**. O pedido não era recusado com erro. Ele simplesmente
não casava com nada, e nunca chegava ao programa.

A correção foi uma palavra: usar caminho relativo. `/thumbs/nome-do-arquivo`.

Depois: dezenove capas servidas, todas com sucesso, imagem na tela.

### O que esse bug ensina

Primeiro: **camada que funciona esconde camada que não funciona**. O fato de a página abrir me deu
confiança falsa de que o protocolo estava inteiro.

Segundo: **funciona em um lugar, quebra em outro, sem aviso**. O mesmo endereço funcionava na
navegação e falhava na imagem. Documentação de plataforma não é decoração; é a diferença entre
duas horas e dois dias.

Terceiro: **o critério de pronto não é o log dizendo que deu certo**. O log dizia sucesso. A tela
estava vazia. Quem manda é o resultado observável — e por isso a verificação foi um print da
janela, não uma linha de registro.

### E o bug que só a máquina limpa mostrou

Um capítulo à parte, e rápido: a versão anterior instalava numa Windows recém-instalada e depois
**não abria**. Erro de "biblioteca não encontrada".

A causa não estava no código do programa: o binário dependia de uma biblioteca do compilador da
Microsoft que não vem instalada em toda máquina Windows. Ele funcionava no computador onde foi
compilado e morria no computador do usuário.

A correção foi ligar o runtime do C de forma estática — o binário carrega dentro de si o que
precisa. Custa alguns megabytes e remove uma dependência invisível.

Lição: **"funciona na minha máquina" é uma frase com conteúdo técnico**, não desculpa. A variável é
a máquina. Só se resolve removendo a variável — testando numa máquina que não é a sua.

### Onde a analogia quebra

"Três portas, uma casa" e "protocolo interno" sugerem segurança por isolamento. A verdade é mais
chata: a segurança vem de não ter servidor de rede e de não renderizar HTML de terceiro. O
protocolo interno é conveniência e confinamento, não uma muralha. Quem quiser ler sua pasta ainda
lê; o que ele não consegue é ser *chamado* pela página.

### Recapitulação

- Interface é HTML embutido no binário, servida por protocolo interno, sem porta.
- No Windows o protocolo só existe na navegação: sub-recurso pede caminho relativo.
- Instrumento que falhou em instalar devolve zero igual a uma medida real.
- Máquina limpa não é luxo: é onde dependência invisível aparece.

### Gancho para o próximo

Se o log mentiu e o print falou a verdade, como o projeto se protege disso em escala? Cento e
cinquenta e oito respostas.

---


## Capítulo 15 — Como o projeto prova que funciona

### A contagem

Cento e vinte e nove testes dentro dos módulos. Vinte e nove em arquivos de integração, separados
por natureza: dezenove adversariais, seis adversariais profundos, quatro do servidor de agentes.

Total: cento e cinquenta e oito. Mais um que depende de rede e fica desligado por padrão, porque
teste que depende da internet é teste que falha no avião.

### Três camadas com propósitos diferentes

**Teste unitário** verifica uma função com entrada montada. Rápido, preciso, e cego para o sistema
inteiro.

**Teste adversarial** é o tipo mais interessante: ele não verifica se a função faz o que devia —
verifica se ela **se recusa** a fazer o que não devia. Caminho que escapa da pasta. Nome reservado
do Windows. Diário que aponta para fora do jogo. Bundle truncado. Esses dezenove testes são a
tradução em código do capítulo três.

**Teste de fixture** é o mais caro e o mais valioso. Uma fixture é um cenário de comportamento
congelado: um estado de disco montado de propósito, a operação, e o resultado esperado. Seis
delas, e cada uma é um desastre diferente.

E elas existem por um motivo específico de projeto: o build antigo é o oráculo. A fixture foi
gerada a partir do comportamento dele. O Rust passa quando **se comporta igual**, não quando o
código parece traduzido. Comparar comportamento em vez de código é o que permite reescrever sem
herdar bug e sem inventar semântica nova.

### Mutação de código: o teste dos testes

Aqui está a ideia mais elegante do capítulo.

Como você sabe que um teste protege algo? Uma resposta fraca: "ele passa". Passar prova pouco: um
teste pode passar por acidente, ou testar nada.

A resposta forte: **quebre o código de propósito e veja se o teste percebe**.

É isso que a ferramenta de mutação faz. Ela altera o código — troca um sinal, remove uma checagem —
e roda a suíte. Se o teste continua passando, aquele pedaço de código não estava sendo protegido.

O projeto roda isso em módulos críticos, e documenta os mutantes que são "equivalentes" — mudanças
que não alteram comportamento, cada uma com o motivo escrito. Documentar equivalência é honesto;
ignorar seria fingir cobertura.

### Máquina limpa: a verificação que mais doeu e mais ensinou

Existe um script que sobe uma Windows Sandbox — sistema recém-instalado, usuário novo, Defender
padrão — instala o pacote, e confere que a linha de comando responde e que a janela abre.

Foi esse script que descobriu o problema da biblioteca faltando. E ele é uma lição sobre
honestidade: a verificação só vale se o ambiente for diferente do seu.

### Vocabulário que evita mentira

O projeto usa palavras com sentido estrito, e vale copiar: **inventariado** é "eu vi que existe";
**inspecionado** é "eu li"; **hipótese** é "eu acho, e isso que me faria mudar de ideia";
**implementado** é "escrevi"; **compilado** é "o compilador aceitou"; **testado** é "as verificações
passaram"; **verificado** é "eu vi funcionando de verdade, medindo".

A frase "deve funcionar" não pertence a nenhuma dessas categorias. É a única que não pode aparecer
num relatório.

### Onde a analogia quebra

"Prova" sugere certeza matemática. Não é. Teste prova presença de comportamento em casos que
alguém imaginou. O que não foi imaginado não está coberto. Cento e cinquenta e oito testes e o
sandbox aumentam a confiança; não a transformam em garantia.

A postura correta é de quem procura o furo: "o que aqui ainda pode estar errado, e como eu
descubro antes do usuário?"

### Recapitulação

- Unitário, adversarial e fixture fazem três perguntas diferentes. Todos os três importam.
- Mutação testa os testes: quebrar de propósito e ver se alguém grita.
- Máquina limpa existe para eliminar a variável "minha máquina".
- Palavras com sentido estrito impedem relatório bonito e falso.

### Gancho para o próximo

Último capítulo. Você já sabe como o programa funciona e como ele se prova. Falta o mais prático:
**como você encosta a mão nele**.

---


## Capítulo 16 — Como você incrementa

### A receita de quatro passos

Uma capacidade nova é quase sempre quatro edições pequenas. O projeto documenta isso, e a
documentação está certa:

**Um.** Uma função tipada na camada de comandos. Recebe dados de verdade, devolve estrutura.
Comportamento mora aqui.

**Dois.** Um caso na ponte, com o nome do comando que a janela vai usar.

**Três.** Um verbo na linha de comando — e, se a operação escreve, uma ferramenta no servidor de
agentes marcada como escrita, para ela nascer desligada.

**Quatro.** Um teste que **falha sem a sua mudança**. Essa parte é a que separa mudança de
progresso. Teste escrito depois do código tende a testar o que o código faz, não o que deveria
fazer.

Se a operação pode perder trabalho do usuário, existe um quinto requisito, e ele não é negociável:
se ela falhar, o disco tem que estar no estado em que estava.

### O que não fazer

Não crie um caminho novo para o disco que fure a ponte. Não duplique uma checagem na interface
achando que está sendo mais seguro — duplicar é como as três portas divergem. Não relaxe um bloqueio
sem aceitar o diagnóstico ruim que vem junto. E não escreva o "limpar" como caso especial que pula
o protocolo de transação: o caminho de emergência não pode ser o menos testado.

### Três exercícios que ensinam de verdade

Não vou dar solução; isso seria roubar a parte que ensina.

**Fácil.** Adicione um comando de leitura: listar quantas capas estão no cache e quantos bytes elas
ocupam. Existe uma função de contagem no motor; falta expor na ponte, na linha de comando e na
ponte de agentes — e falta o teste. Você vai aprender o caminho completo das três portas com risco
zero.

**Médio.** Faça o filtro de categoria da tela de descoberta se lembrar da escolha entre sessões.
Você vai mexer em configuração, que é onde mora a maior parte do "deveria ser simples" e não é:
onde salvar, quando ler, o que fazer quando o arquivo estiver corrompido.

**Difícil.** Faça o programa recusar aplicar quando dois mods disputam o mesmo arquivo **e** houver
um terceiro mod não marcado ativo que também disputa. Isso exige ler a resolução inteira, não só o
perfil, e entender por que a união de claims com ativos existe. Se você fizer isso sem quebrar a
fixture de grupos de opções bloqueados, você entendeu o sistema.

### A ordem de leitura, se você voltar perdido

Sempre esta: índice, identidade, segurança, diário, recuperação, posse, baseline, aplicação,
claims, importação, decodificação, catálogo, superfícies. Perigo primeiro. O caminho bonito depois.

E uma regra pessoal que eu recomendo: antes de mexer num arquivo, responda em uma frase **o que
quebraria se ele não existisse**. Se você não consegue responder, você ainda não pode editar. Isso
não é burocracia — é a diferença entre mudar o programa e apostar com o programa.

### As três ideias que valem além deste projeto

Se você esquecer todo o resto, guarde três frases.

**Desfazer depende de posse, não de versão.** Verifique o que você escreveu, não o que o mundo
deveria ser.

**Recuse em vez de adivinhar.** Caminho suspeito, fingerprint ausente, conflito de arquivo: negar
custa uma mensagem; adivinhar custa os dados de alguém.

**A superfície que produz não é a que avalia.** Escreva, depois tente derrubar o que escreveu. Se
não conseguir derrubar, aí sim você tem algo.

### Recapitulação

- Quatro edições: função, ponte, porta, teste que falha sem a mudança.
- Se pode perder trabalho do usuário, falha tem que deixar o disco como estava.
- Antes de editar, diga o que quebraria sem aquilo.

### Fim

Você começou este curso com uma pergunta que ninguém faz: como desinstalar um mod quando o jogo já
reescreveu os arquivos por cima.

Agora você tem a resposta não como frase decorada, mas como mecanismo: uma identidade derivada, um
caminho que não escapa, um diário de três fases, uma captura que acontece uma vez, um lock que
morre sozinho, e um hash que decide o que é seu.

E você tem uma coisa que é mais valiosa que qualquer uma delas: o hábito de medir antes de
afirmar. Foi medindo que este projeto descobriu que o instalador instalava e o programa não abria,
que o log dizia sucesso com a tela vazia, e que o protocolo customizado só existe na navegação.

Boa sorte com o próximo incremento. E se ele quebrar alguma coisa, você já sabe o que fazer
primeiro: olhar o que o disco realmente tem, em vez do que você acha que ele deveria ter.


---
