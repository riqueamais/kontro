import { Estado, Limiares, Sessao, faixaDaCarga } from "./estado";

export function hora(quando: Date): string {
  return quando.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
}

export function diaEMes(quando: Date): string {
  return quando.toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit" });
}

export function diasAtras(quando: Date): number {
  const meiaNoite = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  return Math.round((meiaNoite(new Date()) - meiaNoite(quando)) / 86_400_000);
}

export function dia(ms: number): string {
  const quando = new Date(ms);
  switch (diasAtras(quando)) {
    case 0:
      return "hoje";
    case 1:
      return "ontem";
    case -1:
      return "amanhã";
    default:
      return diaEMes(quando);
  }
}

export function quando(ms: number): string {
  return `${dia(ms)} às ${hora(new Date(ms))}`;
}

export function decimal(n: number): string {
  return n.toFixed(1).replace(".", ",");
}

export function taxa(porHora: number): string {
  return `${decimal(porHora)} %/h`;
}

export const MINUTOS_PARA_MEDIR_TAXA = 20;

export function taxaMedida(de: number, ate: number, minutos: number): number | null {
  const gastou = de - ate;
  if (gastou <= 0 || minutos < MINUTOS_PARA_MEDIR_TAXA) return null;
  return (gastou * 60) / minutos;
}

export function minutosDaSessao(s: Sessao): number {
  return Math.round((s.fim - s.inicio) / 60_000);
}

export function duracao(minutos: number): string {
  if (minutos < 60) return `${minutos} min`;

  const h = Math.floor(minutos / 60);
  const m = minutos % 60;
  return m > 0 ? `${h} h ${m} min` : `${h} h`;
}

export interface Rodape {
  texto: string;
  hora: string | null;
}

export function quandoLeu(estado: Estado): Rodape {
  if (estado.procurando) return { texto: "", hora: null };
  if (!estado.lidoEm) return { texto: "sem leitura ainda", hora: null };

  const lido = new Date(estado.lidoEm);
  const abertura = estado.leituraAntiga ? "última leitura" : "atualizado";
  const dias = diasAtras(lido);
  const ponte = dias === 0 ? "às" : dias === 1 ? "ontem às" : `em ${diaEMes(lido)}, às`;
  return { texto: `${abertura} ${ponte}`, hora: hora(lido) };
}

export function detalhe(estado: Estado, comAutonomia = true, limiares?: Limiares): string {
  const texto = detalheSemFaixa(estado, comAutonomia);
  if (!limiares || !estado.temNumero || estado.via === "Desligado") return texto;
  return `${faixaDaCarga(estado, limiares)} · ${texto}`;
}

export function rotuloDoAnel(estado: Estado, limiares: Limiares): string {
  if (!estado.temNumero) return detalhe(estado) || estado.titulo;
  return `${estado.textoDaCarga}, ${faixaDaCarga(estado, limiares)}. Avisa em ${limiares.aviso}%, insiste em ${limiares.critico}%`;
}

export function ligacao(estado: Estado): string {
  return estado.via === "Cabo" && estado.carregando ? "carregando no cabo" : estado.textoDaLigacao;
}

function conectadoSemLeitura(estado: Estado): string {
  if (estado.caboIncerto) {
    return estado.temLeitor
      ? "Ligado por USB, ainda sem leitura da carga"
      : "Ligado por USB, este controle não informa a carga";
  }
  if (estado.via === "Cabo") {
    const abertura = estado.carregando ? "Carregando no cabo" : "No cabo";
    return `${abertura}, sem informar a carga`;
  }
  const por = estado.via === "Bluetooth" ? "por Bluetooth" : "sem fio";
  return `Conectado ${por}, sem leitura da carga`;
}

function detalheSemFaixa(estado: Estado, comAutonomia: boolean): string {
  if (estado.procurando) return "";
  if (estado.via === "Desligado") {
    return estado.quantosConhecidos === 0
      ? "Ligue um controle por Bluetooth ou pelo cabo"
      : estado.nome;
  }
  if (estado.conectadoSemCarga) {
    return conectadoSemLeitura(estado);
  }
  if (estado.precisao === "Aproximada") {
    return `${estado.textoDaCarga} · sem percentual neste controle`;
  }
  return (comAutonomia && estado.autonomia) || ligacao(estado);
}
