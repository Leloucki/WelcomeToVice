@echo off
rem The settings this fork is played with on its own PC (RTX 5070, Ryzen 7 7800X3D, 16 GB), read by the launcher.
rem By hand: call scripts\ajustes.cmd, then victory shaders, warm or run from the same window.
rem A line above a "set" is: rem <name> ~ <choices, with ;> ~ <what it does>. "rem == <group> ==" begins a group.
rem No paths here: those are victory.toml's and the launcher's.

rem == Imagem ==
rem Ray tracing ~ 0;1 ~ Luz e reflexos por raios do próprio jogo. Mais bonito e mais pesado.
set VICTORY_BVH_BUILDER=0
rem RT pelos núcleos da placa ~ 0;1 ~ Só age com o ray tracing ligado. Muito mais rápido que o emulado.
set VICTORY_RT_CORES=1
rem DLSS ~ 0;1 ~ O DLSS no lugar do upscaler do jogo. Precisa do SDK do Streamline (Pastas).
set VICTORY_DLSS=1
rem Streamline ~ 0;1 ~ Carrega o SDK da NVIDIA. O DLSS e a geração de quadros dependem dele.
set VICTORY_STREAMLINE=1
rem Modelo do DLSS ~ ;J;K;L;M ~ Vazio: o padrão do driver.
set VICTORY_DLSS_PRESET=
rem DLSS sem cópias ~ 0;1 ~ O DLSS lê direto das imagens do jogo: 528 MB a menos na placa.
set VICTORY_DLSS_NO_COPIES=1
rem Geração de quadros ~ 0;1 ~ Quadros do DLSS entre os do jogo. Ligada custa cerca de 0,9 ms por quadro.
set VICTORY_FRAMEGEN=0
rem Quadros gerados ~ 1;2;3 ~ Quantos entre dois do jogo.
set VICTORY_FRAMEGEN_X=1
rem Distância de detalhe ~ lod_mult=0.4;lod_mult=0.6;lod_mult=0.8;lod_mult=1.0 ~ 0.4 dá 5 a 7 ms a menos andando; 1.0 é o do jogo.
set VICTORY_TC_SET=lod_mult=0.4
rem Texturas ~ ;1,1024;2,1024 ~ Vazio: inteiras. 1,1024 e 2,1024: um ou dois níveis a menos nas grandes.
set VICTORY_TEXTURE_DROP=
rem Luz nova ~ 0;1 ~ Luz rebatida e reflexos sem ray tracing (0,4 ms de placa). Com ela a luz ambiente de baixo não age.
set VICTORY_VOXEL_LIGHT=1
rem Luz ambiente ~ 0;0.4;0.6;0.8;1 ~ A luz antiga, para quando o ray tracing e a luz nova estão desligados.
set VICTORY_AMBIENT=0.8
rem RT vazio pulado ~ 0;1 ~ Sem ray tracing, os programas vazios dele não rodam: 0,3 ms a menos.
set VICTORY_RT_RESOLVE_SKIP=1
rem Nuvens inteiras ~ 0;1 ~ Os blocos que faltavam nas nuvens. Mudar refaz os shaders.
set VICTORY_LDS_LOOPS=1
rem Debaixo da água ~ ;CS_TransmissionVolumetricsSubmerged ~ A luz de debaixo da água, que a placa recusava, traduzida de outro jeito: o fundo deixa de ficar preto (ainda pode piscar preto). Vazio: como era. Mudar refaz os shaders.
set VICTORY_WAVE_WIDE_FOR=CS_TransmissionVolumetricsSubmerged
rem Passos pulados ~ none;1f69e52b2cb228b9,0908c3a85098c08c ~ O padrão pula as nuvens volumétricas (céu limpo). none: não pula nada.
set VICTORY_SKIP_PIPELINES=1f69e52b2cb228b9,0908c3a85098c08c
rem Textura que espera ~ 0;1 ~ Cinza, e não preta, enquanto não há memória para ela.
set VICTORY_HELD_NEUTRAL=1
rem Planos do vídeo ~ 0;1 ~ Sem isto a abertura pisca com cores de outro quadro.
set VICTORY_MOVIE_PLANES=1
rem Contador no jogo ~ 0;1;2 ~ 1: FPS. 2: FPS e tempo do quadro.
set VICTORY_MENU_COUNTER=0
rem Painel de números ~ 0;1 ~ O painel antigo, com muitos números. Custa um pouco.
set VICTORY_PANEL=0

