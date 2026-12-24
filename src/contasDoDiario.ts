import type { Amostra, Sessao } from "./estado";
import { duracao, minutosDaSessao, taxaMedida } from "./formato";

export const DIAS = 30;
export const SESSOES_PARA_ENTRAR_NO_RANKING = 3;

export interface Dia {
  quando: number;
  minutos: number;
  menorCarga: number | null;
  jogos: string[];
}

export interface Faminto {
  jogo: string;
  porHora: number;
  sessoes: number;
  minutos: number;
}

export interface Numero {
  valor: string;
  rotulo: string;
}

interface Parte {
  dia: number;
  ms: number;
}

function meiaNoite(ms: number, diasDepois = 0): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + diasDepois).getTime();
}

export function partirNaMeiaNoite(inicio: number, fim: number): Parte[] {
  const partes: Parte[] = [];
  let de = inicio;
  while (de < fim) {
    const ate = Math.min(fim, meiaNoite(de, 1));
    partes.push({ dia: meiaNoite(de), ms: ate - de });
    de = ate;
  }
  return partes;
}

export function porDia(sessoes: Sessao[], serie: Amostra[], agora = Date.now()): Dia[] {
  const contas = new Map<number, { ms: number; menorCarga: number | null; jogos: string[] }>();
  for (let i = DIAS - 1; i >= 0; i--) {
    contas.set(meiaNoite(agora, -i), { ms: 0, menorCarga: null, jogos: [] });
  }

  for (const s of sessoes) {
    for (const { dia, ms } of partirNaMeiaNoite(s.inicio, s.fim)) {
      const conta = contas.get(dia);
      if (!conta) continue;
      conta.ms += ms;
      if (s.jogo && !conta.jogos.includes(s.jogo)) conta.jogos.push(s.jogo);
    }
  }

  for (const a of serie) {
    if (a.via === "Desligado") continue;
    const conta = contas.get(meiaNoite(a.t));
    if (!conta || !sessoes.some((s) => a.t >= s.inicio && a.t <= s.fim)) continue;
    conta.menorCarga = conta.menorCarga === null ? a.p : Math.min(conta.menorCarga, a.p);
  }

  return [...contas].map(([quando, { ms, menorCarga, jogos }]) => {
    const minutos = Math.round(ms / 60_000);
    return minutos > 0
      ? { quando, minutos, menorCarga, jogos }
      : { quando, minutos: 0, menorCarga: null, jogos: [] };
  });
}

export function porJogo(sessoes: Sessao[]): Faminto[] {
  const contas = new Map<string, { gastou: number; minutos: number; sessoes: number }>();

  for (const s of sessoes) {
    const minutos = minutosDaSessao(s);
    if (!s.jogo || taxaMedida(s.de, s.ate, minutos) === null) continue;

    const atual = contas.get(s.jogo) ?? { gastou: 0, minutos: 0, sessoes: 0 };
    atual.gastou += s.de - s.ate;
    atual.minutos += minutos;
    atual.sessoes += 1;
    contas.set(s.jogo, atual);
  }

  return [...contas.entries()]
    .map(([jogo, c]) => ({
      jogo,
      porHora: (c.gastou * 60) / c.minutos,
      sessoes: c.sessoes,
      minutos: c.minutos,
    }))
    .sort((a, b) => b.porHora - a.porHora);
}

export function jaMedido(f: Faminto): boolean {
  return f.sessoes >= SESSOES_PARA_ENTRAR_NO_RANKING;
}

export function numerosDoMes(dias: Dia[], sessoes: Sessao[]): Numero[] {
  const dentro = sessoes.filter((s) => s.fim > dias[0].quando);
  const diasDeUso = dias.filter((d) => d.minutos > 0).length;
  const maisLonga = dentro.reduce((maior, s) => Math.max(maior, minutosDaSessao(s)), 0);
  return [
    { valor: `${diasDeUso} de ${DIAS}`, rotulo: "dias de uso" },
    { valor: duracao(maisLonga), rotulo: "sessão mais longa" },
    { valor: String(dentro.length), rotulo: dentro.length === 1 ? "sessão" : "sessões" },
  ];
}
