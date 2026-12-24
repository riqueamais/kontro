import { useState } from "react";

import { Sessao } from "../estado";
import { duracao, minutosDaSessao, quando, taxa, taxaMedida } from "../formato";
import { IconeDoJogo } from "./IconeDoJogo";
import "./sessoes.css";

const QUANTAS_DE_CADA_VEZ = 5;
const MINUTOS_PARA_VIRAR_SESSAO = 10;

export function Sessoes({
  sessoes,
  escolhida,
  aoEscolher,
  aoAbrirDiario,
}: {
  sessoes: Sessao[];
  escolhida?: number | null;
  aoEscolher?: (s: Sessao) => void;
  aoAbrirDiario: () => void;
}) {
  const [quantas, setQuantas] = useState(QUANTAS_DE_CADA_VEZ);

  return (
    <div className="sessoes">
      <div className="sessoes-titulo">
        <span>Últimas sessões</span>
        {sessoes.length > 0 && (
          <span className="sessoes-contagem">
            {Math.min(quantas, sessoes.length)} de {sessoes.length}
          </span>
        )}
      </div>

      {sessoes.length === 0 && (
        <div className="sessoes-vazio">
          A primeira sessão aparece depois de {MINUTOS_PARA_VIRAR_SESSAO} min com o controle
          ligado.
        </div>
      )}

      {sessoes.slice(0, quantas).map((s) => {
        const minutos = minutosDaSessao(s);
        const porHora = taxaMedida(s.de, s.ate, minutos);
        const aberta = escolhida === s.inicio;
        return (
          <button
            className={`sessao${aberta ? " escolhida" : ""}`}
            key={s.inicio}
            aria-pressed={aberta}
            onClick={() => aoEscolher?.(s)}
          >
            <IconeDoJogo jogo={s.jogo} />

            <span className="sessao-texto">
              <span className="sessao-titulo">{s.jogo ?? quando(s.inicio)}</span>
              <span className="sessao-quando">
                {s.jogo && `${quando(s.inicio)} · `}
                {duracao(minutos)}
              </span>
            </span>

            <span className="sessao-numeros">
              <span className={`sessao-carga${s.ate < s.de ? " gastou" : ""}`}>{gasto(s)}</span>
              {porHora !== null && <span className="sessao-taxa">{taxa(porHora)}</span>}
            </span>
          </button>
        );
      })}

      <div className="sessoes-rodape">
        {sessoes.length > quantas && (
          <button
            className="botao fantasma"
            onClick={() => setQuantas((n) => n + QUANTAS_DE_CADA_VEZ)}
          >
            Mostrar mais {Math.min(QUANTAS_DE_CADA_VEZ, sessoes.length - quantas)}
          </button>
        )}
        <button className="botao fantasma" onClick={aoAbrirDiario}>
          Abrir Diário
        </button>
      </div>
    </div>
  );
}

function gasto(s: Sessao): string {
  const delta = s.ate - s.de;
  if (delta === 0) return "0%";
  return `${delta > 0 ? "+" : "−"}${Math.abs(delta)}%`;
}

export function rotuloDaSessao(s: Sessao): string {
  return s.jogo ?? quando(s.inicio);
}