rem == Memória ==
rem Reserva para os alvos (MB) ~ 2048;2560;3072 ~ Espaço da placa guardado para os alvos de desenho.
set VICTORY_CARD_ROOM_FOR_TARGETS_MB=2560
rem Buffers na placa (MB) ~ 1024;1536;2048 ~ Cópias de buffers do jogo na memória da placa.
set VICTORY_CARD_BUFFERS_MB=1536
rem Menor buffer na placa (MB) ~  ~ Vale quando o de KB está em 0.
set VICTORY_CARD_BUFFERS_MIN_MB=4
rem Menor buffer na placa (KB) ~  ~ Vale mais que o de MB.
set VICTORY_CARD_BUFFERS_MIN_KB=64
rem Janelas na placa (MB) ~ 512;1024 ~ 512 poupa 0,8 GB de VRAM com o mesmo tempo de quadro.
set VICTORY_CARD_WINDOWS_MB=512
rem Janelas só na placa (MB) ~ 0;1024;2048;3072 ~ Cópias só na placa: menos RAM presa, mais VRAM. 3072 com as chaves do ritmo.
set VICTORY_WINDOWS_BAR_MB=3072
rem Manter janelas na placa ~ 0;1 ~ Anda junto com a de cima.
set VICTORY_WINDOWS_BAR_KEEP=1
rem Memória residente (MB) ~  ~ Piso da memória do jogo na RAM. Medido com 16 GB.
set VICTORY_WORKING_SET_MB=7168
rem Piso suave ~ 0;1 ~ O piso rígido derrubou a placa; deixe em 1.
set VICTORY_WORKING_SET_SOFT=1
rem Residência ~ 0;1 ~ O que não é usado sai da placa.
set VICTORY_RESIDENCY=1
rem Texturas órfãs ~ 0;1 ~ Solta na hora as texturas que nada mostra: 0,4 a 1,1 GB de VRAM.
set VICTORY_TEXTURE_ORPHANS=1
rem Órfãs na própria thread ~ 0;1 ~ Precisa da de cima.
set VICTORY_ORPHANS_THREAD=1
rem Texturas pequenas ~ 0;1 ~ Múltiplos de 4 KB, não 64 KB: 1,3 a 2,1 GB de VRAM a menos.
set VICTORY_POOL_SMALL=1
rem Buffers miúdos em blocos ~ 0;1 ~ 364 MB de VRAM a menos.
set VICTORY_SMALL_POOLS=1
rem Páginas do RT em ladrilhos ~ 0;1 ~ Só com ray tracing: 200 a 320 MB de VRAM a menos.
set VICTORY_MEMORY_TILES=1
rem Listas sob demanda ~ 0;1 ~ 80 MB de VRAM e 140 MB de RAM presa a menos.
set VICTORY_LIST_LAZY=1
rem Subida parada (MB) ~  ~ Solta buffers parados da fila de subida.
set VICTORY_UP_KEPT_MB=256
rem Envio sob medida ~ 0;1 ~ Memória das submissões no tamanho certo.
set VICTORY_SEND_TIGHT=1
rem Pool de subida ~ 0;1 ~ Reaproveita os buffers que sobem dados.
set VICTORY_UPLOAD_POOL=1
rem Pool de subida solta ~ 0;1 ~ Solta o mais antigo quando enche.
set VICTORY_UPLOAD_EVICT=1
rem Pool de leitura ~ 0;1 ~ Reaproveita os buffers que trazem dados de volta: 0,5 ms a menos.
set VICTORY_READ_BACK_POOL=1
rem Piso do rascunho ~ 0;1 ~ O rascunho das listas não é jogado fora.
set VICTORY_SCRATCH_FLOOR=1
rem Piso do rascunho (MB) ~  ~ Quanto fica guardado.
set VICTORY_SCRATCH_FLOOR_MB=256

