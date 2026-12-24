# Kontro

Bateria do seu controle, em tempo real, na bandeja do sistema.

**[riqueamais.github.io/kontro](https://riqueamais.github.io/kontro/)** · [baixar a última versão](https://github.com/riqueamais/kontro/releases/latest)

O ícone é um anel que esvazia com a carga e muda de cor conforme ela cai; a porcentagem
exata fica na dica e no painel. Quando não há controle ligado, ele vira um controle
riscado. O app avisa quando a bateria fica baixa e estima quanto tempo ainda dá para
jogar, a partir do consumo medido.

## Como ele lê a bateria

Controles sem fio expõem a carga pelo **GATT Battery Service** do Bluetooth LE. É a
mesma fonte que o Windows usa, dá o percentual exato de 0 a 100 e ainda suporta
notificação: o controle avisa sozinho quando o nível muda, sem ninguém ficar perguntando.

O Kontro não depende de marca nem de modelo. A descoberta funciona assim:

1. Enumera dispositivos **HID** cuja usage é gamepad, joystick ou multi-axis
2. Extrai o endereço Bluetooth do id da interface
3. Cruza com os dispositivos Bluetooth pareados

Quem não declara ser um controle nunca entra na lista. Teclado, mouse e fone continuam
invisíveis para o app mesmo tendo bateria e estando pareados.

### Sem Bluetooth: o que o próprio controle envia

Por receptor ou por cabo não há GATT. Alguns modelos, porém, mandam a carga no mesmo
relatório que leva os botões, e o Kontro **só escuta** esse relatório, de 20 em 20 segundos.
A estes nenhum comando é enviado: pedir a carga trocaria o modo de alguns deles e
atrapalharia o jogo.

| Família | O que o Kontro lê |
|---|---|
| 8BitDo SF30 Pro, SN30 Pro, Pro 2 e Pro 3 | Porcentagem, só quando o controle já está no modo completo |
| 8BitDo Ultimate 2 (firmware 1.03 ou mais novo), Ultimate 3 e 3C+ | Porcentagem |
| DualShock 4, por cabo e pelo adaptador USB da Sony | Porcentagem em degraus de 10 |
| DualSense e DualSense Edge, por cabo | Porcentagem em degraus de 10 |
| Nacon Revolution 5 Pro, Razer Wolverine V2 Pro e Raiju V3 Pro, no receptor em modo PS5 | Porcentagem em degraus de 10 |
| HORI para Steam | Porcentagem em degraus de 10 |
| Nintendo Switch Pro | Um de quatro níveis, só quando o controle já está no modo completo |

DualShock 4 e DualSense por Bluetooth só enviam a carga depois que um jogo ou programa liga
o modo completo. Quando isso já aconteceu, o Kontro lê; ele nunca liga esse modo.

O que ele **não** lê:

- 8BitDo em modo X, fora o Ultimate 2 no receptor: nesse modo o controle se apresenta como um
  de Xbox e não envia a carga. O modo D envia em alguns modelos, mas alguns jogos podem não
  reconhecer o controle
- 8BitDo Ultimate 2C, que não informa a carga em modo nenhum, e GameSir Nova Lite, que não
  respondeu a quem testou em outro projeto
- NVIDIA Shield, Steam Controller e os Flydigi mais antigos, que só respondem a um comando que
  o Kontro não envia
- Receptores de outras marcas que não publicam a carga

### Sem Bluetooth: a quem o Kontro pergunta

Outros modelos só informam a carga a quem pede. A eles o Kontro manda um **pedido de leitura**
pelo canal que o programa do fabricante usa, uma vez por minuto, e espera a resposta por alguns
segundos sem parar o resto do app. Se ninguém responde, ele pergunta cada vez menos, até de 5 em
5 minutos.

A lista de pedidos é fechada no código: nenhum troca o modo, liga a vibração, grava ajuste ou
toma o controle do programa do fabricante. Se esse programa estiver usando o canal e o pedido
não passar, o Kontro desiste e tenta mais tarde.

| Família | O que o Kontro lê | Alguém já viu funcionar? |
|---|---|---|
| GameSir Nova 2, no receptor | Porcentagem. Carregando, só avisa que está carregando | Sim, no [GamesirBatteryTray](https://github.com/WWWyyy452/GamesirBatteryTray) |
| Flydigi Vader 4 Pro e 5 Pro, Apex 4 e 5 | Porcentagem **de 20 em 20** | O [Battery Hub](https://github.com/battery-hub/battery-hub) e o SDL leem assim |
| Flydigi Apex 6 | Porcentagem de 10 em 10 | O Battery Hub e o SDL leem assim |
| GameSir Nova 2 no cabo, Nova 2 Lite e Super Nova | Porcentagem. Carregando, só avisa que está carregando | Não |
| GameSir Cyclone 2 e G7 Pro, incluindo o 8K | Porcentagem | Não |
| 8BitDo Ultimate 2 em modo X, no receptor | Porcentagem | Sem relato de aparelho nas fontes |

Num controle que informa de 20 em 20, o número pode estar até um degrau longe da carga real. O
consumo dele só aparece depois de duas quedas na mesma sessão, e o tempo restante é mais
grosseiro.

Quando o receptor responde que não há controle ligado a ele, o app mostra o controle como
desligado. Ligar de novo pode levar até um minuto para aparecer.

A esses controles o Kontro não repete a carga que o Windows informa: no G7 Pro ela é sempre a
mesma, segundo o Battery Hub. Sem resposta, fica a última leitura, com a hora.

**Nada das duas seções acima foi provado em um aparelho real com o Kontro.** Os formatos vêm
do código do [SDL](https://github.com/libsdl-org/SDL), do Battery Hub e do GamesirBatteryTray, e
os testes usam relatórios montados a partir deles. O `--diagnose` mostra, por controle, o
fabricante e o modelo, quem leu ou o que foi pedido, o tamanho e o id do último relatório e o
motivo quando não houve leitura. O endereço do receptor, que vem em algumas respostas, não é
gravado.

## Como ele sabe se o controle está no cabo

A ordem é da prova mais direta para a menos. Se o controle foi encontrado por uma
interface Bluetooth, ele está sem fio e não há o que perguntar — um DualSense nem aparece
para o XInput, e um Xbox por Bluetooth se declara a ele como tipo desconhecido. Só quando
não há endereço nenhum a resposta vem do controle, se ele diz que está carregando ou na
bateria, e depois do XInput, que distingue cabo de bateria no próprio relatório.

Muito receptor sem fio se declara ao XInput como controle com fio. Por isso "no cabo" só
aparece quando o próprio controle confirma ou quando ele é da Microsoft. Nos outros casos o
app diz **ligado por USB**, que é só o que dá para saber.

Presença vale pelo instante em que foi medida. O Windows avisa quando a interface aparece
e some, e é esse aviso que dispara a varredura — não um relógio.

## O que acontece no cabo

**Um controle do Xbox no cabo não informa o percentual.** Isso não é limitação do app.

Ao ser plugado, ele troca de protocolo e o GATT Battery Service desaparece. O que
sobra é a escala grosseira de quatro níveis do protocolo GIP, que erra feio: medindo um
controle com 77% de carga real, ela reportava 100%.

Por isso, no cabo, o Kontro mostra a **última leitura conhecida, com a hora e a data** em
vez de inventar um número. Mostrar nada é melhor que mostrar errado — e uma leitura de
outro dia diz na tela que é de outro dia. Os modelos das tabelas acima continuam informando a
carga no cabo, e nesses o número aparece. As exceções são os GameSir que, carregando, não mandam
número, e o 8BitDo Ultimate 2 em modo X, que o Kontro só pergunta no receptor: neles também
fica a última leitura.

## Instalação

Baixe o `Setup.exe` da [última release](../../releases/latest). A instalação é por
usuário, não pede administrador, e o app avisa quando há versão nova nas releases
publicadas aqui; instalar é um clique em Configurações.

> O instalador não é assinado com um certificado do Windows, então o SmartScreen pode mostrar
> a tela "O Windows protegeu o computador" na primeira instalação. Se você baixou daqui,
> clique em **Mais informações** e em **Executar assim mesmo**.

## Configuração

Na primeira abertura o app se explica em seis telas — o que o ícone diz, por que não há
percentual no cabo, e a pílula solta na tela para você arrastar até onde quiser. Dá para
rever quando quiser, em Configurações.

Pelo ícone na bandeja, em Configurações:

- Iniciar com o Windows e iniciar minimizado
- O que o botão X faz: minimizar para a bandeja ou encerrar o app
- Limiares de aviso de carga baixa e de carga crítica. Carga igual ao limiar já conta
- Aviso por tempo restante: além da porcentagem, dá para pedir um aviso quando faltarem
  30 min, 1 h, 2 h ou 3 h de jogo. Vem desligado e usa o consumo medido, então só vale
  depois de haver medição. No `settings.json` é o `WarnMinutes`, em minutos, com `0` para
  desligado
- Qual controle aparece na bandeja, quando há dois ou mais: *Fixar na bandeja*, em *Seus
  controles*. Com o controle fixado desligado, o app volta a escolher sozinho
- Sobreposição: quando aparece, em qual tela, tamanho e transparência
- Onde a pílula mora: solte ela e arraste até qualquer ponto da tela. Perto de um
  canto ou do meio da borda ela encaixa sozinha
- Atalhos, que valem por cima do jogo: `Ctrl + Shift + K` mostra e esconde a pílula e
  `Ctrl + Shift + M` solta ela para arrastar. As duas combinações são trocáveis — clique
  no atalho e tecle a que você quiser
- Verificação automática de atualizações, e a opção de receber versões beta

> O Windows 11 esconde ícones novos da bandeja atrás da setinha `^`. Arraste o ícone do
> Kontro para fora uma vez e ele fica fixo.

## Compilando

Requer Node 20 e a toolchain estável do Rust.

```bash
npm install
npm run tauri dev
npm run tauri build
```

Sinalizadores úteis durante o desenvolvimento:

| Sinalizador | O que faz |
|---|---|
| `--gerar [raiz]` | Redesenha tudo que é derivado do Rust: ícones, geometria e a interface `Config` do front |
| `--icon-preview <png> [tamanho] [--claro]` | Renderiza os estados do ícone da bandeja, ampliados |
| `--diagnose <txt>` | Despeja o que a descoberta enxerga: HID por usage, Bluetooth pareado, o que o monitor conclui |
| `--show` | Abre o painel já na inicialização |
| `--painel` | Abre direto o painel da bandeja |
| `--minimizado` | Sobe só para a bandeja, sem janela |

### O que é gerado, e o que é escrito à mão

Nada que exista em dois lugares é digitado duas vezes. Um comando redesenha tudo que
deriva do Rust:

```bash
cargo run --release -- --gerar .
```

| sai de | vira |
|---|---|
| `geometria.rs` | `src-tauri/icons/`, ícones de `docs/`, `setup.ico` (a marca com o selo da seta), `public/favicon.svg`, `assets/svg/` |
| `geometria.rs` + fontes do sistema | `assets/branding/installer/nsis-header.bmp` e `nsis-sidebar.bmp` — marca, "Kontro" e a tagline; o CI não confere, porque o texto depende da fonte instalada |
| `geometria.rs` | `src/estilo/geometria.gerada.ts` — o path da marca e os raios que `Glifo` e `Marca` desenham |
| `configuracoes.rs` | `src/config.gerada.ts` — a interface `Config` que o front usa |

Se algo aparecer no `git status` depois de rodar, é porque a fonte mudou e os arquivos
estavam atrasados. A CI roda o mesmo comando e recusa o push quando isso acontece.

Arquivos `*.gerada.ts` não se editam: a próxima execução sobrescreve. Um campo novo em
`Settings` sem entrada em `CAMPOS_DA_CONFIG` quebra o teste, e não a interface em silêncio.

### Convenções

- **Nomes**: tudo em português, arquivos inclusive. Ficam em inglês só as siglas de
  protocolo (`gatt`, `hid`, `pnp`, `xinput`) e os dois tipos que espelham arquivo em
  disco — `Settings` e `ControleSalvo` — porque o nome dos campos deles é o nome das
  chaves em `settings.json` e `controllers.json`.
- **Sem comentários.** O nome diz o que faz; o porquê vai na mensagem de commit e no
  `TAREFAS.md`.
- **CSS**: cada folha leva o nome da classe raiz que ela escopa, e *todo* seletor dela
  começa por essa raiz. As quatro janelas compartilham um bundle só, então classe de nome
  genérico sem escopo vaza de uma janela para as outras — já vazou.
- **Formatação**: `cargo fmt` com o `rustfmt.toml` do repositório. A CI confere.

## Publicando uma versão

Há dois canais, um por branch, e a build é automática nos dois:

- **`develop` → beta.** Cada push publica `X.Y.Z-beta.N` na release rolante `beta`, com o
  `beta.json` que o app consulta quando a pessoa liga *Receber versões beta* em
  Configurações. Só o instalador da última build fica anexado.
- **`main` → estável.** Cada push publica a versão que está no `tauri.conf.json` como
  `vX.Y.Z`, com o `latest.json` que todo mundo consulta. Se essa versão já saiu, a
  pipeline não faz nada.

Nos dois canais, `verificar` e `empacotar` rodam em paralelo. Com o instalador pronto,
`experimentar` confere a assinatura com a chave pública do `tauri.conf.json`, instala em
silêncio numa máquina limpa, confere a versão do exe e abre o app. A publicação só começa
depois dos três passarem. A chave que assina as atualizações só existe no passo que monta
o instalador, nunca no que compila. Quem decide se há o que publicar é um job curto no
Linux, então um push sem versão nova nem chega a subir a máquina Windows. Push que só mexe
em `docs/`, em `.md`, no `assets/banner.html` ou na `LICENSE` não gera versão; a landing
sai pelo GitHub Pages, que publica o `docs/` da `main` sozinho. Na `develop`, um push novo
cancela a beta que ainda estava sendo verificada ou empacotada, porque ela já nasceria
velha; a que já está publicando termina. Na `main` cada versão espera a anterior terminar.

Antes de publicar, a pipeline lê o manifesto público e recusa uma versão mais velha que a
dele. É o que acontece ao reexecutar um run antigo. No fim ela baixa o manifesto de novo e
confere versão, endereço e assinatura.

Branch de trabalho não roda nada no push: ela é verificada quando vira PR, uma vez por
push, e o push novo cancela a verificação anterior do mesmo PR.

Para lançar, o commit `Versao X.Y.Z` sobe o número nos lugares de sempre — `tauri.conf.json`,
`Cargo.toml`, `Cargo.lock`, `package.json` e o `softwareVersion` do `docs/index.html` — e
vai para a `main`. A pipeline lê só o `tauri.conf.json` e carimba o mesmo número no
`Cargo.toml` na hora da build, então o binário nunca sai dizendo outro número.

A nota da release é a lista dos assuntos dos commits desde a última estável publicada, sem
os commits `Versao` e os `Dependencias` do Dependabot: o assunto do commit é o que a
pessoa lê em Configurações. Quem quiser escrever a nota da estável à mão empurra uma tag
anotada `vX.Y.Z` antes do merge. O formato que o cartão de versão nova entende é: uma
manchete na primeira linha, uma linha em branco, e depois parágrafos separados por linha
em branco ou uma lista com `-`; `**trecho**` sai em negrito, e uma linha começando por `#`
vira rótulo de seção.

A beta parte do número da `develop`, mas nunca fica abaixo da última estável: com a
`v2.13.4` publicada e a `develop` ainda em `2.13.4`, a beta sai `2.13.5-beta.N`. Assim
quem liga a opção sempre recebe a beta, e quem está numa beta recebe a estável seguinte
assim que ela sai, porque `2.14.0` é maior que `2.14.0-beta.9`. Desligar a opção não volta
para a estável: o app fica na beta até sair uma estável maior que ela.

### Se uma versão sair com defeito

**Nunca apague a release nem reutilize o número.** Quem já instalou a `X.Y.Z` só recebe um
número maior, então republicar o mesmo não chega a ninguém. E sem a release a conta da
próxima versão pode voltar para trás.

1. Tire a versão ruim da oferta, apontando `latest` para a anterior. Quem ainda não
   atualizou deixa de recebê-la:

   ```bash
   gh release edit v<anterior> --latest
   ```

2. Reverta ou corrija o defeito e lance a `X.Y.Z+1` pelo caminho normal. Ela vira a
   `latest` ao ser publicada e chega também a quem ficou na ruim.

O app não volta de versão sozinho: até a `X.Y.Z+1` sair, quem está na ruim precisa baixar o
`Setup.exe` da anterior na mão.

### Dependências

O Dependabot abre PRs semanais para a `develop`, com o `dependabot.yml` que estiver na
`main`, e o workflow `auditar` roda `npm audit` e `cargo audit` toda segunda-feira. Ele
não bloqueia nada: um aviso ainda sem correção não pode travar o lançamento de um
conserto.

## Licença

MIT.

Os formatos de relatório em `src-tauri/src/dispositivo/receptores/` foram escritos a partir
dos drivers HIDAPI do [SDL](https://github.com/libsdl-org/SDL), de Sam Lantinga e
colaboradores, distribuído sob a [licença zlib](https://github.com/libsdl-org/SDL/blob/main/LICENSE.txt).

Os pedidos e as respostas em `receptores/consulta/` foram escritos do zero em Rust com o que
documentam o [Battery Hub](https://github.com/battery-hub/battery-hub), dos colaboradores do
Battery Hub, e o [GamesirBatteryTray](https://github.com/WWWyyy452/GamesirBatteryTray), de
ww_w7, os dois sob a licença MIT, além do SDL.
