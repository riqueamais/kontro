import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { relaunch } from "@tauri-apps/plugin-process";
import { useEffect, useId, useRef, useState } from "react";

import {
  ATALHO_DA_PILULA,
  ATALHO_DE_MOVER,
  MINUTOS_DE_AVISO,
  MODOS,
  salvar,
} from "../ajustes";
import {
  Chave,
  Deslizante,
  Linha,
  MiniTela,
  Seletor,
  useLinha,
  useNomeDoControle,
} from "../componentes/Controles";
import { Teclas } from "../componentes/Teclas";
import { decimal, duracao, quando } from "../formato";
import {
  Config,
  Recusa,
  VersaoNova,
  Theme,
  useAtalhosRecusados,
  useConfig,
  useNovidade,
  usePilulaCoberta,
  usePilulaSolta,
} from "../estado";

const MODIFICADORES = ["Control", "Shift", "Alt", "Meta"];

const TEMAS: { id: Theme; rotulo: string; chao: string; realce: string; texto: string }[] = [
  {
    id: "Sistema",
    rotulo: "Do Windows",
    chao: "linear-gradient(115deg, #0b0e11 0 50%, #eef1f5 50% 100%)",
    realce: "#35d7a8",
    texto: "#e8ecef",
  },
  { id: "Noite", rotulo: "Noite", chao: "#0b0e11", realce: "#35d7a8", texto: "#e8ecef" },
  { id: "Preto", rotulo: "Preto", chao: "#000000", realce: "#35d7a8", texto: "#e8ecef" },
  { id: "Ardosia", rotulo: "Ardósia", chao: "#0d1219", realce: "#4ea8ff", texto: "#e7edf4" },
  { id: "Brasa", rotulo: "Brasa", chao: "#100c0a", realce: "#e0925a", texto: "#f2ebe5" },
  { id: "Dia", rotulo: "Dia", chao: "#eef1f5", realce: "#0a6e5b", texto: "#222821" },
];

interface Busca {
  estado: "nova" | "em-dia" | "falhou";
  versao: string | null;
  notas: string | null;
  beta: boolean;
  atual: string;
  motivo: string | null;
}

type Andamento =
  | { etapa: "baixando"; bytes: number; total: number | null }
  | { etapa: "instalando" };

type Passo =
  | { tipo: "parado" }
  | { tipo: "procurando" }
  | { tipo: "atualizado" }
  | { tipo: "preparando" }
  | { tipo: "baixando"; porcento: number | null; bytes: number }
  | { tipo: "instalando" }
  | { tipo: "falhou"; motivo: string; ao: "verificar" | "atualizar" };

const GRUPOS = [
  { id: "geral", titulo: "Geral" },
  { id: "aparencia", titulo: "Aparência" },
  { id: "bateria", titulo: "Bateria e avisos" },
  { id: "pilula", titulo: "Pílula e atalhos" },
  { id: "versao", titulo: "Versão e ajuda" },
] as const;

type Grupo = (typeof GRUPOS)[number]["id"];

