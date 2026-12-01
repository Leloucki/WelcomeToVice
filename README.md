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

> [!IMPORTANT]
> **Vai usar IA neste projeto?** Toda IA que for trabalhar aqui (Claude Code,
> Codex, Cursor e parecidas) **tem de ler o [AGENTS.md](AGENTS.md) inteiro antes
> de mudar qualquer coisa** e seguir o que ele diz. Se a sua ferramenta não lê
> esse arquivo sozinha, comece a conversa pedindo: *"leia o AGENTS.md e siga o
> que ele diz"*.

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
- **Luz ambiente** para quando o ray tracing está desligado.
- **Menu F1** dentro do jogo: DLSS, ray tracing, distância de detalhe, texturas
  e teleporte.
- **Ajustes de memória** para 16 GB de RAM e 12 GB de VRAM.

## O que ainda falta

- Com ray tracing: reflexos com falhas (no prólogo eles atravessam paredes),
  chão com aspecto "oleoso" e sombras granuladas.
- Com ray tracing a VRAM fica no limite e às vezes faltam texturas.
- Com 16 GB de RAM a cidade engasga ao andar.

## Como rodar

Windows 10/11, placa Direct3D 12 com shader model 6.6, Rust, as ferramentas de
compilação MSVC e a sua própria cópia do jogo.

O jeito fácil: baixe o projeto e abra o **`WelcomeToVice.cmd`**. Na primeira vez
ele gera o launcher (`WelcomeToVice.exe`). Escolha as pastas e use **Preparar
tudo**: ele confere o PC, compila o programa, prepara os shaders e as pipelines e
abre o jogo. Os ajustes também mudam por lá.

Na mão:

```powershell
git clone https://github.com/oliedevofc/WelcomeToVice
cd WelcomeToVice
copy victory.example.toml victory.toml      # depois ajuste os caminhos
cargo build --locked --profile diag -p victory --features diagnostics
scripts\play.ps1 -Exe <caminho do executável da sua cópia>
```

Para o DLSS é preciso o SDK do NVIDIA Streamline, que não vem aqui: aponte
`VICTORY_STREAMLINE_DIR` para a pasta `bin\x64` dele.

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
