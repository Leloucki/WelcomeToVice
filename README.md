# WelcomeToVice

Um fork do [VIctory](https://github.com/Marvisak/VIctory) para rodar um título
de Xbox Series no Windows, ajustado para **RTX 5070, Ryzen 7 7800X3D e 16 GB de
RAM**, com foco em **ray tracing ligado**.

![GPU](https://img.shields.io/badge/GPU-RTX%205070-444?style=flat-square)
![CPU](https://img.shields.io/badge/CPU-Ryzen%207%207800X3D-444?style=flat-square)
![RAM](https://img.shields.io/badge/RAM-16%20GB-444?style=flat-square)
![Licença](https://img.shields.io/badge/licen%C3%A7a-GPL--3.0-444?style=flat-square)

> **Sem arquivos do jogo.** Este repositório não tem nenhum arquivo, código ou
> asset do jogo. Você precisa da sua própria cópia, tirada do seu próprio
> console. Não distribuímos nem aprovamos a distribuição não autorizada de
> material protegido. O projeto não tem vínculo com a desenvolvedora nem com a
> distribuidora do jogo.

## Como funciona

```mermaid
flowchart LR
    A["Sua cópia do jogo"] --> B["WelcomeToVice<br/>traduz o código e os shaders"]
    B --> C["Direct3D 12<br/>ray tracing da placa"]
    C --> D["DLSS"]
    D --> E["Tela"]
```

## Desempenho

A mesma cena, parado, perfil Series S com DLSS (30/11/2026):

```mermaid
xychart-beta
    title "Quadros por segundo"
    x-axis ["RT emulado (antes)", "RT pela placa", "Sem RT", "Meta"]
    y-axis "FPS" 0 --> 60
    bar [24, 29, 31, 60]
```

| | Tempo de quadro | FPS |
|---|---|---|
| Sem ray tracing | 31,8 ms | cerca de 31 |
| Ray tracing pelos núcleos de RT da placa | 34,1 ms | cerca de 29 |
| Ray tracing emulado (como era antes) | cerca de 42 ms | cerca de 24 |

A meta é 60 FPS e ainda não chegamos lá. A geração de quadros do DLSS, que fica
desligada por padrão, é hoje o único jeito de ver perto disso na tela.

## O que este fork tem

- **DLSS** no lugar do upscaler do jogo, com geração de quadros opcional.
- **Ray tracing pelos núcleos de RT da placa**, mais rápido que o emulado.
- **Luz nova sem ray tracing**: luz rebatida e reflexos por voxels, perto da do
  ray tracing, por cerca de 0,4 ms da placa.
- **Ritmo dos quadros**: os quadros deixam de alternar entre longos e curtos.
- **Menu F1** dentro do jogo, com teclado, mouse e controle: DLSS, ray tracing,
  luz, distância de detalhe, texturas, efeitos, cores, overlay, perfis e
  teleporte.
- **Ajustes de memória** para 16 GB de RAM e 12 GB de VRAM.
- **Launcher com instalador**: instala o projeto, confere o PC, prepara shaders e
  pipelines, atualiza o projeto mantendo o que é seu e avisa quando sai um driver
  novo para a placa.

## O que ainda falta

- Com ray tracing: reflexos com falhas (no prólogo eles atravessam paredes),
  chão com aspecto "oleoso" e sombras granuladas.
- Com ray tracing a VRAM fica no limite e às vezes faltam texturas.
- Com 16 GB de RAM a cidade engasga ao andar.
- Sem ray tracing: debaixo da água fica preto e alguns vidros somem por um
  quadro.

## Como jogar

Você precisa do Windows 10 ou 11, de uma placa Direct3D 12 com shader model 6.6,
de uns 30 GB livres num disco rápido e da sua própria cópia do jogo. O resto o
launcher confere e prepara.

```mermaid
flowchart LR
    A["Instalador"] --> B["Escolher<br/>as pastas"]
    B --> C["Instalar<br/>o que falta"]
    C --> D["Preparar tudo"]
    D --> E["Primeira partida"]
    E --> F["Jogar"]
```

### 1. Instale

1. Baixe o `WelcomeToVice-Instalador.exe` em
   [Releases](https://github.com/oliedevofc/WelcomeToVice/releases/latest).
2. Abra o arquivo normalmente, não como administrador.
3. Confira a pasta (a padrão é `C:\WelcomeToVice`) e clique em **Instalar**.

O instalador baixa deste repositório só o código do projeto, na versão da
Release, e não baixa nada do jogo. Ele põe o launcher junto, cria atalhos na
Área de Trabalho e no Menu Iniciar e coloca o WelcomeToVice em **Configurações >
Aplicativos**, de onde você pode desinstalar. Quando termina, o launcher reabre
sozinho, já na pasta instalada.

O `.exe` não é assinado, e o Windows pode avisar. A soma SHA-256 dele está nas
notas de cada Release, e o launcher confere essa soma quando se atualiza.

Também dá para instalar de outros jeitos:

- **Code > Download ZIP**: extraia, abra o instalador e clique em **Já tenho a
  pasta**.
- **`git clone`**: a pasta passa a se atualizar pelo `git pull`, e não pelo
  launcher.
- **`WelcomeToVice.cmd`**: compila o launcher a partir do código e o abre.
  Precisa do Rust.

### 2. Escolha as pastas

Na página **Pastas**:

| Pasta | O que escolher |
|---|---|
| Projeto | A pasta onde você instalou. O launcher já vem apontando para ela |
| Jogo | A sua cópia, tirada do seu console. Se houver mais de um executável, escolha o do jogo no botão ao lado |
| Cache | Shaders e pipelines. Disco rápido, 30 GB ou mais |
| Saves | Saves, configurações do jogo e o `crashes.log` |
| Streamline | Para o DLSS. A página **Instalar** preenche sozinha |
| Ajustes e Mudanças | Pode deixar como estão |

As pastas Jogo, Cache e Saves têm de ficar **fora** da pasta do projeto.

### 3. Instale o que falta

Na página **Instalar**, procure o que aparece como "falta" ou "não instalado" e
clique em **Instalar**:

| Item | De onde vem |
|---|---|
| Rust | winget (Rustlang.Rustup) |
| Ferramentas MSVC | winget (Visual Studio Build Tools, alguns GB) |
| DLSS | O SDK Streamline 2.14.16, do GitHub da própria NVIDIA (263 MB). O launcher confere o arquivo antes de usar. Só para placas NVIDIA |
| Driver da placa | Placas NVIDIA: o launcher consulta o site da NVIDIA e avisa se há um driver mais novo para a sua placa. Outras placas: abre o site do fabricante |
| Arquivo de paginação | Abre a tela do Windows. Somado à RAM, o bom é 56 GB ou mais |

Nada é instalado sem você confirmar. O DLSS é da NVIDIA e vem com a licença
própria dele. Para consultar o driver, o launcher só envia à NVIDIA os números
que identificam a sua placa na lista do próprio site dela.

### 4. Prepare tudo

Na página **Jogar**, clique em **Preparar tudo**. O launcher faz, nesta ordem:

| Etapa | O que faz | Quanto leva |
|---|---|---|
| Verificar o PC | Confere o passo 3 e o Visual C++ do Windows, e oferece instalar ou reparar o que faltou | Segundos |
| Compilar | Gera o programa a partir do código | Alguns minutos na primeira vez |
| Shaders | Traduz os shaders da sua cópia | Uns 10 minutos |
| Pipelines | Só a partir da segunda vez, depois de você jogar | Varia |

No fim, ele pergunta se pode abrir o jogo. Dá para **Parar** quando quiser, e o que
está acontecendo aparece na página **Registro**.

### 5. Faça a primeira partida

Responda **Sim**, ou clique em **Jogar** quando quiser. A primeira partida é lenta:
tela preta e 1 a 2 FPS por um tempo são normais, porque o programa está anotando as
pipelines. Jogue alguns minutos e feche o jogo.

Quando você fecha o jogo, o launcher prepara sozinho as pipelines daquela partida,
e é isso que evita engasgos na próxima. Esse passo se liga e desliga em
**Preparar > Depois de jogar**, que vem ligado.

### 6. Mantenha em dia

A página **Início** mostra o que há de novo:

| Cartão | O que mostra |
|---|---|
| Novidades | A última versão publicada e as notas dela, com a etiqueta "instalada" quando é a desta pasta. Quando há uma nova, aparece o botão **Atualizar para…**; **Todas** abre a página de Releases |
| Este PC: Driver da placa | O seu driver e o mais novo da NVIDIA para a sua placa. O botão abre a página dele |
| Este PC: Ferramentas | As versões do Rust e das Build Tools. **Atualizar** usa o rustup e o winget |
| Este PC: DLSS | A versão do Streamline e do DLSS, ou **Instalar** se faltar |

O histórico do que foi instalado e atualizado neste PC ("Feito aqui") fica no
cartão Novidades e no alto da página **Registro**.

Quando você clica em **Atualizar para…**, o launcher:

- troca só os arquivos do projeto que mudaram e tira os que saíram da versão;
- não mexe no que é seu: o `victory.toml`, as suas mudanças de ajustes, o
  programa compilado, o cache, os saves e o jogo;
- guarda antes uma cópia do que trocou em
  `%LOCALAPPDATA%\WelcomeToVice\atualizacoes`;
- troca o próprio launcher, depois de conferir a soma SHA-256 dele, reabre sozinho
  e compila a versão nova.

### 7. Jogue e ajuste

Daí em diante é só abrir o launcher e clicar em **Jogar**.

- **Ajustes rápidos** (ray tracing, DLSS, geração de quadros, distância de
  detalhe, texturas) ficam na própria página **Jogar**.
- **Todos os ajustes** ficam na página **Ajustes**: passe o mouse para ver o que
  cada um faz, troque nas setas e use o botão direito para voltar ao padrão. Valem
  na próxima vez que abrir o jogo.
- **Dentro do jogo**, a tecla **F1** abre o menu.

| Quando | O que fazer |
|---|---|
| Atualizou o driver da placa | **Preparar > Pipelines usadas** |
| Tela preta com o DLSS ligado | **Preparar > Verificar o PC**. Se o Visual C++ do Windows estiver quebrado (uma DLL de 32 bits no lugar da de 64), o launcher diz qual é e oferece o reparo pelo instalador da Microsoft. Ele confere isso também antes de abrir o jogo |
| Passou por lugares novos e engasgou | Nada, se **Depois de jogar** estiver ligado. Se não estiver, **Preparar > Pipelines usadas** |
| Atualizou o projeto | O launcher já compila sozinho. Se algo aparecer "a preparar", **Preparar > Tudo, na ordem** |
| "Shaders" voltou a aparecer "a preparar" | **Preparar > Preparar os shaders** |
| O jogo fechou sozinho | Veja o `crashes.log` na pasta dos saves e o botão **Pasta dos logs**, na página Registro |

O launcher é novo. Se algo falhar, abra uma
[issue](https://github.com/oliedevofc/WelcomeToVice/issues) com o texto da página
Registro, sem arquivos do jogo.

### Como desinstalar

Vá em **Configurações > Aplicativos > WelcomeToVice > Desinstalar**. Saem os
arquivos que o instalador pôs, o programa compilado, o launcher, os atalhos e a
entrada no Windows. Fica o que é seu: o `victory.toml`, a sua cópia do jogo, o
cache, os saves e a pasta `%LOCALAPPDATA%\WelcomeToVice`, que guarda o registro e
as cópias das atualizações.

<details>
<summary>Sem o launcher, pelo terminal</summary>

Precisa do Rust e das ferramentas de compilação MSVC.

```powershell
git clone https://github.com/oliedevofc/WelcomeToVice
cd WelcomeToVice
copy victory.example.toml victory.toml      # depois ajuste os caminhos
cargo build --locked --profile diag -p victory --features diagnostics
scripts\play.ps1 -Exe <caminho do executável da sua cópia>
```

Para o DLSS, baixe o SDK do NVIDIA Streamline e aponte `VICTORY_STREAMLINE_DIR`
para a pasta `bin\x64` dele.

</details>

Os detalhes técnicos ficam em [docs/](docs/): comandos e chaves em
[README-fxceless.md](docs/README-fxceless.md), medições em
[findings.md](docs/findings.md) e o ray tracing em
[fork-ray-tracing.md](docs/fork-ray-tracing.md).

## Créditos

Este projeto é trabalho de outras pessoas com o nosso por cima. O histórico da
base está mantido, e quando uma ideia de outro fork virou código aqui, o
comentário no código cita o repositório e o commit de origem.

**Base**

| Projeto | Papel |
|---|---|
| [Marvisak/VIctory](https://github.com/Marvisak/VIctory) | O projeto original |
| [avatarmanz/VIctory-7900XTX](https://github.com/avatarmanz/VIctory-7900XTX) | O fork de onde este partiu |
| [fxceless/victory-fork](https://github.com/fxceless/victory-fork) | O fork de onde a base partiu |

**Forks consultados e estudados**

| Fork | O que aprendemos com ele |
|---|---|
| [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | Memória em 16 GB e a thread de envio |
| [ProjectLeonida/mandy](https://github.com/ProjectLeonida/mandy) (Leonida) | Luz ambiente e ajustes de CPU |
| [DoubleGhosty/cool_fox](https://github.com/DoubleGhosty/cool_fox) | Memória da placa, áudio e consertos de textura |
| [DexNom/VIctory](https://github.com/DexNom/VIctory) | Ray tracing e a ideia de trocar o upscaler, que aqui virou o DLSS |
| [KyleS98/VIctory-Neo](https://github.com/KyleS98/VIctory-Neo) | Medidas da luz ambiente |
| [TaynanGT/Vice-Tay](https://github.com/TaynanGT/Vice-Tay) e [Fayberr/Victory-United](https://github.com/Fayberr/Victory-United) | Profundidade e threads ajudantes |
| [readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound) | Medidas na mesma CPU que a nossa |
| [borntofrag34/VIctory-7900XTX](https://github.com/borntofrag34/VIctory-7900XTX) | Diário de centenas de rodadas na mesma base |

Também lidos, pelas medidas em outros PCs:
[VIctory-lap](https://github.com/ReZOnGithub/VIctory-lap),
[VIctory-Fast](https://github.com/maren-halv/VIctory-Fast),
[victory-but-faster](https://github.com/theinkbit/victory-but-faster),
[VIctory-LITE](https://github.com/vix0e0e/VIctory-LITE),
[VIctory-Lite](https://github.com/didgori-1121/VIctory-Lite) e
[RAZDA4A-XEN](https://github.com/crossducking/RAZDA4A-XEN).

<details>
<summary>Créditos herdados da base</summary>

- [Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD):
  a ideia da luz ambiente, os trabalhadores de pipeline e o trabalho de
  romainhedouin.
- [FQY55kai/ZJOU-VICTORY](https://github.com/FQY55kai/ZJOU-VICTORY).
- [myokex/victory-amd](https://github.com/myokex/victory-amd): a guarda sobre
  todas as vistas de uma página (com Spexivus, joroyt e tightfall) e as leituras
  de Joshua Odom na memória do título.
- Geckomacabre e cxy0072019-sketch: a leitura de volta das texturas.
- [XCL](https://github.com/ivall/xcl) (GPL-2.0-only): lido para ver como o mesmo
  título se comporta em outra camada; não há código dele aqui.

</details>

Feito com [Claude Code](https://claude.com/claude-code). O DLSS e o Streamline
são da NVIDIA e o SDK não está neste repositório.

## Licença

GPL-3.0-or-later, como o VIctory. Veja [LICENSE](LICENSE); o único arquivo que
não é coberto está indicado em [docs/asset-policy.md](docs/asset-policy.md).
