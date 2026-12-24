import { invoke } from "@tauri-apps/api/core";

import { Config, OverlayMode } from "./estado";

export const MODOS: Record<OverlayMode, string> = {
  Desligada: "Desligada",
  EmJogo: "Só em jogo",
  Sempre: "Sempre visível",
};

export const ORDEM_DOS_MODOS = ["Desligada", "EmJogo", "Sempre"] as const;

export const LIMIARES_DE_AVISO = [40, 30, 25, 20, 15, 10] as const;
export const LIMIARES_CRITICOS = [20, 15, 10, 5] as const;

export const MINUTOS_DE_AVISO = [0, 30, 60, 120, 180] as const;

export const ATALHO_DA_PILULA = "Ctrl+Shift+KeyK";
export const ATALHO_DE_MOVER = "Ctrl+Shift+KeyM";

export function ciclar<T extends string | number>(
  atual: T,
  opcoes: readonly T[],
  sentido: 1 | -1 = 1,
): T {
  const i = opcoes.indexOf(atual);
  return i < 0 ? opcoes[0] : opcoes[(i + sentido + opcoes.length) % opcoes.length];
}

export interface Salvo {
  config: Config;
  recusadas: string[];
}

let gravacaoAnterior: Promise<unknown> = Promise.resolve();

export function salvar(mudanca: Partial<Config>): Promise<Salvo> {
  const gravacao = gravacaoAnterior.then(async () => {
    const atual = await invoke<Config>("configuracoes");
    return invoke<Salvo>("salvar_configuracoes", { novas: { ...atual, ...mudanca } });
  });
  gravacaoAnterior = gravacao.catch(() => {});
  return gravacao;
}
