import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

import { Anel } from "../componentes/Anel";
import { BotaoLerAgora } from "../componentes/BotaoLerAgora";
import { AVISO_DO_ESQUECER, ConfirmarEsquecer } from "../componentes/ConfirmarEsquecer";
import { Glifo } from "../componentes/Glifo";
import { Historico } from "../componentes/Historico";
import { Leitura } from "../componentes/Leitura";
import { ListaDeControles } from "../componentes/ListaDeControles";
import { Saude } from "../componentes/Saude";
import type { Saude as DadosDeSaude } from "../componentes/Saude";
import { Sessoes, rotuloDaSessao } from "../componentes/Sessoes";
import {
  Amostra,
  Estado,
  Guia as DadosDoGuia,
  Sessao,
  corDoAnel,
  useAoMudarOHistorico,
  useEstado,
  useLimiares,
} from "../estado";
import { duracao, rotuloDoAnel, taxa } from "../formato";

interface DoControle {
  serie: Amostra[];
  sessoes: Sessao[];
  saude: DadosDeSaude | null;
}

const VAZIO: DoControle = { serie: [], sessoes: [], saude: null };

export function Resumo({ aoAbrirDiario }: { aoAbrirDiario: () => void }) {
  const estado = useEstado();
  const limiares = useLimiares();
  const [{ serie, sessoes, saude }, setDoControle] = useState<DoControle>(VAZIO);
  const [escolhida, escolher] = useState<{ chave: string; inicio: number } | null>(null);
  const cartaoDoGrafico = useRef<HTMLElement>(null);

  useAoMudarOHistorico(() => {
    invoke<DoControle>("resumo_do_controle").then(setDoControle).catch(() => {});
  }, [estado?.chave, estado?.via, estado?.lidoEm]);

  useEffect(() => escolher(null), [estado?.chave]);

  if (!estado) return null;

  const sessao =
    escolhida?.chave === estado.chave
      ? sessoes.find((s) => s.inicio === escolhida.inicio)
      : undefined;

  return (
    <>
      <section
        className={estado.leituraAntiga ? "cartao estado antiga" : "cartao estado"}
        aria-live="polite"
        style={{ "--cor-do-estado": corDoAnel(estado, limiares) } as React.CSSProperties}
      >
        <Anel
          valor={estado.preenchimento}
          cor={corDoAnel(estado, limiares)}
          espessura={30}
          tamanho={96}
          girando={estado.girando}
          marcas={estado.temNumero ? limiares : null}
          rotulo={rotuloDoAnel(estado, limiares)}
        >
          {estado.temNumero ? (
            <span className="numero grande">{estado.percentual}%</span>
          ) : (
            <Glifo tamanho={36} cor="var(--text-secondary)" />
          )}
        </Anel>

        <div className="coluna">
          <Leitura
            estado={estado}
            comAutonomia={false}
            renomeavel={estado.quantosConhecidos < 2}
          />
          {estado.guia && <Guia key={estado.guia.chave} guia={estado.guia} />}
          <Indicadores estado={estado} cargaCheiaMinutos={saude?.cargaCheiaMinutos ?? null} />
        </div>

        <div className="acoes-do-estado">
          <BotaoLerAgora estado={estado} className="botao primario" />
          {estado.quantosConhecidos === 1 && estado.via === "Desligado" && (
            <Esquecer chave={estado.chave} />
          )}
        </div>
      </section>

      {estado.quantosConhecidos >= 2 && <ListaDeControles principal={estado.chave} sempre />}

      <div className="atividade-do-controle">
        <section className="cartao" ref={cartaoDoGrafico}>
          <Historico
            serie={serie}
            trocadaEm={saude?.trocadaEm}
            janela={
              sessao
                ? { inicio: sessao.inicio, fim: sessao.fim, titulo: rotuloDaSessao(sessao) }
                : null
            }
            autonomiaMinutos={estado.autonomiaMinutos}
            aoSairDaJanela={() => escolher(null)}
          />
          <Saude saude={saude} />
        </section>

        <section className="cartao">
          <Sessoes
            sessoes={sessoes}
            escolhida={sessao?.inicio}
            aoEscolher={(s) => {
              const abrindo = sessao?.inicio !== s.inicio;
              escolher(abrindo ? { chave: estado.chave, inicio: s.inicio } : null);
              if (abrindo) {
                cartaoDoGrafico.current?.scrollIntoView({ block: "nearest", behavior: "smooth" });
              }
            }}
            aoAbrirDiario={aoAbrirDiario}
          />
        </section>
      </div>
    </>
  );
}

function Guia({ guia }: { guia: DadosDoGuia }) {
  const [falhou, setFalhou] = useState(false);
  return (
    <div className="guia">
      <p>{guia.texto}</p>
      {guia.link && (
        <button
          className="botao fantasma miudo"
          title={guia.link}
          onClick={() => {
            setFalhou(false);
            invoke("abrir_guia", { chave: guia.chave }).catch(() => setFalhou(true));
          }}
        >
          Abrir o site do fabricante
        </button>
      )}
      {falhou && (
        <span className="guia-falha" role="status">
          Não deu para abrir o navegador.
        </span>
      )}
    </div>
  );
}

function Indicadores({
  estado,
  cargaCheiaMinutos,
}: {
  estado: Estado;
  cargaCheiaMinutos: number | null;
}) {
  const blocos = [
    estado.autonomiaMinutos !== null && {
      numero: `~${duracao(estado.autonomiaMinutos)}`,
      rotulo: "restam de jogo",
    },
    cargaCheiaMinutos !== null && { numero: duracao(cargaCheiaMinutos), rotulo: "por carga cheia" },
    estado.consumoPorHora !== null && { numero: taxa(estado.consumoPorHora), rotulo: "de consumo" },
  ].filter((b): b is { numero: string; rotulo: string } => !!b);

  if (blocos.length === 0) return null;
  return (
    <div className="indicadores">
      {blocos.map((b) => (
        <div className="indicador" key={b.rotulo}>
          <span className="indicador-numero">{b.numero}</span>
          <span className="indicador-rotulo">{b.rotulo}</span>
        </div>
      ))}
    </div>
  );
}

function Esquecer({ chave }: { chave: string }) {
  const [confirmando, setConfirmando] = useState(false);
  const botao = useRef<HTMLButtonElement>(null);
  if (!confirmando) {
    return (
      <button ref={botao} className="botao fantasma" onClick={() => setConfirmando(true)}>
        Esquecer
      </button>
    );
  }
  return (
    <>
      <p className="aviso-do-esquecer">{AVISO_DO_ESQUECER}</p>
      <ConfirmarEsquecer
        chave={chave}
        aoCancelar={(voltarOFoco) => {
          setConfirmando(false);
          if (voltarOFoco) requestAnimationFrame(() => botao.current?.focus());
        }}
      />
    </>
  );
}