rem == Texturas ==
rem Sem espera ~ 0;1 ~ O quadro não espera a textura chegar.
set VICTORY_TEXTURE_NO_WAIT=1
rem Uma vez por quadro ~ 0;1 ~ A mesma textura não é conferida duas vezes: 1 ms a menos.
set VICTORY_TEXTURE_ONCE=1
rem Passadas curtas ~ 0;1 ~ Evita quadros de 300 a 800 ms quando chegam muitas.
set VICTORY_TEXTURE_STAGE_TIGHT=1
rem Sem esperar 4 quadros ~ 0;1 ~ Textura escolhida por número aparece na hora: chão e paredes pretos por até 1 s ao chegar perto.
set VICTORY_PICKED_AT_ONCE=1
rem Cinza antes de encher ~ 0;1 ~ A vaga só mostra a textura nova depois que algo foi posto nela.
set VICTORY_FILLED_FIRST=1
rem Passe em várias threads ~ 0;1 ~ As vagas das texturas são olhadas em várias threads.
set VICTORY_PASS_SPREAD=1
rem Passe ao lado ~ 0;1 ~ O passe das texturas roda numa thread própria.
set VICTORY_PASS_BESIDE=1
rem Intervalo da olhada (ms) ~  ~ De quanto em quanto tempo são conferidas.
set VICTORY_TEXTURE_LOOK_MS=500
rem Varredura (ms) ~  ~ O máximo por vez.
set VICTORY_SWEEP_MS=4

rem == Desempenho ==
rem Intervalo do quadro (ms) ~ 16.667;33.333 ~ 16.667: até 60 FPS. 33.333: até 30.
set VICTORY_FRAME_INTERVAL_MS=16.667
rem Relay ~ 1;2 ~ Pousa os resultados conforme a placa termina.
set VICTORY_RELAY=2
rem Cópia no relay ~ 0;1 ~ -
set VICTORY_RELAY_COPY=1
rem Volta larga ~ 0;1 ~ -
set VICTORY_WIDE_BACK=1
rem Listas em threads ~ 0;1 ~ As chamadas das listas são traduzidas por várias threads.
set VICTORY_THIN=1
rem Enviar antes ~ 0;1 ~ Texturas sobem antes de o quadro pedir.
set VICTORY_UPLOAD_AHEAD=1
rem Rehash por trechos ~ 0;1 ~ -
set VICTORY_CARD_REHASH_RUNS=1
rem Juntar cópias ~ 0;1 ~ -
set VICTORY_JOIN_COPIES=1
rem Juntar barreiras ~ 0;1 ~ -
set VICTORY_JOIN_BARRIERS=1
rem Partes juntas ~ 1;8 ~ -
set VICTORY_JOIN_PARTS=1
rem Janela indireta ~ 0;1 ~ -
set VICTORY_INDIRECT_WINDOW=1
rem Lote indireto ~ 1;2 ~ -
set VICTORY_INDIRECT_BATCH=2
rem Passos na placa ~ 1;2 ~ -
set VICTORY_CARD_STEPS=2
rem Threads de mapeamento ~ 1;2;4 ~ -
set VICTORY_MAP_THREADS=1
rem Prioridades do jogo ~ 0;1 ~ -
set VICTORY_TITLE_PRIORITIES=0
rem Mostrar depois ~ 0;1 ~ Uma vaga só mostra a textura depois de ela subir. Evita queda da placa.
set VICTORY_SHOW_AFTER=1
rem Guarda do porte ~ 0;1 ~ -
set VICTORY_PORT_GUARD=1
rem Diário do porte ~ 0;1 ~ -
set VICTORY_PORT_JOURNAL=1
rem Lista do que mudou ~ 0;1 ~ 2 ms a menos.
set VICTORY_CARD_DIRTY_LIST=1
rem Envio à parte ~ 0;1 ~ O fim de cada submissão numa thread própria: 1,5 a 2 ms a menos.
set VICTORY_SEND_ASIDE=1
rem Sincronia à parte ~ 0;1 ~ 3,5 a 4 ms a menos.
set VICTORY_SYNC_ASIDE=1
rem Prelúdios à parte ~ 0;1 ~ 1 ms a menos.
set VICTORY_PRELUDE_ASIDE=1
rem Conferência à parte ~ 0;1 ~ 1,2 ms a menos.
set VICTORY_CHECK_ASIDE=1
rem Listas já fechadas ~ 0;1 ~ 1,4 ms a menos.
set VICTORY_IDLE_CLOSED=1
rem Bloco inteiro em partes ~ 0;1 ~ Com a de baixo: 1,7 ms a menos.
set VICTORY_WHOLE_WIDE=1
rem Sem reenviar o eco ~ 0;1 ~ -
set VICTORY_WHOLE_ECHO=1
rem Descanso das guardas (ms) ~  ~ -
set VICTORY_GUARD_REST=0
rem Pergunta sem esperar ~ 0;1 ~ 0,9 ms a menos.
set VICTORY_CLAIM_TRY=1
rem Escritas que ficam na placa ~ 0;1 ~ 3 a 6 ms a menos. Se algo ficar escuro ou piscar, ponha 0.
set VICTORY_WC_NO_BACK=1
rem Escrita ao lado da guarda ~ 0;1 ~ 1,4 ms a menos.
set VICTORY_STORE_BESIDE=1
rem Refresh dobrado ~ 0;1 ~ 1,0 ms a menos.
set VICTORY_FOLD_REFRESH=1
rem Constantes uma vez ~ 0;1 ~ 0,7 ms a menos. Se algo piscar em lugar fechado, ponha 0.
set VICTORY_CONST_ONCE=1
rem Descritores em lote ~ 0;1 ~ 1,0 ms a menos.
set VICTORY_LIST_BATCH=1
rem Construtor de RT respondido ~ 0;1 ~ Só com o ray tracing desligado.
set VICTORY_BVH_NOOP=1
rem Liberar páginas depois ~ 0;1;2 ~ Por uma thread nossa. Menos engasgos.
set VICTORY_UNMAP_LATER=2
rem Soltar por thread própria ~ 0;1 ~ Tira picos de até 205 ms.
set VICTORY_BURY_THREAD=1
rem Caches quentes ~ 0;1 ~ As threads das listas lembram o que acharam.
set VICTORY_HOT_CACHES=1
rem Fila de subida ~ 0;1 ~ -
set VICTORY_UP_QUEUE=1
rem Ordem dos colocados ~ 0;1 ~ -
set VICTORY_PLACED_ORDER=1
rem Submissão assíncrona ~ 0;1 ~ -
set VICTORY_ASYNC_SUBMIT=1
rem Placa acordada ~ 0;1 ~ -
set VICTORY_CARD_AWAKE=0