export function Configuracoes({
  ativa,
  pedidoDeVersao,
  aoRever,
}: {
  ativa: boolean;
  pedidoDeVersao: number;
  aoRever: () => void;
}) {
  const [grupo, setGrupo] = useState<Grupo>("geral");
  const previaAtiva = ativa && grupo === "pilula";

  const indice = useRef<HTMLElement>(null);

  useEffect(() => {
    if (pedidoDeVersao > 0) setGrupo("versao");
  }, [pedidoDeVersao]);

  useEffect(() => {
    const folha = indice.current?.closest(".folha");
    if (folha) folha.scrollTop = 0;
  }, [grupo, pedidoDeVersao]);

  const doRust = useConfig();
  const [recusadas, setRecusadas] = useState<string[]>([]);
  const [cfg, setCfg] = useState<Config | null>(doRust);
  const nova = useNovidade();
  const [passo, setPasso] = useState<Passo>({ tipo: "parado" });
  const [telas, setTelas] = useState<Tela[]>([]);
  const [ajusteDoCritico, setAjusteDoCritico] = useState<number | null>(null);
  const [atual, setAtual] = useState("");
  const [veioDe, setVeioDe] = useState<string | null>(null);
  const [ultima, setUltima] = useState(0);
  const [diagnostico, setDiagnostico] = useState<Diagnostico>({ passo: "parado" });
  const solta = usePilulaSolta();
  const coberta = usePilulaCoberta();
  const recusados = useAtalhosRecusados();
  const [escala, setEscala] = useState<number | null>(null);
  const [opacidade, setOpacidade] = useState<number | null>(null);
  const [arraste, setArraste] = useState<{ de: number; ate: number } | null>(null);
  const canalBeta = useRef(false);
  const emAndamento = useRef(false);

  useEffect(() => {
    if (doRust) {
      setCfg(doRust);
      canalBeta.current = doRust.BetaUpdates;
    }
  }, [doRust]);

  useEffect(() => {
    invoke<{ atual: string; veioDe: string | null }>("versao_do_app")
      .then(({ atual, veioDe }) => {
        setAtual(atual);
        setVeioDe(veioDe);
      })
      .catch(() => {});
    const reler = () => {
      invoke<number>("ultima_verificacao").then(setUltima).catch(() => {});
    };
    reler();
    const parar = listen<VersaoNova | null>("kontro://novidade", ({ payload }) => {
      reler();
      if (payload) setPasso((p) => (p.tipo === "atualizado" ? { tipo: "parado" } : p));
    });
    return () => {
      void parar.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (solta) setArraste(null);
  }, [solta]);

  useEffect(() => {
    const parar = listen<{ monitor: number }>("kontro://pouso", ({ payload: { monitor } }) =>
      setArraste((a) => (a?.ate === monitor ? a : { de: a?.de ?? monitor, ate: monitor })),
    );
    return () => {
      void parar.then((f) => f());
    };
  }, []);

  useEffect(() => {
    void invoke("previa_da_pilula", { ligada: previaAtiva });
    return () => {
      void invoke("previa_da_pilula", { ligada: false });
    };
  }, [previaAtiva]);

  useEffect(() => {
    if (!previaAtiva) return;
    const contar = () => {
      invoke<Tela[]>("telas").then(setTelas).catch(() => {});
    };
    contar();
    const parar = getCurrentWindow().onFocusChanged(({ payload }) => {
      if (payload) contar();
    });
    return () => {
      void parar.then((f) => f());
    };
  }, [previaAtiva]);

  const procurar = async () => {
    setVeioDe(null);
    setPasso({ tipo: "procurando" });
    emAndamento.current = true;
    try {
      let canal: boolean;
      let busca: Busca;
      do {
        canal = canalBeta.current;
        busca = await invoke<Busca>("procurar_atualizacao");
      } while (canal !== canalBeta.current);

      if (busca.estado === "falhou") {
        setPasso({
          tipo: "falhou",
          ao: "verificar",
          motivo: busca.motivo ?? "não deu para falar com o GitHub",
        });
        return;
      }

      invoke<number>("ultima_verificacao").then(setUltima).catch(() => {});
      setPasso(busca.estado === "nova" ? { tipo: "parado" } : { tipo: "atualizado" });
    } catch {
      setPasso({
        tipo: "falhou",
        ao: "verificar",
        motivo: "não deu para falar com o GitHub",
      });
    } finally {
      emAndamento.current = false;
    }
  };

  const atualizarAgora = async () => {
    setPasso({ tipo: "preparando" });
    emAndamento.current = true;
    const parar = await listen<Andamento>("kontro://atualizacao", ({ payload }) => {
      if (payload.etapa === "instalando") {
        setPasso({ tipo: "instalando" });
        return;
      }
      const { bytes, total } = payload;
      setPasso({
        tipo: "baixando",
        porcento: total ? Math.min(100, Math.round((bytes / total) * 100)) : null,
        bytes,
      });
    });
    try {
      const achou = await invoke<boolean>("instalar_atualizacao");
      if (!achou) {
        setPasso({ tipo: "atualizado" });
        return;
      }
      await relaunch();
    } catch (e) {
      setPasso({
        tipo: "falhou",
        ao: "atualizar",
        motivo: typeof e === "string" ? e : "não deu para baixar a versão nova",
      });
    } finally {
      emAndamento.current = false;
      parar();
    }
  };

  if (!cfg) return null;
  const pilulaDesligada = cfg.OverlayMode === "Desligada";
  const gravar = (mudanca: Partial<Config>) => {
    setCfg({ ...cfg, ...mudanca });
    salvar(mudanca).then(
      ({ config, recusadas }) => {
        setCfg(config);
        setRecusadas(recusadas);
      },
      () => setCfg(cfg),
    );
  };
  const atualizando =
    passo.tipo === "preparando" || passo.tipo === "baixando" || passo.tipo === "instalando";
  const ocupado = atualizando || passo.tipo === "procurando";

  const trocarCanal = async (BetaUpdates: boolean) => {
    setCfg({ ...cfg, BetaUpdates });
    try {
      const { config } = await salvar({ BetaUpdates });
      setCfg(config);
      canalBeta.current = config.BetaUpdates;
    } catch {
      setCfg(cfg);
      return;
    }
    if (!emAndamento.current) await procurar();
  };

  const escolherMonitor = (OverlayMonitor: number) => {
    setArraste(null);
    gravar({ OverlayMonitor });
  };

  const monitorDoPouso =
    arraste &&
    !pilulaDesligada &&
    cfg.OverlayMonitor < 0 &&
    arraste.de !== arraste.ate &&
    arraste.ate >= 0 &&
    arraste.ate < telas.length
      ? arraste.ate
      : null;

  return (
    <>
      <nav className="indice-dos-ajustes" ref={indice} aria-label="Seções de configurações">
        {GRUPOS.map(({ id, titulo }) => (
          <button
            className="botao"
            key={id}
            aria-pressed={grupo === id}
            onClick={() => setGrupo(id)}
          >
            {titulo}
          </button>
        ))}
      </nav>
      <section className="grupo-de-ajustes" hidden={grupo !== "geral"} aria-labelledby="ajustes-geral">
        <h2 id="ajustes-geral">Geral</h2>
        <Linha
          titulo="Iniciar com o Windows"
          descricao={
            recusadas.includes("StartWithWindows")
              ? "O Windows não deixou gravar o início automático. Veja Configurações > Aplicativos > Inicialização."
              : "Sobe junto com o sistema e já começa a monitorar."
          }
          erro={recusadas.includes("StartWithWindows")}
        >
          <Chave
            ligado={cfg.StartWithWindows}
            aoTrocar={(v) => gravar({ StartWithWindows: v })}
          />
        </Linha>
        <Linha titulo="Abrir na bandeja" descricao="Sobe sem mostrar esta janela.">
          <Chave ligado={cfg.StartMinimized} aoTrocar={(v) => gravar({ StartMinimized: v })} />
        </Linha>
        <Linha titulo="Botão de fechar" descricao="O que o X da janela faz.">
          <Seletor
            opcoes={[
              { valor: "MinimizeToTray" as const, rotulo: "Esconder na bandeja" },
              { valor: "Exit" as const, rotulo: "Encerrar o Kontro" },
            ]}
            valor={cfg.CloseAction}
            aoEscolher={(CloseAction) => gravar({ CloseAction })}
          />
        </Linha>
      </section>
      <section
        className="grupo-de-ajustes"
        hidden={grupo !== "aparencia"}
        aria-labelledby="ajustes-aparencia"
      >
        <h2 id="ajustes-aparencia">Aparência</h2>
        <Linha
          titulo="Tema"
          descricao={`${TEMAS.find((t) => t.id === cfg.Theme)?.rotulo ?? "Noite"} · o chão da janela. As cores de carga não mudam.`}
          classe="tema"
        >
          <SeletorDeTema escolhido={cfg.Theme} aoEscolher={(Theme) => gravar({ Theme })} />
        </Linha>
      </section>
      <section className="grupo-de-ajustes" hidden={grupo !== "bateria"} aria-labelledby="ajustes-bateria">
        <h2 id="ajustes-bateria">Bateria e avisos</h2>
        <Linha
          titulo="Carga baixa"
          descricao="Ao chegar neste valor, o anel fica âmbar na bandeja, no resumo e na pílula e, com os avisos ligados, sai a notificação."
        >
          <Deslizante
            min={5}
            max={90}
            passo={5}
            valor={cfg.WarnThreshold}
            aoMudar={(aviso) => {
              const critico = Math.min(cfg.CriticalThreshold, aviso - 1);
              setAjusteDoCritico(critico !== cfg.CriticalThreshold ? critico : null);
              gravar({ WarnThreshold: aviso, CriticalThreshold: critico });
            }}
          />
        </Linha>
        <Linha
          titulo="Carga crítica"
          descricao={
            ajusteDoCritico !== null
              ? `Ajustado para ${ajusteDoCritico}% para caber abaixo da carga baixa.`
              : "Ao chegar neste valor, fica vermelho, e a pílula aparece mesmo fora de jogo."
          }
        >
          <Deslizante
            min={1}
            max={cfg.WarnThreshold - 1}
            passo={1}
            valor={cfg.CriticalThreshold}
            aoMudar={(CriticalThreshold) => {
              setAjusteDoCritico(null);
              gravar({ CriticalThreshold });
            }}
          />
        </Linha>

        <h3>Avisos</h3>
        <Linha titulo="Avisar carga baixa" descricao="Notificação do Windows ao cruzar cada limiar.">
          <Chave
            ligado={cfg.NotificationsEnabled}
            aoTrocar={(v) => gravar({ NotificationsEnabled: v })}
          />
        </Linha>
        <Linha
          titulo="Avisar por tempo restante"
          desabilitada={!cfg.NotificationsEnabled}
          descricao="Usa o consumo medido do seu controle, então só vale depois de haver medição."
        >
          <Seletor
            opcoes={minutosDeAviso(cfg.WarnMinutes)}
            valor={cfg.WarnMinutes}
            aoEscolher={(WarnMinutes) => gravar({ WarnMinutes })}
          />
        </Linha>
        <Linha
          titulo="Avisar ao conectar"
          descricao="Uma caixa no topo quando o controle entra ou sai."
        >
          <Chave
            ligado={cfg.ConnectToastEnabled}
            aoTrocar={(v) => gravar({ ConnectToastEnabled: v })}
          />
        </Linha>
      </section>
      <section className="grupo-de-ajustes" hidden={grupo !== "pilula"} aria-labelledby="ajustes-pilula">
        <h2 id="ajustes-pilula">Pílula e atalhos</h2>
        <Linha
          titulo="Quando aparecer"
          descricao="Desligada, só durante um jogo em tela cheia, ou sempre."
        >
          <Seletor
            opcoes={(["Desligada", "EmJogo", "Sempre"] as const).map((valor) => ({
              valor,
              rotulo: MODOS[valor],
            }))}
            valor={cfg.OverlayMode}
            aoEscolher={(OverlayMode) => gravar({ OverlayMode })}
          />
        </Linha>
        {coberta && (
          <p className="coberta" role="status">
            Agora: {coberta} está por cima da pílula e não deixa ela voltar. Ela tenta de novo
            quando você trocar de janela.
          </p>
        )}
        <Linha
          titulo="Posição"
          desabilitada={pilulaDesligada}
          descricao={
            solta
              ? "Arraste a pílula pela tela. Perto de um canto ou do meio ela encaixa sozinha."
              : "A pílula fica onde você largar: solte e arraste até o ponto que quiser."
          }
        >
          {!solta && (
            <MiniTela
              x={cfg.OverlayX}
              y={cfg.OverlayY}
              solta={solta}
              aoMover={(OverlayX, OverlayY) => gravar({ OverlayX, OverlayY })}
            />
          )}
          <BotaoDaLinha
            className={solta ? "botao destaque" : "botao"}
            onClick={() => void invoke("soltar_a_pilula", { solta: !solta })}
          >
            {solta ? "Prender" : "Soltar"}
          </BotaoDaLinha>
        </Linha>
        {monitorDoPouso !== null && (
          <Linha
            titulo={`Deixar no Monitor ${monitorDoPouso + 1}?`}
            descricao="Você levou a pílula para lá, mas ela segue o jogo e volta para a tela dele quando prende."
          >
            <button className="botao" onClick={() => escolherMonitor(monitorDoPouso)}>
              Fixar no Monitor {monitorDoPouso + 1}
            </button>
          </Linha>
        )}
        <Linha
          titulo="Monitor"
          desabilitada={pilulaDesligada || telas.length <= 1}
          descricao={
            telas.length <= 1
              ? "Só há uma tela ligada; a pílula fica nela."
              : "Fixa a pílula numa tela em vez de deixar que ela siga a janela em foco."
          }
        >
          <Seletor
            opcoes={[
              { valor: -1, rotulo: "Segue o jogo" },
              ...telas.map((t, i) => ({
                valor: i,
                rotulo: `Monitor ${i + 1} · ${t.largura}×${t.altura}${t.principal ? " · principal" : ""}`,
              })),
            ]}
            valor={cfg.OverlayMonitor < telas.length ? cfg.OverlayMonitor : -1}
            aoEscolher={escolherMonitor}
          />
        </Linha>
        <div className="previa" aria-hidden="true">
          <MiniTela
            x={cfg.OverlayX}
            y={cfg.OverlayY}
            solta={solta}
            escala={2}
            escalaDaPilula={escala ?? cfg.OverlayScale}
            opacidade={opacidade ?? cfg.OverlayOpacity}
          />
        </div>
        <Linha
          titulo="Tamanho"
          desabilitada={pilulaDesligada}
          descricao="Quanto espaço a pílula ocupa na tela."
        >
          <Deslizante
            min={75}
            max={200}
            passo={5}
            valor={Math.round(cfg.OverlayScale * 100)}
            aoArrastar={(v) => setEscala(v / 100 === cfg.OverlayScale ? null : v / 100)}
            aoMudar={(v) => {
              setEscala(null);
              gravar({ OverlayScale: v / 100 });
            }}
          />
        </Linha>
        <Linha
          titulo="Opacidade"
          desabilitada={pilulaDesligada}
          descricao="Em 100% ela é sólida. Baixe para não competir com o HUD do jogo."
        >
          <Deslizante
            min={30}
            max={100}
            passo={5}
            valor={Math.round(cfg.OverlayOpacity * 100)}
            aoArrastar={(v) => setOpacidade(v / 100 === cfg.OverlayOpacity ? null : v / 100)}
            aoMudar={(v) => {
              setOpacidade(null);
              gravar({ OverlayOpacity: v / 100 });
            }}
          />
        </Linha>
        <h3>Atalhos</h3>
        <Linha
          titulo="Atalhos de teclado"
          descricao="Funcionam com o jogo em foco, sem sair dele."
        >
          <Chave
            ligado={cfg.OverlayShortcutEnabled}
            aoTrocar={(v) => gravar({ OverlayShortcutEnabled: v })}
          />
        </Linha>
        <LinhaDeAtalho
          titulo="Mostrar e esconder a pílula"
          base="Tira a pílula da frente e traz de volta."
          recusa={recusados.find((r) => r.atalho === "Mostrar")}
          combinacao={cfg.OverlayShortcut}
          padrao={ATALHO_DA_PILULA}
          outra={cfg.OverlayMoveShortcut}
          nomeDaOutra="soltar a pílula"
          desabilitada={!cfg.OverlayShortcutEnabled}
          ativa={previaAtiva}
          aoTrocar={(c) => gravar({ OverlayShortcut: c })}
        />
        <LinhaDeAtalho
          titulo="Soltar a pílula para mover"
          base="Solta a pílula para arrastar, e prende de novo onde você largar."
          recusa={recusados.find((r) => r.atalho === "Mover")}
          combinacao={cfg.OverlayMoveShortcut}
          padrao={ATALHO_DE_MOVER}
          outra={cfg.OverlayShortcut}
          nomeDaOutra="mostrar a pílula"
          desabilitada={!cfg.OverlayShortcutEnabled}
          ativa={previaAtiva}
          aoTrocar={(c) => gravar({ OverlayMoveShortcut: c })}
        />
      </section>
      <section className="grupo-de-ajustes" hidden={grupo !== "versao"} aria-labelledby="ajustes-versao">
        <h2 id="ajustes-versao">Versão e ajuda</h2>
        <Linha
          titulo="Procurar atualizações"
          descricao={linhaDaVersao(atual, passo, ultima, veioDe)}
          classe="versao"
          viva
        >
          <button className="botao" disabled={ocupado} onClick={() => void procurar()}>
            {passo.tipo === "procurando" ? "Procurando..." : "Procurar"}
          </button>
        </Linha>
        {nova && <Novidade nova={nova} passo={passo} aoAtualizar={() => void atualizarAgora()} />}
        <Linha
          titulo="Avisar sobre versões novas"
          descricao="Consulta o repositório uma vez por dia, sem baixar nada sozinho."
        >
          <Chave ligado={cfg.AutoCheckUpdates} aoTrocar={(v) => gravar({ AutoCheckUpdates: v })} />
        </Linha>
        <Linha
          titulo="Receber versões beta"
          desabilitada={atualizando}
          descricao="Versões de teste, publicadas antes da versão final. Podem ter defeitos que a final não terá."
        >
          <Chave ligado={cfg.BetaUpdates} aoTrocar={(v) => void trocarCanal(v)} />
        </Linha>
        <h3>Ajuda</h3>
        <Linha
          titulo="Rever o passo a passo"
          descricao="As seis telas que explicam o app, de novo do começo."
        >
          <button className="botao" disabled={ocupado} onClick={aoRever}>
            Rever
          </button>
        </Linha>
        <Linha titulo="Salvar diagnóstico" descricao={textoDoDiagnostico(diagnostico)} viva>
          <button
            className="botao"
            disabled={diagnostico.passo === "gravando"}
            onClick={async () => {
              setDiagnostico({ passo: "gravando" });
              try {
                const caminho = await invoke<string>("salvar_diagnostico");
                setDiagnostico({ passo: "pronto", caminho });
              } catch {
                setDiagnostico({ passo: "falhou" });
              }
            }}
          >
            {diagnostico.passo === "gravando" ? "Gravando…" : "Salvar"}
          </button>
        </Linha>
      </section>
    </>
  );
}
function minutosDeAviso(atual: number) {
  const valores = [...new Set([...MINUTOS_DE_AVISO, atual])].sort((a, b) => a - b);
  return valores.map((valor) => ({ valor, rotulo: valor > 0 ? duracao(valor) : "Desligado" }));
}

type Diagnostico =
  | { passo: "parado" | "gravando" | "falhou" }
  | { passo: "pronto"; caminho: string };

function linhaDaVersao(atual: string, passo: Passo, ultima: number, veioDe: string | null): string {
  if (passo.tipo === "procurando") return "Consultando o repositório…";
  if (passo.tipo === "atualizado") return "Nada novo desde esta versão";
  if (passo.tipo === "falhou" && passo.ao === "verificar") {
    return `Não foi possível verificar: ${passo.motivo}`;
  }
  if (veioDe) return `Atualizado para a ${atual} · você estava na ${veioDe}`;
  const verificado = ultima > 0 ? `verificado ${quando(ultima)}` : "ainda não verificado";
  return `Você está na ${atual} · ${verificado}`;
}

function Novidade({
  nova,
  passo,
  aoAtualizar,
}: {
  nova: VersaoNova;
  passo: Passo;
  aoAtualizar: () => void;
}) {
  const baixando = passo.tipo === "baixando";
  const instalando = passo.tipo === "instalando";
  const preparando = passo.tipo === "preparando";
  const andando = baixando || instalando || preparando;
  const porcento = passo.tipo === "baixando" ? passo.porcento : null;
  const bytes = passo.tipo === "baixando" ? passo.bytes : 0;
  const indefinido = preparando || (baixando && porcento === null);
  const falhou = passo.tipo === "falhou" && passo.ao === "atualizar" ? passo.motivo : null;

  return (
    <section className="cartao novidade">
      <div className="cabeca">
        <div className="leitura">
          <div className="dispositivo">
            {nova.beta ? "Beta" : "Versão"} {nova.versao} disponível
          </div>
          <div className="rodape">
            Você está na <span className="mono">{nova.atual}</span>
          </div>
        </div>
        {!andando && (
          <button className="botao primario" onClick={aoAtualizar}>
            {falhou ? "Tentar de novo" : "Atualizar agora"}
          </button>
        )}
      </div>

      {falhou && (
        <p className="falha" role="status" aria-live="polite">
          {falhou}
        </p>
      )}

      {andando && (
        <div className="andamento">
          <div
            className={`trilho${indefinido ? " indefinido" : ""}`}
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={indefinido ? undefined : instalando ? 100 : (porcento ?? 0)}
            aria-label="Download da atualização"
          >
            <span
              style={
                indefinido ? undefined : { width: `${instalando ? 100 : (porcento ?? 0)}%` }
              }
            />
          </div>
          <div className="rodape" role="status" aria-live="polite">
            {andamento(passo, porcento, bytes)}
          </div>
        </div>
      )}

      <Notas texto={nova.notas} />
    </section>
  );
}

function andamento(passo: Passo, porcento: number | null, bytes: number): React.ReactNode {
  if (passo.tipo === "preparando") return "consultando a release publicada";
  if (passo.tipo === "instalando") return "instalando — o app reinicia sozinho";
  const quanto = porcento === null ? megabytes(bytes) : `${porcento}%`;
  return (
    <>
      baixando <span className="mono">{quanto}</span> — o pacote é verificado antes de rodar
    </>
  );
}

function megabytes(bytes: number): string {
  return `${decimal(bytes / 1_048_576)} MB`;
}

function Notas({ texto }: { texto: string | null }) {
  const blocos = emBlocos(texto);
  if (blocos.length === 0) return null;

  return (
    <div className="notas">
      {blocos.map((bloco, i) => {
        switch (bloco.tipo) {
          case "manchete":
            return (
              <p key={i} className="manchete">
                {comNegrito(bloco.texto)}
              </p>
            );
          case "paragrafo":
            return <p key={i}>{comNegrito(bloco.texto)}</p>;
          case "titulo":
            return <h3 key={i}>{bloco.texto}</h3>;
          default:
            return (
              <ul key={i}>
                {bloco.itens.map((item, j) => (
                  <li key={j}>{comNegrito(item)}</li>
                ))}
              </ul>
            );
        }
      })}
    </div>
  );
}

function comNegrito(texto: string): React.ReactNode[] {
  return texto
    .split(/\*\*(.+?)\*\*/)
    .map((parte, i) => (i % 2 === 1 ? <strong key={i}>{parte}</strong> : parte));
}

type Bloco =
  | { tipo: "manchete" | "paragrafo" | "titulo"; texto: string }
  | { tipo: "lista"; itens: string[] };

function emBlocos(texto: string | null): Bloco[] {
  const blocos: Bloco[] = [];
  let paragrafo: string[] = [];
  let lista: string[] | null = null;

  const fecharParagrafo = () => {
    if (paragrafo.length === 0) return;
    blocos.push({ tipo: blocos.length === 0 ? "manchete" : "paragrafo", texto: paragrafo.join(" ") });
    paragrafo = [];
  };

  for (const bruta of (texto ?? "").split(/\r?\n/)) {
    const linha = bruta.replace(/^\uFEFF/, "").trim();
    if (!linha) {
      fecharParagrafo();
      lista = null;
      continue;
    }
    if (/^kontro[\s\d.]*$/i.test(linha)) continue;

    const titulo = linha.match(/^#+\s*(.*)$/);
    if (titulo) {
      fecharParagrafo();
      lista = null;
      blocos.push({ tipo: "titulo", texto: titulo[1] });
      continue;
    }

    const marcador = linha.match(/^[-*·]\s+(.*)$/);
    if (marcador) {
      if (!lista) {
        if (paragrafo.length === 1) {
          blocos.push({ tipo: "titulo", texto: paragrafo[0] });
          paragrafo = [];
        } else {
          fecharParagrafo();
        }
        lista = [];
        blocos.push({ tipo: "lista", itens: lista });
      }
      lista.push(marcador[1]);
      continue;
    }

    if (lista && /^\s/.test(bruta)) {
      lista[lista.length - 1] = `${lista[lista.length - 1]} ${linha}`;
      continue;
    }

    lista = null;
    paragrafo.push(linha);
  }

  fecharParagrafo();
  return blocos;
}
function textoDoDiagnostico(diagnostico: Diagnostico): React.ReactNode {
  switch (diagnostico.passo) {
    case "gravando":
      return "Perguntando a cada fonte o que ela sabe da carga…";
    case "pronto":
      return (
        <>
          Salvo em <code className="caminho">{diagnostico.caminho}</code>. Anexe ao relatar um
          problema.
        </>
      );
    case "falhou":
      return "Não deu para gravar o arquivo.";
    default:
      return "Grava o que o app enxerga de cada fonte de carga: Bluetooth, HID, XInput e o que o Windows guarda. Inclui o nome do programa em primeiro plano na hora do clique.";
  }
}

function SeletorDeTema({
  escolhido,
  aoEscolher,
}: {
  escolhido: Theme;
  aoEscolher: (tema: Theme) => void;
}) {
  const amostras = useRef<Partial<Record<Theme, HTMLButtonElement | null>>>({});

  const aoTeclar = (evento: React.KeyboardEvent) => {
    const passo = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[evento.key];
    if (!passo) return;
    evento.preventDefault();
    const i = TEMAS.findIndex((t) => t.id === escolhido);
    const proximo = TEMAS[(i + passo + TEMAS.length) % TEMAS.length].id;
    aoEscolher(proximo);
    amostras.current[proximo]?.focus();
  };

  return (
    <div className="temas" role="radiogroup" aria-label="Tema" onKeyDown={aoTeclar}>
      {TEMAS.map((t) => {
        const escolhida = escolhido === t.id;
        return (
          <button
            key={t.id}
            ref={(el) => {
              amostras.current[t.id] = el;
            }}
            role="radio"
            aria-checked={escolhida}
            tabIndex={escolhida ? 0 : -1}
            className={`amostra-de-tema${escolhida ? " escolhida" : ""}`}
            style={
              {
                "--amostra-chao": t.chao,
                "--amostra-cor": t.realce,
                "--amostra-texto": t.texto,
              } as React.CSSProperties
            }
            onClick={() => aoEscolher(t.id)}
          >
            <span className="caixa" aria-hidden="true">
              <span className="pingo" />
              <span className="traco" />
            </span>
            <span className="nome">{t.rotulo}</span>
          </button>
        );
      })}
    </div>
  );
}

const PRAZO_DA_DICA_MS = 2000;

function descricaoDoAtalho(base: string, recusa: Recusa | undefined) {
  if (!recusa) return { texto: base, erro: false };
  if (recusa.motivo === "Invalida") return { texto: "O Windows não aceita essa combinação.", erro: true };
  return { texto: "Outro programa já usa essa combinação. Escolha outra.", erro: true };
}

function LinhaDeAtalho({
  titulo,
  base,
  recusa,
  combinacao,
  padrao,
  outra,
  nomeDaOutra,
  desabilitada,
  ativa,
  aoTrocar,
}: {
  titulo: string;
  base: string;
  recusa: Recusa | undefined;
  combinacao: string;
  padrao: string;
  outra: string;
  nomeDaOutra: string;
  desabilitada: boolean;
  ativa: boolean;
  aoTrocar: (combinacao: string) => void;
}) {
  const { texto, erro } = descricaoDoAtalho(base, recusa);
  return (
    <Linha titulo={titulo} descricao={texto} erro={erro} desabilitada={desabilitada}>
      {combinacao !== padrao && (
        <BotaoDaLinha className="botao miudo padrao-do-atalho" onClick={() => aoTrocar(padrao)}>
          Padrão
        </BotaoDaLinha>
      )}
      <Captura
        combinacao={combinacao}
        outra={outra}
        nomeDaOutra={nomeDaOutra}
        recusada={erro}
        ativa={ativa}
        aoTrocar={aoTrocar}
      />
    </Linha>
  );
}

function Captura({
  combinacao,
  outra,
  nomeDaOutra,
  recusada,
  aoTrocar,
  ativa,
}: {
  combinacao: string;
  outra: string;
  nomeDaOutra: string;
  recusada: boolean;
  aoTrocar: (combinacao: string) => void;
  ativa: boolean;
}) {
  const linha = useLinha();
  const idDoValor = useId();
  const nome = useNomeDoControle(idDoValor);
  const [ouvindo, setOuvindo] = useState(false);
  const [dica, setDica] = useState<string | null>(null);
  const botao = useRef<HTMLButtonElement>(null);
  const gravou = useRef(false);

  useEffect(() => {
    if (!ativa) setOuvindo(false);
  }, [ativa]);

  useEffect(() => {
    if (!ouvindo) return;
    gravou.current = false;
    void invoke("pausar_atalhos", { pausar: true });
    return () => {
      setDica(null);
      if (!gravou.current) void invoke("pausar_atalhos", { pausar: false });
    };
  }, [ouvindo]);

  useEffect(() => {
    if (!dica) return;
    const apagar = window.setTimeout(() => setDica(null), PRAZO_DA_DICA_MS);
    return () => window.clearTimeout(apagar);
  }, [dica]);

  useEffect(() => {
    if (!ouvindo || !ativa) return;

    const aoTeclar = (evento: KeyboardEvent) => {
      if (evento.key === "Tab") {
        setOuvindo(false);
        return;
      }

      evento.preventDefault();
      evento.stopPropagation();

      if (evento.key === "Escape") {
        setOuvindo(false);
        return;
      }

      const nova = lerCombinacao(evento);
      if (!nova) {
        if (!MODIFICADORES.includes(evento.key)) setDica("Junte Ctrl, Alt, Shift ou Win");
        return;
      }
      if (nova === outra) {
        setDica(`Já é o atalho de ${nomeDaOutra}`);
        return;
      }

      gravou.current = true;
      setOuvindo(false);
      aoTrocar(nova);
    };

    const largar = () => setOuvindo(false);
    const aoApontar = (evento: PointerEvent) => {
      if (!botao.current?.contains(evento.target as Node)) setOuvindo(false);
    };

    window.addEventListener("keydown", aoTeclar, true);
    window.addEventListener("blur", largar);
    document.addEventListener("pointerdown", aoApontar, true);
    return () => {
      window.removeEventListener("keydown", aoTeclar, true);
      window.removeEventListener("blur", largar);
      document.removeEventListener("pointerdown", aoApontar, true);
    };
  }, [ouvindo, ativa, aoTrocar, outra, nomeDaOutra]);

  const classe = ["captura", ouvindo && "ouvindo", recusada && !ouvindo && "recusada"]
    .filter(Boolean)
    .join(" ");

  return (
    <button
      ref={botao}
      className={classe}
      id={idDoValor}
      disabled={linha?.desabilitada}
      {...nome}
      onClick={() => setOuvindo(!ouvindo)}
    >
      {ouvindo ? (
        <span className="pedindo" role="status">
          {dica ?? "Pressione a combinação · Esc cancela"}
        </span>
      ) : (
        <Teclas combinacao={combinacao} />
      )}
    </button>
  );
}

function lerCombinacao(evento: KeyboardEvent): string | null {
  if (MODIFICADORES.includes(evento.key) || !evento.code) return null;

  const partes: string[] = [];
  if (evento.ctrlKey) partes.push("Ctrl");
  if (evento.altKey) partes.push("Alt");
  if (evento.shiftKey) partes.push("Shift");
  if (evento.metaKey) partes.push("Super");
  if (partes.length === 0) return null;

  partes.push(evento.code);
  return partes.join("+");
}

interface Tela {
  largura: number;
  altura: number;
  principal: boolean;
}

function BotaoDaLinha({
  className,
  onClick,
  children,
}: {
  className: string;
  onClick: () => void;
  children: React.ReactNode;
}) {
  const linha = useLinha();
  return (
    <button
      className={className}
      disabled={linha?.desabilitada}
      aria-describedby={linha?.descricao}
      onClick={onClick}
    >
      {children}
    </button>
  );
}
