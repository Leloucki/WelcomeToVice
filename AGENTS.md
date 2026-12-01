# AGENTS.md: guia para trabalhar neste projeto com IA

Para assistentes de IA (Claude Code, Codex, Cursor e parecidos) e para quem os
usa. Leia inteiro antes de mudar qualquer coisa.

**Como usar.** Algumas ferramentas leem este arquivo sozinhas (Codex e Cursor,
por exemplo). Em qualquer outra, comece a conversa pedindo: *"leia o AGENTS.md
e siga o que ele diz"*.

## O projeto

WelcomeToVice é um fork do [VIctory](https://github.com/Marvisak/VIctory): uma
camada de compatibilidade que roda um título de Xbox Series no Windows, a partir
de arquivos que a própria pessoa fornece. O código x86-64 do título roda sem
mudança dentro do nosso processo; o projeto fornece o que fica por baixo: as
APIs do console, o Direct3D 12 e a tradução dos shaders.

Este fork mira um PC (RTX 5070, Ryzen 7 7800X3D, 16 GB de RAM) com ray tracing
ligado. É Rust, só Windows, licença GPL-3.0-or-later.

Antes de mexer, leia também: [README.md](README.md) (estado atual e créditos),
[docs/architecture.md](docs/architecture.md),
[docs/asset-policy.md](docs/asset-policy.md),
[docs/findings.md](docs/findings.md) e
[docs/fork-ray-tracing.md](docs/fork-ray-tracing.md).

## Regra nº 1: nada do jogo entra no repositório

Vale para arquivo, texto dentro do código, comentário, teste, documento,
mensagem de commit, issue e pull request.

**Não entra:**

- assets: modelos, texturas, shaders, áudio, vídeo, textos, pacotes;
- o executável ou qualquer parte dele: dados, strings, tabelas, código;
- o que deriva disso: asset convertido, código decompilado ou desmontado,
  despejo de shader, tabela extraída, captura de tela.

**Pode entrar:** código nosso que entende os formatos; a identidade de um build
(hash do executável); offsets de funções, com nomes que nós escolhemos;
assinaturas de bytes que localizam funções; constantes pequenas de
interoperabilidade; dados de teste sintéticos, gerados pelo nosso código.

**Para a IA, na prática:**

- Não baixe, não procure e não indique onde conseguir arquivos do jogo. Cada
  pessoa usa a própria cópia, tirada do próprio console. Se ela não tiver, o
  trabalho para aí.
- O que sai do jogo durante o trabalho (despejos, capturas, cache, logs com
  conteúdo do título) fica **fora** do repositório, nas pastas de `victory.toml`.
- Não cole saída de desmontador ou decompilador em lugar nenhum do repositório.
  Descreva o que achou com as suas palavras.
- Imagem não passa na conferência (só texto). Gráfico em documento é Mermaid.
- Antes de qualquer commit: `cargo xtask policy`. É uma lista de permissão: só
  `rs, toml, md, txt, lock, yml, yaml, json, hlsl, hlsli, ps1, cmd, sh`, até
  640 KiB, sem dado binário e sem sequência longa de hex ou base64.
- Existe uma única exceção (`bcpack-tables.bin`, explicada em
  `docs/asset-policy.md`). Não acrescente outra.
- Se algo escapar, um commit por cima não resolve: o histórico tem de ser
  reescrito. Avise a pessoa na hora.

## Onde fica cada coisa

| Onde | O que é |
|---|---|
| `crates/victory-core` | configuração, guarda da regra nº 1, log |
| `crates/victory-pe` | leitura de executáveis (PE32+) |
| `crates/victory-loader` | prepara, mapeia e inicia o executável do título |
| `crates/victory-hle` | as APIs do console, implementadas por nós |
| `crates/victory-gpu` | Direct3D 12 do console para o Direct3D 12 do PC |
| `crates/victory-shader` | tradutor dos shaders do console |
| `crates/victory-formats` | texturas, BCPack, codecs de áudio |
| `crates/victory-pipeline` | conversores e cache |
| `crates/victory-game` | o que é específico do título |
| `apps/victory` | a linha de comando (`victory run`, `translate`, `warm`, ...) |
| `launcher` | o launcher com janela (fora do workspace) |
| `xtask` | conferência da regra nº 1 e ganchos do git |

O que este fork acrescentou e onde mais se mexe, tudo em `crates/victory-gpu/src`:

- `rt.rs` e `rt/check.rs`: ray tracing pelos núcleos de RT da placa
  (`VICTORY_RT_CORES=1` junto com `VICTORY_BVH_BUILDER=1`) e o verificador dele
  (`VICTORY_RT_CORES_CHECK`).
- `ambient.rs`: luz ambiente para quando o ray tracing está desligado
  (`VICTORY_AMBIENT`).
- `streamline.rs`: DLSS e geração de quadros (`VICTORY_STREAMLINE`,
  `VICTORY_DLSS`, `VICTORY_FRAMEGEN`).
- `host/menu.rs`, `host/menu_ui.rs`, `host/travel.rs`: o menu F1 e o teleporte.
- `vram.rs`, `texram.rs`: memória da placa e das texturas.
- `switch.rs`, `ab.rs`: leitura das chaves e comparação A/B dentro de uma rodada.

## Compilar, testar e rodar

É preciso Windows 10/11 x64, processador com AVX2, placa Direct3D 12 com shader
model 6.6 e mesh shaders, Rust pelo rustup (a versão está fixada em
`rust-toolchain.toml`) e as ferramentas de compilação MSVC.

```powershell
cargo xtask install-hooks                 # uma vez: confere a regra nº 1 a cada commit
copy victory.example.toml victory.toml    # depois aponte para a SUA cópia, fora do repositório
cargo run -p victory -- config            # confere os caminhos
cargo build --locked --profile diag -p victory --features diagnostics
scripts\play.ps1 -Exe <caminho do executável da sua cópia>
```

Antes de entregar uma mudança, o mesmo que o CI roda
(`.github/workflows/ci.yml`):

```powershell
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --all-features --locked -- --test-threads=1
```

- Os testes não precisam de arquivo do jogo. Os que precisam de arquivo real
  leem o caminho de uma variável de ambiente e são pulados sem ela.
- Peça os caminhos à pessoa. Eles vão em `victory.toml`, que o git ignora, e
  têm de ficar fora do repositório: as ferramentas recusam o contrário.
- **Com o jogo aberto, não compile, não rode os testes e não varra a pasta de
  cache.** Em 16 GB de RAM isso engasga ou derruba o jogo e estraga a medida.
  Um processo pesado de cada vez.

## Do zero até o jogo rodando

O caminho inteiro, na ordem em que foi feito no PC deste fork. Faça um passo de
cada vez, mostre a saída à pessoa e só siga quando o passo anterior deu certo.
Nada aqui baixa arquivo do jogo: a pessoa aponta para a cópia dela.

**Atalho.** O `WelcomeToVice.cmd` gera e abre o launcher (pasta `launcher/`, um
projeto Rust à parte), que faz estes passos por uma janela. Uma IA sem janela
segue os passos abaixo.

**As chaves têm de ser as mesmas nos três comandos.** O cache de shaders depende
de algumas (`VICTORY_LDS_REGIONS`, `VICTORY_RT_CORES` e outras): preparar com
umas e jogar com outras é preparar à toa. O conjunto com que o fork é jogado
está em `scripts/ajustes.cmd`, e o launcher já usa o mesmo em tudo. Na mão, numa
janela do `cmd`: `call scripts\ajustes.cmd` e, na mesma janela, os comandos
`victory shaders`, `victory warm` e `victory run`. (O `scripts\play.ps1` usa um
conjunto menor, o da base.)

**1. Preparar o Windows.** Instale o Rust pelo rustup
(`winget install --id Rustlang.Rustup -e`) e as ferramentas de compilação MSVC
(Visual Studio ou Build Tools, com "Desenvolvimento para desktop com C++"). Com
16 GB de RAM, aumente o arquivo de paginação do Windows (aqui: 49 a 64 GB); sem
isso o jogo cai com o erro 1455 em `crashes.log`. Driver de vídeo atualizado.

**2. Baixar e configurar.**

```powershell
git clone https://github.com/oliedevofc/WelcomeToVice
cd WelcomeToVice
copy victory.example.toml victory.toml
```

Em `victory.toml`, `game_dir` é a pasta da cópia da pessoa; `cache_dir` e
`data_dir` são pastas vazias num disco com espaço. As três **fora** do
repositório. Confira com `cargo run -p victory -- config`: nenhuma linha pode
dizer "does not exist" nem "POLICY VIOLATION".

**3. Gerar o executável.**

```powershell
cargo build --locked --profile diag -p victory --features diagnostics
```

Sai em `target\diag\victory.exe`. A primeira vez baixa as dependências e leva
alguns minutos. É este o build que se usa e se mede; não mude de pasta nem de
nome.

**4. Traduzir os shaders** (uma vez, e de novo quando `TRANSLATOR_VERSION`
mudar; cerca de 10 minutos aqui):

```powershell
target\diag\victory.exe shaders
```

Sem argumento ele lê `game_dir`. Traduz todos os shaders do título para o
cache, só no processador. `--list <arquivo>` anota os que não traduziram; o
arquivo fica fora do repositório.

**5. Primeira rodada, anotando as pipelines.**

```powershell
scripts\play.ps1 -Exe <caminho do executável da cópia> -More @{VICTORY_PIPELINE_BOOK='1'}
```

Rode numa janela normal, não como administrador. Essa primeira rodada é ruim de
propósito: tela preta por um tempo e 1 a 2 FPS, porque o driver compila cada
pipeline na hora em que o jogo pede. A pessoa joga alguns minutos, passa pelos
lugares que quer e fecha. `VICTORY_PIPELINE_BOOK=1` guarda no cache a lista do
que o título criou.

**6. Compilar as pipelines de antemão** (com o jogo fechado):

```powershell
target\diag\victory.exe warm --used
```

`--used` faz só as que as rodadas anteriores desenharam (aqui: 2.169 em 4
minutos). `--near` acrescenta outros estados dos mesmos shaders. Sem opção ele
faz todas as que o título já criou (aqui: mais de 88 mil, horas). Pode
interromper: continua de onde parou. `--again` refaz as já feitas.

**7. Jogar.** O mesmo comando do passo 5; a chave pode ficar. Depois de cada
sessão em lugar novo, rode o passo 6 de novo: é assim que os engasgos de
compilação somem. Aqui o prólogo foi de 1,8 para 18 FPS só com os passos 4 a 6.

**Quando refazer:** atualizou o driver de vídeo, refaça o passo 6 com `--again`
(o cache do driver é perdido). Atualizou o código, refaça o 3; se o tradutor
mudou, o 4 e o 6 também.

**DLSS** (opcional): o SDK do NVIDIA Streamline não vem aqui; a pessoa baixa da
NVIDIA e aponta `VICTORY_STREAMLINE_DIR` para a pasta `bin\x64` dele.

## Chaves `VICTORY_*`

Quase todo comportamento deste fork liga e desliga por variável de ambiente.

- Mudança nova nasce atrás de uma chave, **desligada**, e só vira padrão depois
  de medida.
- A chave é lida pelo nome inteiro, escrito como texto no código
  (`crate::switch::on("VICTORY_<nome>")`, `toggled!("VICTORY_<nome>")` ou
  `std::env::var`). O comentário naquele ponto diz o que ela faz e o que foi
  medido.
- Um teste (`xtask/src/switches.rs`) reprova qualquer `.md` que cite uma chave
  que o código não lê. Então: não documente chave que não existe, não invente
  nome de exemplo com esse prefixo e, ao apagar uma chave, apague-a dos
  documentos. Vale para este arquivo.
- `scripts/ajustes.cmd` guarda o conjunto com que o fork é jogado. Mudar ali é
  mudar o padrão de todo mundo: só com medida. A linha `rem` acima de cada chave
  é o que o launcher mostra dela.
- Mudou o que o tradutor de shaders produz? Aumente `TRANSLATOR_VERSION` em
  `crates/victory-shader/src/lib.rs`, senão o cache serve o shader antigo.

## Medir antes de concluir

1. **Ganho só existe com A/B.** Mesma cena, mesmo save, rodadas alternadas
   (A, B, A, B) e a mediana do trecho estável. Entre rodadas separadas, menos
   de uns 5 % é ruído. Para efeito pequeno (perto de 1 ms), use o A/B dentro da
   mesma rodada: `VICTORY_AB=<segundos>,<chave>` em build de diagnóstico.
2. **Confira qual executável rodou** antes de tirar conclusão, e compare builds
   sempre no mesmo caminho (`target\diag\victory.exe`). No nosso PC, o mesmo
   executável com outro nome ou em outra pasta ficou 5 ms mais lento por causa
   do driver.
3. **Mais rápido com imagem errada não é ganho.** Olhe dentro do jogo, no mesmo
   lugar, antes e depois (`VICTORY_CAPTURE` salva os quadros, fora do
   repositório).
4. **Defeito de imagem ou queda da placa: ligue os verificadores antes de
   teorizar** (`VICTORY_D3D12_DEBUG=1`, `VICTORY_D3D12_GBV=1`,
   `VICTORY_RT_CORES_CHECK`). As quedas ficam em `crashes.log`, na pasta de
   dados.
5. **Anote também o que não deu certo**, com o número. `docs/findings.md` tem
   uma lista assim e ela poupa trabalho repetido.
6. **Diga o que conferiu e o que não conferiu.** "Compila" não é "funciona no
   jogo".

## PC não é console

No console, processador e placa dividem a mesma memória. No PC são duas (RAM e
VRAM), e tudo que um lado escreve e o outro lê precisa ser notado e copiado: é
daí que vem quase todo o custo (`docs/findings.md`). Por isso "o jogo já faz
isso no console" não resolve nada aqui. Pense nos dois orçamentos separados
(a meta é 16 GB de RAM e 12 GB de VRAM) e marque com `shortcut:` no código o
que for aproximação do que o console faz.

## Ideias de outros forks

- Quando uma ideia de outro repositório virar código aqui, o comentário no
  código cita o repositório e o commit, e o crédito entra no README. Nunca
  apague crédito.
- Confira a licença antes de trazer código. Este projeto é GPL-3.0-or-later; de
  projeto com licença incompatível (o XCL é GPL-2.0-only) só se lê e se
  reescreve, não se copia.
- O ganho medido em outro PC pode não existir aqui. Meça de novo.

## Estilo

- Código, comentários e mensagens de commit em inglês, como a base. O README é
  em português.
- Todo bloco `unsafe` leva um comentário `// SAFETY:`.
- Commits pequenos. A mensagem diz o que mudou e o que foi medido, e em que PC.
- Não reformate nem reorganize arquivo que você não precisou mudar.

## Não faça

- Não suba `victory.toml`, caminhos do seu PC, nome de usuário ou token.
- Não apague chave ou diagnóstico "porque não está em uso".
- Não esconda erro (silenciar validação, engolir falha) para a tela parecer
  certa.
- Não diga "corrigido" sem ter visto no jogo.
- Não reescreva histórico nem force push sem o dono do repositório pedir.

## Onde ajudar

A lista do que falta está no [README](README.md), em "O que ainda falta".