rem == Ritmo dos quadros ==
rem Espera dormindo ~ 0;1 ~ O jogo dorme enquanto espera a placa, em vez de girar.
set VICTORY_FENCE_WAIT=1
rem Seguir antes ~ 0;1 ~ Os quadros deixam de alternar longo e curto. Precisa das duas de cima e de baixo. Se piscar algo, ponha 0.
set VICTORY_FENCE_EARLY=1
rem Pouso sem sobrescrever ~ 0;1 ~ O que a placa escreveu não apaga o que o jogo acabou de escrever.
set VICTORY_LAND_KEEP=1
rem Heap vigiado pelo Windows ~ 0;1 ~ Faltas de página por quadro: 385 para 45.
set VICTORY_LOW_WATCH=1
rem Trava compartilhada ~ 0;1 ~ Espera na trava das guardas: 13 a 25 ms de CPU para quase 0.
set VICTORY_GUARD_SHARED=1
rem Leitura ao lado ~ 0;1 ~ Lê a memória do jogo sem falta de página: 1,5 ms de CPU a menos.
set VICTORY_READ_BESIDE=1
rem Só o que mudou ~ 0;1 ~ Recopia só as páginas cujo conteúdo mudou.
set VICTORY_COPY_SAME=1
rem Conta da memória (s) ~ 0;60 ~ A linha de memória do log, sem travar ninguém.
set VICTORY_METER_MEMORY_S=60

rem == Só NVIDIA ==
rem Bytes das vistas ~  ~ Deixe em 0 na NVIDIA. Mudar refaz os shaders.
set VICTORY_VIEW_BYTES=0
rem Vagas dinâmicas ~  ~ O limite da NVIDIA. Mudar refaz os shaders.
set VICTORY_DYNAMIC_SLOTS=393216
rem Regiões LDS ~ 0;1 ~ Programas que o driver da NVIDIA recusa sem isto. Mudar refaz os shaders.
set VICTORY_LDS_REGIONS=1

rem == Diagnóstico ==
rem Anotar pipelines ~ 0;1 ~ Guarda o que o jogo criou, para preparar depois. Deixe em 1.
set VICTORY_PIPELINE_BOOK=1
rem Rastreio de quedas ~ faults;light ~ Leve; diz por que a placa caiu.
set VICTORY_D3D12_DRED=faults
rem Mapa da memória ~ 0;1 ~ Custa 0,7 s a cada 5 minutos.
set VICTORY_MEMORY_MAP=0
