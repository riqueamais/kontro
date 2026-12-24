import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

import { salvar as salvarAjustes } from "../ajustes";
import { Estado, Limiares, corDoAnel, useConfig, useControles, useLimiares } from "../estado";
import { ligacao } from "../formato";
import { Anel } from "./Anel";
import { AVISO_DO_ESQUECER, ConfirmarEsquecer } from "./ConfirmarEsquecer";
import { Glifo } from "./Glifo";
import "./lista.css";

export function ListaDeControles({
  principal,
  sempre = false,
}: {
  principal: string;
  sempre?: boolean;
}) {
  const controles = useControles();
  const limiares = useLimiares();
  const [editando, setEditando] = useState<string | null>(null);
  const [falhou, setFalhou] = useState(false);
  const fixado = useConfig()?.PinnedController;
  const titulo = useRef<HTMLDivElement>(null);

  const fixar = (chave: string) => {
    setFalhou(false);
    salvarAjustes({ PinnedController: chave === fixado ? "" : chave }).catch(() =>
      setFalhou(true),
    );
  };

  if (controles.length < (sempre ? 1 : 2)) return null;
  return (
    <div className={`lista${sempre ? " solta" : ""}`}>
      <div className="lista-titulo" ref={titulo} tabIndex={-1}>
        Seus controles
      </div>
      {controles.map((c) => (
        <Linha
          key={c.chave}
          controle={c}
          limiares={limiares}
          principal={c.chave === principal}
          fixado={c.chave === fixado}
          aoFixar={controles.length > 1 ? () => fixar(c.chave) : undefined}
          compacta={!sempre}
          editando={editando === c.chave}
          aoEditar={() => setEditando(c.chave)}
          aoSair={() => setEditando(null)}
          aoEsquecer={() => titulo.current?.focus()}
        />
      ))}
      {falhou && (
        <div className="lista-falha" role="status">
          Não foi possível trocar o controle da bandeja.
        </div>
      )}
    </div>
  );
}
function Linha({
  controle,
  limiares,
  principal,
  fixado,
  aoFixar,
  compacta,
  editando,
  aoEditar,
  aoSair,
  aoEsquecer,
}: {
  controle: Estado;
  limiares: Limiares;
  principal: boolean;
  fixado: boolean;
  aoFixar?: () => void;
  compacta: boolean;
  editando: boolean;
  aoEditar: () => void;
  aoSair: () => void;
  aoEsquecer: () => void;
}) {
  const campo = useRef<HTMLInputElement>(null);
  const nome = useRef<HTMLButtonElement>(null);
  const esquecer = useRef<HTMLButtonElement>(null);
  const sair = (voltarOFoco = true) => {
    aoSair();
    if (voltarOFoco) requestAnimationFrame(() => nome.current?.focus());
  };
  const [confirmando, setConfirmando] = useState(false);
  const cancelar = (voltarOFoco = true) => {
    setConfirmando(false);
    if (voltarOFoco) requestAnimationFrame(() => esquecer.current?.focus());
  };
  useEffect(() => {
    if (editando) {
      campo.current?.focus();
      campo.current?.select();
    }
  }, [editando]);
  const salvar = (voltarOFoco = true) => {
    const nome = campo.current?.value ?? "";
    if (nome !== controle.nome) {
      void invoke("renomear_controle", { chave: controle.chave, nome });
    }
    sair(voltarOFoco);
  };
  const selo = fixado ? (principal ? "fixo na bandeja" : "fixo") : principal ? "na bandeja" : null;
  const removivel = !compacta && controle.via === "Desligado";
  return (
    <div
      className={["item", principal && "principal", confirmando && "confirmando"]
        .filter(Boolean)
        .join(" ")}
    >
      <Anel
        valor={controle.preenchimento}
        cor={corDoAnel(controle, limiares)}
        espessura={70}
        tamanho={26}
        girando={controle.girando}
      >
        <Glifo tamanho={11} cor="var(--text-secondary)" />
      </Anel>
      <div className="item-texto">
        {editando ? (
          <input
            ref={campo}
            className="renomear"
            defaultValue={controle.nome}
            maxLength={40}
            placeholder="Nome do controle"
            aria-label="Nome do controle"
            onBlur={() => salvar(false)}
            onKeyDown={(e) => {
              if (e.key === "Enter") salvar();
              if (e.key === "Escape") {
                e.preventDefault();
                sair();
              }
            }}
          />
        ) : (
          <span className="item-cabeca">
            <button
              ref={nome}
              className="item-nome"
              aria-label={`Renomear ${controle.nome}`}
              onClick={aoEditar}
            >
              <span className="item-nome-texto">{controle.nome}</span>
              <svg className="lapis" width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
                <path
                  d="M8.2 1.8 10.2 3.8 4 10H2V8Z"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.2"
                  strokeLinejoin="round"
                />
              </svg>
            </button>
            {selo && !compacta && <span className="item-selo">{selo}</span>}
          </span>
        )}
        <div className="item-estado">
          {confirmando
            ? AVISO_DO_ESQUECER
            : (selo && compacta ? `${selo} · ` : "") + descrever(controle)}
        </div>
      </div>
      {removivel &&
        (confirmando ? (
          <ConfirmarEsquecer
            chave={controle.chave}
            aoCancelar={cancelar}
            aoConfirmar={aoEsquecer}
          />
        ) : (
          <button
            ref={esquecer}
            className="esquecer"
            aria-label="Esquecer este controle"
            onClick={() => setConfirmando(true)}
          >
            <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
              <path
                d="M2 3.2h8M4.6 3.2V2h2.8v1.2M3.2 3.2l.5 6.8h4.6l.5-6.8"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </button>
        ))}
      {aoFixar && !confirmando && (
        <button
          className="fixar"
          aria-label={`Fixar ${controle.nome} na bandeja`}
          aria-pressed={fixado}
          title={fixado ? "Soltar da bandeja" : "Fixar na bandeja"}
          onClick={aoFixar}
        >
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <path
              d="M5.4 2h5.2l-.7 4.3 2.3 2.5H3.8l2.3-2.5Z"
              className="cabeca-do-alfinete"
              stroke="currentColor"
              strokeWidth="1.3"
              strokeLinejoin="round"
            />
            <path d="M8 8.8V14" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
          </svg>
        </button>
      )}
    </div>
  );
}

function descrever(controle: Estado): string {
  if (controle.via === "Desligado") {
    return controle.preenchimento !== null
      ? `desconectado · ${controle.textoDaCarga} na última leitura`
      : "desconectado";
  }
  if (controle.conectadoSemCarga) return ligacao(controle);
  return `${controle.textoDaCarga} · ${ligacao(controle)}`;
}
