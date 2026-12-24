import { diaEMes, taxa } from "../formato";
import "./saude.css";

export interface Saude {
  estado: "medindo" | "estavel" | "piorando" | "melhorando";
  dias: number;
  consumoRecente: number | null;
  consumoAntes: number | null;
  variacao: number | null;
  trocadaEm: number | null;
  cargaCheiaMinutos: number | null;
}

const DIAS_PARA_COMPARAR = 14;

export function Saude({ saude }: { saude: Saude | null }) {
  if (!saude) return null;

  return (
    <div className={`saude ${saude.estado}`}>
      <div className="veredito">{titulo(saude)}</div>
      <div className="explica">{detalhe(saude)}</div>
      {saude.estado === "medindo" && (
        <div className="trilho" aria-hidden="true">
          <span
            style={{ width: `${Math.min(100, (saude.dias / DIAS_PARA_COMPARAR) * 100)}%` }}
          />
        </div>
      )}
    </div>
  );
}

function titulo(s: Saude): string {
  switch (s.estado) {
    case "piorando":
      return `Consumo subiu ${Math.abs(s.variacao ?? 0)}%`;
    case "melhorando":
      return `Consumo caiu ${Math.abs(s.variacao ?? 0)}%`;
    case "estavel":
      return "Consumo estável";
    default:
      return s.trocadaEm ? "Bateria nova" : "Ainda medindo";
  }
}

function detalhe(s: Saude): string {
  if (s.estado === "medindo") {
    const faltam = Math.max(0, DIAS_PARA_COMPARAR - s.dias);
    const desde = s.trocadaEm
      ? `Contando desde a troca, em ${diaEMes(new Date(s.trocadaEm))}. `
      : "";

    if (s.dias === 0) return `${desde}São necessárias duas semanas de uso para comparar.`;
    if (faltam > 0) {
      return `${desde}${s.dias} ${s.dias === 1 ? "dia" : "dias"} de histórico. Faltam ${faltam} ${faltam === 1 ? "dia" : "dias"} para comparar.`;
    }
    return `${desde}Ainda não houve descarga suficiente nas duas semanas para comparar.`;
  }

  const base = `${taxa(s.consumoRecente ?? 0)} nos últimos 7 dias, contra ${taxa(s.consumoAntes ?? 0)} antes disso.`;
  if (s.estado === "estavel") return base;
  return `${base} A medida não diz se mudou o uso ou a bateria.`;
}
