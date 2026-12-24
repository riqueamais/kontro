import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef } from "react";

import "./confirmar.css";

export const AVISO_DO_ESQUECER = "Apaga também o histórico e as sessões deste controle.";

export function ConfirmarEsquecer({
  chave,
  aoCancelar,
  aoConfirmar,
}: {
  chave: string;
  aoCancelar: (voltarOFoco: boolean) => void;
  aoConfirmar?: () => void;
}) {
  const confirmar = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    confirmar.current?.focus();
  }, []);

  return (
    <div
      className="confirmar"
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        aoCancelar(true);
      }}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) aoCancelar(false);
      }}
    >
      <button
        ref={confirmar}
        className="botao perigo"
        aria-description={AVISO_DO_ESQUECER}
        onClick={() => {
          aoConfirmar?.();
          void invoke("esquecer_controle", { chave });
        }}
      >
        Esquecer
      </button>
      <button className="botao" onClick={() => aoCancelar(true)}>
        Cancelar
      </button>
    </div>
  );
}
