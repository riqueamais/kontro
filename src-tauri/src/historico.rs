use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::caminhos::Carga;
use crate::jogo::Jogo;
use crate::modelo::Via;
use crate::{caminhos, jogo, tempo};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AmostraEmDisco {
    #[serde(rename = "T")]
    t: String,
    #[serde(rename = "P")]
    p: i32,
    #[serde(rename = "V", default, skip_serializing_if = "Option::is_none")]
    v: Option<Via>,
    #[serde(rename = "J", default, skip_serializing_if = "Option::is_none")]
    j: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JogoSalvo {
    #[serde(rename = "N")]
    pub nome: String,
    #[serde(rename = "C")]
    pub caminho: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PartidaEmDisco {
    #[serde(rename = "I")]
    inicio: String,
    #[serde(rename = "F")]
    fim: String,
    #[serde(rename = "J")]
    jogo: u16,
    #[serde(rename = "T", default, skip_serializing_if = "Option::is_none")]
    tela: Option<i32>,
}

type Aberto = (
    Vec<JogoSalvo>,
    Vec<PartidaEmDisco>,
    HashMap<String, Vec<AmostraEmDisco>>,
    HashMap<String, String>,
);

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum EmDisco {
    ComJogos {
        jogos: Vec<JogoSalvo>,
        #[serde(default)]
        partidas: Vec<PartidaEmDisco>,
        controles: HashMap<String, Vec<AmostraEmDisco>>,
        #[serde(default, skip_serializing_if = "HashMap::is_empty")]
        vistos: HashMap<String, String>,
    },
    SoControles(HashMap<String, Vec<AmostraEmDisco>>),
}

impl EmDisco {
    fn abrir(self) -> Aberto {
        match self {
            EmDisco::ComJogos { jogos, partidas, controles, vistos } => {
                (jogos, partidas, controles, vistos)
            }
            EmDisco::SoControles(controles) => (Vec::new(), Vec::new(), controles, HashMap::new()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Partida {
    inicio: i64,
    fim: i64,
    jogo: u16,
    tela: Option<i32>,
}

const TELA_EXCLUSIVA: i32 = 3;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Amostra {
    pub t: i64,
    pub p: i32,
    pub via: Option<Via>,
    pub jogo: Option<u16>,
}

impl Amostra {
    fn desligado(&self) -> bool {
        self.via == Some(Via::Desligado)
    }

    fn no_cabo(&self) -> bool {
        self.via == Some(Via::Cabo)
    }
}

#[derive(Debug, Default)]
pub struct History {
    por_controle: HashMap<String, Vec<Amostra>>,
    jogos: Vec<JogoSalvo>,
    partidas: Vec<Partida>,
    vistos: HashMap<String, i64>,
    vistos_gravados: HashMap<String, i64>,
    sujo: bool,
    pendente: bool,
}

const ARQUIVO: &str = "history.json";
const RESERVA: &str = "history.json.bak";
const IDADE_DA_RESERVA: Duration = Duration::from_secs(24 * 60 * 60);

const JANELA_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const DEZ_MINUTOS_MS: i64 = 10 * 60 * 1000;
const SEMANA_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const DIA_MS: i64 = 24 * 60 * 60 * 1000;

const DIAS_PARA_COMPARAR: i64 = 14;
const HORAS_MINIMAS_POR_JANELA: f64 = 2.0;
const HORAS_MINIMAS_POR_TRECHO: f64 = 0.25;
const TAXA_PLAUSIVEL: std::ops::RangeInclusive<f64> = 0.1..=60.0;
const VARIACAO_QUE_IMPORTA: f64 = 15.0;
const SALTO_SEM_VIA_GRAVADA_MS: i64 = 30 * 60 * 1000;
const SALTO_DE_SEGURANCA_MS: i64 = 6 * 60 * 60 * 1000;
const SUBIDA_QUE_DENUNCIA_TROCA: i32 = 15;
const SUBIDA_INSTANTANEA_MS: i64 = 5 * 60 * 1000;
const DURACAO_MINIMA_DE_SESSAO_MS: i64 = 10 * 60 * 1000;
const FATIA_QUE_BATIZA_A_SESSAO: f64 = 0.6;
const PAUSA_QUE_NAO_ENCERRA_A_PARTIDA_MS: i64 = 5 * 60 * 1000;
const QUEDA_QUE_SUSTENTA_UMA_PROJECAO: f64 = 5.0;
const DEGRAU_GROSSO: i32 = 10;
const DEGRAU_DE_VINTE: i32 = 20;
const PAUSA_QUE_NAO_ENCERRA_A_SESSAO_MS: i64 = 5 * 60 * 1000;
const INTERVALO_ENTRE_VISTOS_MS: i64 = 5 * 60 * 1000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sessao {
    pub inicio: i64,
    pub fim: i64,
    pub de: i32,
    pub ate: i32,
    pub jogo: Option<String>,
}

#[derive(Debug, Clone, Copy)]
struct Descarga {
    fim: i64,
    queda: f64,
    horas: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saude {
    pub estado: &'static str,
    pub dias: i64,
    pub consumo_recente: Option<f64>,
    pub consumo_antes: Option<f64>,
    pub variacao: Option<i32>,
    pub trocada_em: Option<i64>,
    pub carga_cheia_minutos: Option<i64>,
}

impl History {
    pub fn carregar() -> Self {
        Self::do_disco().unwrap_or_else(|| History { pendente: true, ..Default::default() })
    }

    fn do_disco() -> Option<Self> {
        let entender = |texto: &str| Self::de_texto(texto, tempo::agora());
        let lida = match caminhos::carregar(ARQUIVO, entender) {
            Carga::Ilegivel => match caminhos::carregar(RESERVA, entender) {
                Carga::Pronta(reserva) => {
                    let mut recuperado = History { sujo: true, ..reserva };
                    recuperado.salvar();
                    Carga::Pronta(recuperado)
                }
                outra => outra,
            },
            outra => outra,
        };
        match lida {
            Carga::Pronta(historico) => Some(historico),
            Carga::Ausente | Carga::Ilegivel => Some(History::default()),
            Carga::Indisponivel => None,
        }
    }

    fn de_texto(texto: &str, agora: i64) -> Option<Self> {
        let (jogos, partidas, mapa, vistos) = serde_json::from_str::<EmDisco>(texto).ok()?.abrir();
        let lidas = mapa.values().map(|s| s.len()).sum::<usize>() + partidas.len();

        let mut por_controle: HashMap<String, Vec<Amostra>> = mapa
            .into_iter()
            .map(|(chave, serie)| {
                let mut convertida: Vec<Amostra> = serie
                    .into_iter()
                    .filter_map(|a| {
                        tempo::de_texto(&a.t).map(|t| Amostra { t, p: a.p, via: a.v, jogo: a.j })
                    })
                    .collect();
                convertida.sort_by_key(|a| a.t);
                (chave, convertida)
            })
            .collect();

        let mut partidas: Vec<Partida> = partidas
            .into_iter()
            .filter_map(|p| {
                Some(Partida {
                    inicio: tempo::de_texto(&p.inicio)?,
                    fim: tempo::de_texto(&p.fim)?,
                    jogo: p.jogo,
                    tela: p.tela,
                })
            })
            .collect();

        let mais_nova = por_controle
            .values()
            .filter_map(|s| s.last().map(|a| a.t))
            .chain(partidas.iter().map(|p| p.fim))
            .max();
        if let Some(corte) = corte_da_poda(mais_nova, agora) {
            por_controle.values_mut().for_each(|s| s.retain(|a| a.t >= corte));
            partidas.retain(|p| p.fim >= corte);
        }

        let vistos: HashMap<String, i64> = vistos
            .into_iter()
            .filter(|(chave, _)| por_controle.contains_key(chave))
            .filter_map(|(chave, quando)| Some((chave, tempo::de_texto(&quando)?)))
            .collect();

        let podou = quantas(&por_controle) + partidas.len() != lidas;
        let mut historico = History {
            por_controle,
            jogos,
            partidas,
            vistos_gravados: vistos.clone(),
            vistos,
            sujo: podou,
            pendente: false,
        };
        historico.podar_jogos();
        Some(historico)
    }

    fn podar_jogos(&mut self) {
        let citados: HashSet<u16> = self
            .partidas
            .iter()
            .map(|p| p.jogo)
            .chain(self.por_controle.values().flatten().filter_map(|a| a.jogo))
            .collect();

        let antes = self.jogos.len();
        let mut novo_indice = HashMap::new();
        let mut ficam = Vec::new();
        for (i, jogo) in self.jogos.drain(..).enumerate() {
            let i = i as u16;
            if citados.contains(&i) {
                novo_indice.insert(i, ficam.len() as u16);
                ficam.push(jogo);
            }
        }
        self.jogos = ficam;
        if self.jogos.len() == antes {
            return;
        }

        self.partidas.retain_mut(|p| match novo_indice.get(&p.jogo) {
            Some(novo) => {
                p.jogo = *novo;
                true
            }
            None => false,
        });
        for amostra in self.por_controle.values_mut().flatten() {
            amostra.jogo = amostra.jogo.and_then(|j| novo_indice.get(&j).copied());
        }
        self.sujo = true;
    }

    fn absorver(&mut self, outra: History) {
        for partida in outra.partidas {
            let Some(salvo) = outra.jogos.get(partida.jogo as usize) else { continue };
            let jogo = self.indice_do_jogo(&Jogo {
                nome: salvo.nome.clone(),
                caminho: PathBuf::from(&salvo.caminho),
            });
            self.partidas.push(Partida { jogo, ..partida });
        }
        for (chave, serie) in outra.por_controle {
            self.anexar(chave, serie.into_iter().map(|a| Amostra { jogo: None, ..a }).collect());
        }
        self.vistos.extend(outra.vistos);
        self.sujo = true;
    }

    fn anexar(&mut self, chave: String, serie: Vec<Amostra>) {
        let destino = self.por_controle.entry(chave).or_default();
        destino.extend(serie);
        destino.sort_by_key(|a| a.t);
    }

    pub fn trocar_chaves(&mut self, trocas: &[(String, String)]) {
        let tiradas: Vec<_> = trocas
            .iter()
            .map(|(de, para)| (para, self.por_controle.remove(de), self.vistos.remove(de)))
            .collect();
        for (para, serie, visto) in tiradas {
            if let Some(serie) = serie {
                self.anexar(para.clone(), serie);
                self.sujo = true;
            }
            if let Some(visto) = visto {
                self.vistos.insert(para.clone(), visto);
            }
        }
    }

    pub fn precisa_salvar(&self) -> bool {
        self.sujo
    }

    pub fn ultimo(&self, chave: &str) -> Option<Amostra> {
        ate(self.serie(chave), tempo::agora()).last().copied()
    }

    pub fn serie(&self, chave: &str) -> &[Amostra] {
        self.por_controle.get(chave).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn esquecer(&mut self, chave: &str) {
        self.vistos.remove(chave);
        if self.por_controle.remove(chave).is_some() {
            self.sujo = true;
            self.salvar();
            self.renovar_reserva();
        }
    }

    fn renovar_reserva(&self) {
        if self.sujo {
            return;
        }
        if let Some(texto) = self.em_texto() {
            let _ = caminhos::gravar(RESERVA, &texto);
        }
    }

    pub fn adicionar(&mut self, chave: &str, percentual: i32, quando: i64, via: Via) {
        let visto = self.vistos.entry(chave.to_string()).or_insert(quando);
        *visto = quando.max(*visto);

        let serie = self.por_controle.entry(chave.to_string()).or_default();
        let lugar = serie.partition_point(|a| a.t <= quando);

        if let Some(u) = lugar.checked_sub(1).map(|i| serie[i]) {
            let mudou = u.p != percentual || u.desligado();
            let vencido = quando - u.t > DEZ_MINUTOS_MS;
            if !mudou && !vencido {
                return;
            }
        }

        serie.insert(lugar, Amostra { t: quando, p: percentual, via: Some(via), jogo: None });
        self.sujo = true;
    }

    pub fn anotar_visto(&mut self, chave: &str, agora: i64) {
        if self.serie(chave).is_empty() {
            return;
        }
        self.vistos.insert(chave.to_string(), agora);
        let gravado = self.vistos_gravados.get(chave).copied().unwrap_or(0);
        if (agora - gravado).abs() > INTERVALO_ENTRE_VISTOS_MS {
            self.sujo = true;
        }
    }

    pub fn retomar(&mut self, chave: &str, agora: i64, modo: Via) {
        let Some(visto) = self.vistos.get(chave).copied() else { return };
        let Some(u) = ate_exato(self.serie(chave), visto).last().copied() else { return };

        let mesma_ligacao = modo != Via::Desligado && (modo == Via::Cabo) == u.no_cabo();
        let pausa_curta = (0..=PAUSA_QUE_NAO_ENCERRA_A_SESSAO_MS).contains(&(agora - visto));
        if mesma_ligacao && pausa_curta {
            return;
        }
        self.marcar_desligado(chave, u.p, visto);
    }

    pub fn encerrar(&mut self, chave: &str, quando: i64) {
        if let Some(u) = ate_exato(self.serie(chave), quando).last().copied() {
            self.marcar_desligado(chave, u.p, quando);
        }
    }

    pub fn anotar_jogo(&mut self, quando: i64, jogo: &Jogo) {
        let indice = self.indice_do_jogo(jogo);
        match self.partidas.iter_mut().rev().find(|p| p.inicio <= quando) {
            Some(p) if p.jogo == indice && quando - p.fim <= PAUSA_QUE_NAO_ENCERRA_A_PARTIDA_MS => {
                if quando <= p.fim {
                    return;
                }
                p.fim = quando;
            }
            _ => self.partidas.push(Partida {
                inicio: quando,
                fim: quando,
                jogo: indice,
                tela: None,
            }),
        }
        self.sujo = true;
    }

    pub fn anotar_tela(&mut self, bruto: i32) {
        let Some(p) = self.partidas.last_mut() else { return };
        let novo = match p.tela {
            None => Some(bruto),
            Some(TELA_EXCLUSIVA) => return,
            Some(_) if bruto == TELA_EXCLUSIVA => Some(bruto),
            Some(_) => return,
        };
        p.tela = novo;
        self.sujo = true;
    }

    fn indice_do_jogo(&mut self, jogo: &Jogo) -> u16 {
        let caminho = jogo.caminho.to_string_lossy().to_string();
        if let Some(i) = self.jogos.iter().position(|j| j.nome == jogo.nome) {
            let salvo = &mut self.jogos[i];
            if salvo.caminho != caminho && !Path::new(&salvo.caminho).exists() {
                salvo.caminho = caminho;
                self.sujo = true;
            }
            return i as u16;
        }
        self.jogos.push(JogoSalvo { nome: jogo.nome.clone(), caminho });
        (self.jogos.len() - 1) as u16
    }

    fn nome_do_jogo(&self, indice: u16) -> Option<&str> {
        self.jogos.get(indice as usize).map(|j| j.nome.as_str())
    }

    fn conta_como_jogo(&self, indice: u16) -> bool {
        self.jogos.get(indice as usize).is_some_and(|j| !jogo::ignorado(Path::new(&j.caminho)))
    }

    pub fn jogos_conhecidos(&self) -> Vec<JogoSalvo> {
        self.jogos.clone()
    }

    pub fn marcar_desligado(&mut self, chave: &str, percentual: i32, quando: i64) {
        let Some(serie) = self.por_controle.get_mut(chave) else { return };
        let lugar = serie.partition_point(|a| a.t <= quando);
        let ja_marcado = |a: &Amostra| a.desligado();
        if lugar == 0 || ja_marcado(&serie[lugar - 1]) || serie.get(lugar).is_some_and(ja_marcado) {
            return;
        }

        let marca = Amostra { t: quando, p: percentual, via: Some(Via::Desligado), jogo: None };
        serie.insert(lugar, marca);
        self.sujo = true;
    }

    pub fn salvar(&mut self) {
        if self.pendente {
            let Some(mut do_disco) = Self::do_disco() else { return };
            do_disco.absorver(std::mem::take(self));
            *self = do_disco;
        }

        let Some(texto) = self.em_texto() else { return };
        if caminhos::gravar(ARQUIVO, &texto).is_err() {
            return;
        }
        self.sujo = false;
        self.vistos_gravados = self.vistos.clone();
        if caminhos::mais_velho_que(RESERVA, IDADE_DA_RESERVA) {
            let _ = caminhos::gravar(RESERVA, &texto);
        }
    }

    fn em_texto(&self) -> Option<String> {
        let controles: HashMap<String, Vec<AmostraEmDisco>> = self
            .por_controle
            .iter()
            .filter(|(_, serie)| !serie.is_empty())
            .map(|(chave, serie)| {
                let convertida = serie
                    .iter()
                    .map(|a| AmostraEmDisco {
                        t: tempo::para_texto(a.t),
                        p: a.p,
                        v: a.via,
                        j: a.jogo,
                    })
                    .collect();
                (chave.clone(), convertida)
            })
            .collect();

        let partidas = self
            .partidas
            .iter()
            .map(|p| PartidaEmDisco {
                inicio: tempo::para_texto(p.inicio),
                fim: tempo::para_texto(p.fim),
                jogo: p.jogo,
                tela: p.tela,
            })
            .collect();

        let vistos = self
            .vistos
            .iter()
            .map(|(chave, quando)| (chave.clone(), tempo::para_texto(*quando)))
            .collect();

        let em_disco = EmDisco::ComJogos { jogos: self.jogos.clone(), partidas, controles, vistos };
        serde_json::to_string(&em_disco).ok()
    }

    pub fn consumo_por_hora(&self, chave: &str) -> Option<f64> {
        taxa_do_trecho_atual(self.serie_desta_bateria(chave))
            .or_else(|| self.consumo_da_semana(chave))
    }

    fn consumo_da_semana(&self, chave: &str) -> Option<f64> {
        let corte = tempo::agora() - SEMANA_MS;
        taxa(descargas(self.serie_desta_bateria(chave)).iter().filter(|d| d.fim >= corte))
    }

    fn serie_desta_bateria(&self, chave: &str) -> &[Amostra] {
        desde_a_troca(ate(self.serie(chave), tempo::agora()))
    }

    pub fn sessoes(&self, chave: &str) -> Vec<Sessao> {
        let serie = self.serie(chave);
        let mut saida = Vec::new();
        let mut i = 0;

        while i < serie.len() {
            let inicio = i;
            while i + 1 < serie.len() && !quebra(&serie[i], &serie[i + 1]) {
                i += 1;
            }
            let so_carregou = serie[inicio].no_cabo() && serie[i].p > serie[inicio].p;
            if serie[i].t - serie[inicio].t >= DURACAO_MINIMA_DE_SESSAO_MS && !so_carregou {
                saida.push(Sessao {
                    inicio: serie[inicio].t,
                    fim: serie[i].t,
                    de: serie[inicio].p,
                    ate: serie[i].p,
                    jogo: self.jogo_da_faixa(&serie[inicio..=i]),
                });
            }
            i += 1;
        }

        saida.reverse();
        saida
    }

    fn jogo_da_faixa(&self, faixa: &[Amostra]) -> Option<String> {
        let (inicio, fim) = (faixa.first()?.t, faixa.last()?.t);
        if fim <= inicio {
            return None;
        }

        let mut tempo: HashMap<u16, i64> = HashMap::new();
        for p in self.partidas.iter().filter(|p| self.conta_como_jogo(p.jogo)) {
            let dentro = p.fim.min(fim) - p.inicio.max(inicio);
            if dentro > 0 {
                *tempo.entry(p.jogo).or_default() += dentro;
            }
        }
        for par in faixa.windows(2) {
            if let Some(i) = par[0].jogo.filter(|i| self.conta_como_jogo(*i)) {
                *tempo.entry(i).or_default() += par[1].t - par[0].t;
            }
        }

        let (indice, ocupou) = tempo.into_iter().max_by_key(|(_, t)| *t)?;
        if (ocupou as f64) / ((fim - inicio) as f64) < FATIA_QUE_BATIZA_A_SESSAO {
            return None;
        }

        self.nome_do_jogo(indice).map(|n| n.to_string())
    }

    pub fn saude(&self, chave: &str) -> Saude {
        let inteira = self.serie(chave);
        let trocada_em = ultima_troca(inteira);
        let serie = desde_a_troca(inteira);
        let agora = tempo::agora();

        let dias = serie.first().map(|a| (agora - a.t) / DIA_MS).unwrap_or(0);

        let carga_cheia_minutos =
            self.consumo_da_semana(chave).and_then(|taxa| minutos_ate_acabar(100, taxa));

        let medindo = Saude {
            estado: "medindo",
            dias,
            consumo_recente: None,
            consumo_antes: None,
            variacao: None,
            trocada_em,
            carga_cheia_minutos,
        };

        if dias < DIAS_PARA_COMPARAR {
            return medindo;
        }

        let corte = agora - SEMANA_MS;
        let descargas = descargas(serie);

        let Some(recente) = taxa(descargas.iter().filter(|d| d.fim >= corte)) else {
            return medindo;
        };
        let Some(antes) = taxa(descargas.iter().filter(|d| d.fim < corte)) else {
            return medindo;
        };

        let variacao = (recente - antes) / antes * 100.0;

        Saude {
            estado: if variacao.abs() < VARIACAO_QUE_IMPORTA {
                "estavel"
            } else if variacao > 0.0 {
                "piorando"
            } else {
                "melhorando"
            },
            dias,
            consumo_recente: Some(recente),
            consumo_antes: Some(antes),
            variacao: Some(variacao.round() as i32),
            trocada_em,
            carga_cheia_minutos,
        }
    }

    pub fn autonomia_em_minutos(&self, chave: &str, percentual: i32) -> Option<i64> {
        minutos_ate_acabar(percentual, self.consumo_por_hora(chave)?)
    }
}

fn minutos_ate_acabar(percentual: i32, taxa: f64) -> Option<i64> {
    let horas = percentual as f64 / taxa;
    (horas > 0.0 && horas <= 200.0).then(|| (horas * 60.0).round() as i64)
}

pub fn algum_jogo_mudou_de_lugar(antes: &[JogoSalvo], depois: &[JogoSalvo]) -> bool {
    antes.iter().any(|a| depois.iter().any(|d| d.nome == a.nome && d.caminho != a.caminho))
}

fn corte_da_poda(mais_nova: Option<i64>, agora: i64) -> Option<i64> {
    let corte = agora - JANELA_MS;
    mais_nova.filter(|t| *t >= corte).map(|_| corte)
}

fn ate_exato(serie: &[Amostra], quando: i64) -> &[Amostra] {
    &serie[..serie.partition_point(|a| a.t <= quando)]
}

fn ate(serie: &[Amostra], quando: i64) -> &[Amostra] {
    match ate_exato(serie, quando) {
        [] => serie,
        passado => passado,
    }
}

fn quantas(por_controle: &HashMap<String, Vec<Amostra>>) -> usize {
    por_controle.values().map(|s| s.len()).sum()
}

fn quebra(anterior: &Amostra, seguinte: &Amostra) -> bool {
    let entrou_ou_saiu_do_cabo = !seguinte.desligado() && anterior.no_cabo() != seguinte.no_cabo();
    if anterior.desligado() || entrou_ou_saiu_do_cabo {
        return true;
    }
    let limite =
        if anterior.via.is_some() { SALTO_DE_SEGURANCA_MS } else { SALTO_SEM_VIA_GRAVADA_MS };
    seguinte.t - anterior.t > limite
}

fn troca_de_bateria(serie: &[Amostra], i: usize) -> bool {
    let (antes, depois) = (serie[i], serie[i + 1]);

    if depois.p - antes.p < SUBIDA_QUE_DENUNCIA_TROCA {
        return false;
    }
    if depois.t - antes.t > SUBIDA_INSTANTANEA_MS {
        return false;
    }
    if antes.no_cabo() || depois.no_cabo() {
        return false;
    }
    if voltou_um_degrau(&serie[..i], antes.p, depois.p) {
        return false;
    }
    let vinha_subindo = i > 0 && antes.p > serie[i - 1].p;
    let segue_subindo = i + 2 < serie.len() && serie[i + 2].p > depois.p;
    !vinha_subindo && !segue_subindo
}

fn voltou_um_degrau(passado: &[Amostra], antes: i32, depois: i32) -> bool {
    let saiu_de = passado.iter().rev().find(|a| a.p != antes).map(|a| a.p);
    saiu_de == Some(depois) && depois - antes == DEGRAU_DE_VINTE
}

fn ultima_troca(serie: &[Amostra]) -> Option<i64> {
    (0..serie.len().saturating_sub(1))
        .rev()
        .find(|&i| troca_de_bateria(serie, i))
        .map(|i| serie[i + 1].t)
}

fn desde_a_troca(serie: &[Amostra]) -> &[Amostra] {
    let Some(quando) = ultima_troca(serie) else { return serie };
    let corte = serie.iter().position(|a| a.t >= quando).unwrap_or(0);
    &serie[corte..]
}

fn descargas(serie: &[Amostra]) -> Vec<Descarga> {
    let mut saida = Vec::new();
    let mut i = 0;

    while i + 1 < serie.len() {
        if serie[i + 1].p >= serie[i].p || quebra(&serie[i], &serie[i + 1]) {
            i += 1;
            continue;
        }

        let em_degraus = serie[i].p - serie[i + 1].p >= DEGRAU_GROSSO;
        let mut inicio = i;
        while em_degraus
            && inicio > 0
            && serie[inicio - 1].p == serie[inicio].p
            && !quebra(&serie[inicio - 1], &serie[inicio])
        {
            inicio -= 1;
        }
        let mut fim = i + 1;
        while fim + 1 < serie.len()
            && serie[fim + 1].p <= serie[fim].p
            && !quebra(&serie[fim], &serie[fim + 1])
        {
            fim += 1;
        }

        let mut ate = fim;
        let de_vinte_em_vinte = serie[i..=fim].windows(2).all(|par| {
            let queda = par[0].p - par[1].p;
            queda == 0 || queda >= DEGRAU_DE_VINTE
        });
        if de_vinte_em_vinte {
            inicio = i + 1;
            while ate > inicio && serie[ate - 1].p == serie[ate].p {
                ate -= 1;
            }
        }

        let queda = (serie[inicio].p - serie[ate].p) as f64;
        let horas = (serie[ate].t - serie[inicio].t) as f64 / 3_600_000.0;
        if queda > 0.0 && horas >= HORAS_MINIMAS_POR_TRECHO {
            let taxa = queda / horas;
            if TAXA_PLAUSIVEL.contains(&taxa) {
                saida.push(Descarga { fim: serie[ate].t, queda, horas });
            }
        }

        i = fim;
    }

    saida
}

fn taxa_do_trecho_atual(serie: &[Amostra]) -> Option<f64> {
    let fim = serie.len().checked_sub(1)?;
    let mut inicio = fim;
    while inicio > 0
        && serie[inicio].p <= serie[inicio - 1].p
        && !quebra(&serie[inicio - 1], &serie[inicio])
    {
        inicio -= 1;
    }

    let mut quedas = (inicio + 1..=fim).filter(|&i| serie[i].p < serie[i - 1].p).map(|i| serie[i]);
    let primeira = quedas.next()?;
    let ultima = quedas.last()?;

    let queda = (primeira.p - ultima.p) as f64;
    let horas = (ultima.t - primeira.t) as f64 / 3_600_000.0;
    if queda < QUEDA_QUE_SUSTENTA_UMA_PROJECAO || horas < HORAS_MINIMAS_POR_TRECHO {
        return None;
    }
    Some(queda / horas).filter(|taxa| TAXA_PLAUSIVEL.contains(taxa))
}

fn taxa<'a>(trechos: impl Iterator<Item = &'a Descarga>) -> Option<f64> {
    let mut queda = 0.0;
    let mut horas = 0.0;
    for d in trechos {
        queda += d.queda;
        horas += d.horas;
    }
    (horas >= HORAS_MINIMAS_POR_JANELA && queda > 0.0).then(|| queda / horas)
}

#[cfg(test)]
mod testes {
    use super::*;

    const MINUTO: i64 = 60_000;
    const HORA: i64 = 60 * MINUTO;

    fn amostra(t: i64, p: i32) -> Amostra {
        Amostra { t, p, via: None, jogo: None }
    }

    fn com_via(t: i64, p: i32, via: Via) -> Amostra {
        Amostra { t, p, via: Some(via), jogo: None }
    }

    fn sessao(comeca_h_atras: i64, duracao_h: i64, de: i32, ate: i32) -> Vec<Amostra> {
        let agora = tempo::agora();
        let passos = duracao_h * 6;
        (0..=passos)
            .map(|i| {
                amostra(
                    agora - comeca_h_atras * HORA + i * 10 * MINUTO,
                    de + ((ate - de) as i64 * i / passos) as i32,
                )
            })
            .collect()
    }

    fn historico(mut amostras: Vec<Amostra>) -> History {
        amostras.sort_by_key(|a| a.t);
        let mut por_controle = HashMap::new();
        por_controle.insert("c".to_string(), amostras);
        History { por_controle, ..Default::default() }
    }

    fn jogo(nome: &str) -> crate::jogo::Jogo {
        crate::jogo::Jogo {
            nome: nome.to_string(),
            caminho: std::path::PathBuf::from(format!("D:/{nome}.exe")),
        }
    }

    fn com_jogos(amostras: Vec<Amostra>, jogos: &[&str]) -> History {
        let mut h = historico(amostras);
        h.jogos = jogos
            .iter()
            .map(|j| JogoSalvo { nome: j.to_string(), caminho: format!("D:/{j}.exe") })
            .collect();
        h
    }

    fn jogando(comeca_h_atras: i64, duracao_h: i64, de: i32, ate: i32, jogo: u16) -> Vec<Amostra> {
        sessao(comeca_h_atras, duracao_h, de, ate)
            .into_iter()
            .map(|a| Amostra { jogo: Some(jogo), ..a })
            .collect()
    }

    #[test]
    fn a_sessao_herda_o_jogo_que_ocupou_ela() {
        let h = com_jogos(jogando(4, 3, 100, 55, 0), &["ELDEN RING"]);
        assert_eq!(h.sessoes("c")[0].jogo.as_deref(), Some("ELDEN RING"));
    }

    #[test]
    fn sessao_dividida_entre_dois_jogos_fica_sem_nome() {
        let mut a = jogando(4, 3, 100, 55, 0);
        for (i, amostra) in a.iter_mut().enumerate() {
            amostra.jogo = Some(if i % 2 == 0 { 0 } else { 1 });
        }
        let h = com_jogos(a, &["ELDEN RING", "HADES"]);
        assert_eq!(h.sessoes("c")[0].jogo, None);
    }

    #[test]
    fn sessao_sem_jogo_nenhum_fica_sem_nome() {
        let h = com_jogos(sessao(4, 3, 100, 55), &["ELDEN RING"]);
        assert_eq!(h.sessoes("c")[0].jogo, None);
    }

    #[test]
    fn a_leitura_rara_com_jogo_vale_pelo_tempo_que_cobre() {
        let inicio = tempo::agora() - 3 * HORA;
        let a = vec![
            com_via(inicio, 80, Via::Bluetooth),
            com_via(inicio + 30 * MINUTO, 80, Via::Bluetooth),
            Amostra { jogo: Some(0), ..com_via(inicio + 37 * MINUTO, 75, Via::Bluetooth) },
            com_via(inicio + 124 * MINUTO, 75, Via::Desligado),
        ];
        let h = com_jogos(a, &["EA SPORTS FC 26"]);
        assert_eq!(
            h.sessoes("c")[0].jogo.as_deref(),
            Some("EA SPORTS FC 26"),
            "uma amostra em quatro, mas 87 dos 124 minutos"
        );
    }

    #[test]
    fn a_sessao_leva_o_nome_da_partida_que_ocupou_ela() {
        let agora = tempo::agora();
        let mut h = com_jogos(sessao(4, 3, 100, 55), &["ELDEN RING"]);
        h.partidas.push(Partida {
            inicio: agora - 230 * MINUTO,
            fim: agora - HORA,
            jogo: 0,
            tela: None,
        });
        assert_eq!(h.sessoes("c")[0].jogo.as_deref(), Some("ELDEN RING"));
    }

    #[test]
    fn sessao_dividida_entre_duas_partidas_fica_sem_nome() {
        let agora = tempo::agora();
        let mut h = com_jogos(sessao(4, 3, 100, 55), &["ELDEN RING", "HADES"]);
        h.partidas.push(Partida {
            inicio: agora - 4 * HORA,
            fim: agora - 150 * MINUTO,
            jogo: 0,
            tela: None,
        });
        h.partidas.push(Partida {
            inicio: agora - 150 * MINUTO,
            fim: agora - HORA,
            jogo: 1,
            tela: None,
        });
        assert_eq!(h.sessoes("c")[0].jogo, None);
    }

    #[test]
    fn a_partida_de_outro_dia_nao_batiza_a_sessao() {
        let agora = tempo::agora();
        let mut h = com_jogos(sessao(4, 3, 100, 55), &["ELDEN RING"]);
        h.partidas.push(Partida {
            inicio: agora - 30 * HORA,
            fim: agora - 26 * HORA,
            jogo: 0,
            tela: None,
        });
        assert_eq!(h.sessoes("c")[0].jogo, None);
    }

    #[test]
    fn a_partida_cresce_enquanto_o_jogo_segue_em_foco() {
        let mut h = historico(Vec::new());
        let agora = tempo::agora();
        for ciclo in 0..10 {
            h.anotar_jogo(agora + ciclo * 2_000, &jogo("ELDEN RING"));
        }
        assert_eq!(h.partidas.len(), 1);
        assert_eq!(h.partidas[0].fim - h.partidas[0].inicio, 18_000);
    }

    #[test]
    fn um_alt_tab_curto_nao_encerra_a_partida() {
        let mut h = historico(Vec::new());
        let agora = tempo::agora();
        h.anotar_jogo(agora, &jogo("ELDEN RING"));
        h.anotar_jogo(agora + 3 * MINUTO, &jogo("ELDEN RING"));
        assert_eq!(h.partidas.len(), 1);
    }

    #[test]
    fn ficar_longe_do_jogo_abre_outra_partida() {
        let mut h = historico(Vec::new());
        let agora = tempo::agora();
        h.anotar_jogo(agora, &jogo("ELDEN RING"));
        h.anotar_jogo(agora + 20 * MINUTO, &jogo("ELDEN RING"));
        assert_eq!(h.partidas.len(), 2);
    }

    #[test]
    fn a_partida_guarda_a_tela_da_primeira_leitura() {
        let mut h = historico(Vec::new());
        let agora = tempo::agora();
        h.anotar_jogo(agora, &jogo("HADES"));
        h.anotar_tela(2);
        h.anotar_jogo(agora + 2_000, &jogo("HADES"));
        h.anotar_tela(5);
        assert_eq!(h.partidas[0].tela, Some(2));
    }

    #[test]
    fn uma_leitura_exclusiva_marca_a_partida_e_nao_volta() {
        let mut h = historico(Vec::new());
        let agora = tempo::agora();
        h.anotar_jogo(agora, &jogo("HADES"));
        h.anotar_tela(2);
        h.anotar_tela(TELA_EXCLUSIVA);
        h.anotar_tela(2);
        assert_eq!(h.partidas[0].tela, Some(TELA_EXCLUSIVA));
    }

    #[test]
    fn a_tela_da_partida_vai_e_volta_do_disco() {
        let bruto = r#"{"jogos":[],"partidas":[{"I":"2026-09-10T19:00:00-03:00","F":"2026-09-10T21:00:00-03:00","J":0,"T":3}],"controles":{}}"#;
        let (_, partidas, ..) = serde_json::from_str::<EmDisco>(bruto).map(EmDisco::abrir).unwrap();
        assert_eq!(partidas[0].tela, Some(3));
        let sem =
            serde_json::to_string(&PartidaEmDisco { tela: None, ..partidas[0].clone() }).unwrap();
        assert!(!sem.contains("\"T\""), "partida sem tela nao grava a chave");
    }

    #[test]
    fn as_partidas_voltam_do_disco() {
        let bruto = r#"{"jogos":[{"N":"HADES","C":"D:/hades.exe"}],"partidas":[{"I":"2026-09-10T19:00:00-03:00","F":"2026-09-10T21:00:00-03:00","J":0}],"controles":{}}"#;
        let (_, partidas, ..) = serde_json::from_str::<EmDisco>(bruto).map(EmDisco::abrir).unwrap();
        assert_eq!(partidas.len(), 1);
        assert_eq!(partidas[0].jogo, 0);
        let inicio = tempo::de_texto(&partidas[0].inicio).unwrap();
        let fim = tempo::de_texto(&partidas[0].fim).unwrap();
        assert_eq!(fim - inicio, 2 * HORA);
    }

    #[test]
    fn um_history_json_da_versao_anterior_continua_abrindo() {
        let antigo = r#"{"wired":[{"T":"2026-09-01T10:00:00Z","P":80,"V":"SemFio"}]}"#;
        let (jogos, partidas, mapa, _) =
            serde_json::from_str::<EmDisco>(antigo).map(EmDisco::abrir).unwrap();
        assert!(jogos.is_empty());
        assert!(partidas.is_empty());
        assert_eq!(mapa["wired"].len(), 1);
        assert_eq!(mapa["wired"][0].j, None);
    }

    #[test]
    fn o_arquivo_novo_traz_a_tabela_de_jogos() {
        let novo = r#"{"jogos":[{"N":"ELDEN RING","C":"D:/er.exe"}],"controles":{"wired":[{"T":"2026-09-01T10:00:00Z","P":80,"J":0}]}}"#;
        let (jogos, partidas, mapa, _) =
            serde_json::from_str::<EmDisco>(novo).map(EmDisco::abrir).unwrap();
        assert!(partidas.is_empty(), "o arquivo da 2.13 nao tinha partidas");
        assert_eq!(jogos[0].nome, "ELDEN RING");
        assert_eq!(jogos[0].caminho, "D:/er.exe");
        assert_eq!(mapa["wired"][0].j, Some(0));
    }

    #[test]
    fn o_mesmo_jogo_entra_uma_vez_so_na_tabela() {
        let mut h = historico(Vec::new());
        let agora = tempo::agora();
        h.anotar_jogo(agora, &jogo("ELDEN RING"));
        h.anotar_jogo(agora + MINUTO, &jogo("HADES"));
        h.anotar_jogo(agora + 2 * MINUTO, &jogo("ELDEN RING"));
        assert_eq!(h.jogos.len(), 2);
        assert_eq!(h.partidas.iter().map(|p| p.jogo).collect::<Vec<_>>(), vec![0, 1, 0]);
    }

    #[test]
    fn cada_sessao_e_um_periodo_com_o_controle_ligado() {
        let mut a = sessao(30, 2, 80, 60);
        a.extend(sessao(4, 3, 100, 55));

        let s = historico(a).sessoes("c");
        assert_eq!(s.len(), 2, "as duas viraram uma so");
        assert_eq!((s[0].de, s[0].ate), (100, 55), "a mais recente vem primeiro");
        assert_eq!((s[1].de, s[1].ate), (80, 60));
    }

    #[test]
    fn um_piscar_de_conexao_nao_e_sessao() {
        let agora = tempo::agora();
        let a = vec![amostra(agora - 3 * HORA, 70), amostra(agora - 3 * HORA + 5 * MINUTO, 69)];
        assert!(historico(a).sessoes("c").is_empty());
    }

    #[test]
    fn a_carga_quebra_o_trecho() {
        let mut a = sessao(10, 4, 100, 60);
        a.extend(sessao(5, 2, 60, 90));
        a.extend(sessao(3, 2, 90, 70));

        let h = historico(a);
        let trechos = descargas(h.serie("c"));

        assert_eq!(trechos.len(), 2, "a subida no meio separa as duas descargas");
        assert_eq!(trechos[0].queda, 40.0);
        assert_eq!(trechos[1].queda, 20.0);
    }

    #[test]
    fn o_controle_desligado_nao_conta_como_consumo() {
        let mut a = sessao(30, 2, 80, 70);
        a.extend(sessao(4, 2, 70, 60));

        let h = historico(a);
        let trechos = descargas(h.serie("c"));

        assert_eq!(trechos.len(), 2, "duas sessoes, e nao uma de 26 horas");
        let horas: f64 = trechos.iter().map(|d| d.horas).sum();
        assert!(horas < 5.0, "as 24h desligado entraram na conta: {horas}");
    }

    #[test]
    fn a_noite_desligado_nao_entra_no_consumo() {
        let mut a = sessao(30, 2, 80, 70);
        a.extend(sessao(4, 2, 70, 60));

        let taxa = historico(a).consumo_por_hora("c").expect("ha descarga medida");
        assert!((4.0..7.0).contains(&taxa), "a conta pegou o buraco entre as sessoes: {taxa}");
    }

    #[test]
    fn o_consumo_de_agora_manda_sobre_o_de_antes() {
        let mut a = sessao(40, 4, 100, 90);
        a.extend(sessao(3, 2, 90, 70));

        let taxa = historico(a).consumo_por_hora("c").expect("ha descarga medida");
        assert!((9.0..11.0).contains(&taxa), "esperava o trecho de agora: {taxa}");
    }

    #[test]
    fn no_cabo_vale_a_media_da_semana() {
        let mut a = sessao(30, 3, 90, 60);
        a.extend(sessao(5, 2, 60, 90));

        let taxa = historico(a).consumo_por_hora("c").expect("ha descarga na semana");
        assert!((9.0..12.0).contains(&taxa), "esperava a media da semana: {taxa}");
    }

    #[test]
    fn um_ponto_de_queda_nao_sustenta_uma_projecao() {
        let agora = tempo::agora();
        let a = vec![amostra(agora - 16 * MINUTO, 84), amostra(agora, 83)];
        assert_eq!(
            historico(a).consumo_por_hora("c"),
            None,
            "dezesseis minutos parado viraram uma projecao de vinte e duas horas"
        );
    }

    #[test]
    fn sem_descarga_nenhuma_nao_ha_o_que_dizer() {
        let a = sessao(3, 2, 60, 90);
        assert_eq!(historico(a).consumo_por_hora("c"), None);
    }

    fn com_troca(momento_h_atras: i64, para: i32) -> Amostra {
        amostra(tempo::agora() - momento_h_atras * HORA + MINUTO, para)
    }

    fn duas_baterias(com_a_troca: bool) -> Vec<Amostra> {
        let mut a = Vec::new();
        for dia in [29i64, 27, 25, 23, 21, 19, 17, 15, 13, 11] {
            a.extend(sessao(dia * 24, 4, 100, 60));
        }
        if com_a_troca {
            a.push(com_troca(11 * 24 - 4, 100));
        }
        for dia in [9i64, 5, 4, 3, 2, 1] {
            a.extend(sessao(dia * 24, 4, 100, 80));
        }
        a
    }

    #[test]
    fn a_bateria_nova_recomeca_a_medicao() {
        let s = historico(duas_baterias(true)).saude("c");
        assert_eq!(s.estado, "medindo", "comparou uma bateria com a outra");
        assert!(s.dias < DIAS_PARA_COMPARAR, "a idade veio da bateria que saiu: {}", s.dias);
        assert!(s.trocada_em.is_some());
    }

    #[test]
    fn sem_troca_o_mesmo_historico_da_veredito() {
        let s = historico(duas_baterias(false)).saude("c");
        assert_eq!(s.estado, "melhorando", "sem a troca ha o que comparar");
        assert_eq!(s.trocada_em, None);
    }

    #[test]
    fn o_arquivo_de_antes_da_via_continua_sendo_lido() {
        let bruto = r#"{"408e2c82242f":[{"T":"2026-08-20T00:28:00-03:00","P":73}]}"#;
        let mapa: HashMap<String, Vec<AmostraEmDisco>> = serde_json::from_str(bruto).unwrap();

        let serie = &mapa["408e2c82242f"];
        assert_eq!(serie.len(), 1);
        assert_eq!(serie[0].p, 73);
        assert_eq!(serie[0].v, None, "amostra sem V nao pode virar Desligado");
    }

    #[test]
    fn a_amostra_sem_via_nao_ganha_o_campo_ao_ser_gravada() {
        let sem = AmostraEmDisco { t: "2026-08-20T00:28:00-03:00".into(), p: 73, v: None, j: None };
        let com = AmostraEmDisco {
            t: "2026-08-20T00:28:00-03:00".into(),
            p: 73,
            v: Some(Via::Bluetooth),
            j: None,
        };

        assert!(!serde_json::to_string(&sem).unwrap().contains("\"V\""));
        assert!(serde_json::to_string(&com).unwrap().contains("\"V\":\"Bluetooth\""));
    }

    #[test]
    fn carregar_no_cabo_nao_e_trocar() {
        let agora = tempo::agora();
        let a = vec![
            com_via(agora - 20 * MINUTO, 12, Via::Cabo),
            com_via(agora - 18 * MINUTO, 40, Via::Cabo),
        ];
        assert_eq!(
            ultima_troca(&historico(a).por_controle["c"]),
            None,
            "a subida aconteceu com o cabo na mao, e o app estava vendo"
        );
    }

    #[test]
    fn a_subida_encadeada_de_uma_carga_nao_e_troca() {
        let agora = tempo::agora();
        let a = vec![
            amostra(agora - 130 * MINUTO, 12),
            amostra(agora - 61 * MINUTO, 51),
            amostra(agora - 60 * MINUTO, 87),
            amostra(agora - 50 * MINUTO, 86),
        ];
        assert_eq!(
            ultima_troca(&historico(a).por_controle["c"]),
            None,
            "12 -> 51 -> 87 e uma carga subindo, nao uma pilha nova no meio dela"
        );
    }

    #[test]
    fn desligar_quebra_a_sessao_mesmo_sem_buraco_no_relogio() {
        let agora = tempo::agora();
        let a = vec![
            com_via(agora - 60 * MINUTO, 70, Via::Bluetooth),
            com_via(agora - 50 * MINUTO, 70, Via::Desligado),
            com_via(agora - 45 * MINUTO, 65, Via::Bluetooth),
            com_via(agora - 5 * MINUTO, 60, Via::Bluetooth),
        ];
        let s = historico(a).sessoes("c");
        assert_eq!(s.len(), 2, "o desligamento gravado separa as duas");
        assert_eq!((s[0].de, s[0].ate), (65, 60));
    }

    #[test]
    fn com_a_via_gravada_meia_hora_sem_leitura_nao_quebra_a_sessao() {
        let agora = tempo::agora();
        let a = vec![
            com_via(agora - 60 * MINUTO, 70, Via::Bluetooth),
            com_via(agora - 15 * MINUTO, 65, Via::Bluetooth),
        ];
        let s = historico(a).sessoes("c");
        assert_eq!(s.len(), 1, "o GATT so avisa quando muda: 45 min calado e uso, nao ausencia");
        assert_eq!(s[0].fim - s[0].inicio, 45 * MINUTO);
    }

    #[test]
    fn sem_via_gravada_o_relogio_continua_valendo() {
        let agora = tempo::agora();
        let a = vec![amostra(agora - 60 * MINUTO, 70), amostra(agora - 15 * MINUTO, 65)];
        assert!(
            historico(a).sessoes("c").is_empty(),
            "serie antiga nao tem a via, entao ela mantem a regra dos 30 min"
        );
    }

    #[test]
    fn o_marcador_de_desligado_nao_se_repete() {
        let agora = tempo::agora();
        let mut h = historico(vec![com_via(agora - 30 * MINUTO, 70, Via::Bluetooth)]);
        h.marcar_desligado("c", 70, agora - 20 * MINUTO);
        h.marcar_desligado("c", 70, agora - 10 * MINUTO);
        assert_eq!(h.serie("c").len(), 2);
    }

    #[test]
    fn nao_ha_o_que_marcar_num_controle_sem_serie() {
        let mut h = History::default();
        h.marcar_desligado("c", 70, tempo::agora());
        assert!(h.serie("c").is_empty());
    }

    #[test]
    fn carregar_devagar_nao_e_trocar() {
        let mut a = sessao(30, 3, 90, 60);
        a.extend(sessao(20, 2, 60, 95));
        assert_eq!(ultima_troca(&historico(a).por_controle["c"]), None);
    }

    #[test]
    fn o_consumo_ignora_a_bateria_que_saiu() {
        let mut a = sessao(30, 3, 60, 12);
        a.push(com_troca(27, 90));
        a.extend(sessao(20, 2, 90, 80));
        a.extend(sessao(9, 3, 80, 60));

        let taxa = historico(a).consumo_por_hora("c").expect("ha descarga medida");
        assert!(taxa < 9.0, "a media pegou a bateria velha: {taxa}");
    }

    #[test]
    fn diz_quanto_dura_uma_carga_cheia() {
        let a = sessao(4, 3, 90, 60);
        let s = historico(a).saude("c");
        let minutos = s.carga_cheia_minutos.expect("ha consumo medido");
        assert!((520..=640).contains(&minutos), "dez pontos por hora dariam ~10 h: {minutos}");
    }

    #[test]
    fn sem_consumo_medido_nao_inventa_a_carga_cheia() {
        let a = sessao(3, 2, 60, 90);
        assert_eq!(historico(a).saude("c").carga_cheia_minutos, None);
    }

    #[test]
    fn poucos_dias_nao_dao_veredito() {
        let mut a = sessao(48, 4, 100, 60);
        a.extend(sessao(24, 4, 100, 60));

        let s = historico(a).saude("c");
        assert_eq!(s.estado, "medindo");
        assert_eq!(s.variacao, None);
    }

    #[test]
    fn consumo_maior_agora_e_piora() {
        let mut a = Vec::new();
        for dia in [29i64, 27, 25, 23, 21, 19, 17, 15, 13, 11, 9] {
            a.extend(sessao(dia * 24, 4, 100, 60));
        }
        for dia in [5i64, 4, 3, 2, 1] {
            a.extend(sessao(dia * 24, 4, 100, 20));
        }

        let s = historico(a).saude("c");
        assert_eq!(s.estado, "piorando");
        assert_eq!(s.variacao, Some(100), "10 pontos/h contra 20 pontos/h");
    }

    #[test]
    fn consumo_parecido_e_estavel() {
        let mut a = Vec::new();
        for dia in [29i64, 27, 25, 23, 21, 19, 17, 15, 13, 11, 9, 5, 4, 3, 2, 1] {
            a.extend(sessao(dia * 24, 4, 100, 60));
        }

        let s = historico(a).saude("c");
        assert_eq!(s.estado, "estavel");
        assert_eq!(s.variacao, Some(0));
    }

    #[test]
    fn sem_dados_na_semana_volta_a_medir() {
        let mut a = Vec::new();
        for dia in [29i64, 27, 25, 23, 21, 19, 17] {
            a.extend(sessao(dia * 24, 4, 100, 60));
        }

        let s = historico(a).saude("c");
        assert_eq!(s.estado, "medindo", "sem descarga recente nao da para comparar");
    }

    #[test]
    fn o_historico_vai_e_volta_do_texto_com_o_visto_por_ultimo() {
        let agora = tempo::agora() / 1000 * 1000;
        let mut h = historico(vec![com_via(agora - HORA, 70, Via::Bluetooth)]);
        h.anotar_jogo(agora - MINUTO, &jogo("HADES"));
        h.anotar_visto("c", agora);

        let volta = History::de_texto(&h.em_texto().unwrap(), agora).unwrap();
        assert_eq!(volta.serie("c").len(), 1);
        assert_eq!(volta.jogos[0].nome, "HADES");
        assert_eq!(volta.vistos["c"], agora);
        assert!(!volta.precisa_salvar());
    }

    #[test]
    fn texto_cortado_nao_vira_historico_vazio() {
        let agora = tempo::agora();
        let inteiro = historico(sessao(4, 3, 100, 55)).em_texto().unwrap();
        assert!(History::de_texto(&inteiro, agora).is_some());
        assert!(History::de_texto(&inteiro[..inteiro.len() / 2], agora).is_none());
        assert!(History::de_texto("", agora).is_none());
    }

    #[test]
    fn o_que_foi_medido_sem_o_arquivo_se_junta_ao_que_estava_nele() {
        let agora = tempo::agora();
        let mut do_disco = com_jogos(sessao(30, 3, 100, 55), &["ELDEN RING"]);
        let antes = do_disco.serie("c").len();

        let mut da_memoria = historico(vec![com_via(agora, 50, Via::Bluetooth)]);
        da_memoria.anotar_jogo(agora, &jogo("HADES"));
        do_disco.absorver(da_memoria);

        assert_eq!(do_disco.serie("c").len(), antes + 1);
        assert_eq!(do_disco.serie("c").last().unwrap().p, 50);
        assert_eq!(do_disco.nome_do_jogo(do_disco.partidas[0].jogo), Some("HADES"));
        assert!(do_disco.precisa_salvar());
    }

    #[test]
    fn a_poda_tira_o_que_passou_de_trinta_dias() {
        let agora = tempo::agora();
        let h = historico(vec![amostra(agora - 40 * DIA_MS, 80), amostra(agora - HORA, 70)]);
        let volta = History::de_texto(&h.em_texto().unwrap(), agora).unwrap();
        assert_eq!(volta.serie("c").len(), 1);
        assert!(volta.precisa_salvar());
    }

    #[test]
    fn a_data_errada_do_windows_nao_apaga_o_historico_inteiro() {
        let agora = tempo::agora();
        let texto = historico(sessao(4, 3, 100, 55)).em_texto().unwrap();
        let volta = History::de_texto(&texto, agora + 365 * DIA_MS).unwrap();
        assert_eq!(volta.serie("c").len(), 19);
        assert!(!volta.precisa_salvar(), "nem marcou para gravar por cima");
    }

    #[test]
    fn com_o_relogio_no_passado_nada_e_apagado() {
        let agora = tempo::agora();
        let texto = historico(sessao(4, 3, 100, 55)).em_texto().unwrap();
        let volta = History::de_texto(&texto, agora - 900 * DIA_MS).unwrap();
        assert_eq!(volta.serie("c").len(), 19);
    }

    #[test]
    fn amostra_no_futuro_nao_trava_a_serie() {
        let agora = tempo::agora();
        let mut h = historico(vec![com_via(agora + 3 * HORA, 70, Via::Bluetooth)]);
        for segundo in 0..10 {
            h.adicionar("c", 60, agora + segundo * 20_000, Via::Bluetooth);
        }
        assert_eq!(h.serie("c").len(), 2, "a mesma leitura entrou a cada consulta");

        h.marcar_desligado("c", 60, agora + 5 * MINUTO);
        assert!(h.serie("c")[1].desligado(), "o desligamento se perdeu");
        assert_eq!(h.serie("c")[2].p, 70, "o ponto futuro continua guardado");
    }

    #[test]
    fn a_ultima_leitura_nao_e_a_que_ainda_nao_aconteceu() {
        let agora = tempo::agora();
        let h = historico(vec![amostra(agora - HORA, 60), amostra(agora + 3 * HORA, 90)]);
        assert_eq!(h.ultimo("c").unwrap().p, 60);
    }

    #[test]
    fn a_partida_com_hora_no_futuro_nao_engole_a_de_agora() {
        let agora = tempo::agora();
        let mut h = historico(Vec::new());
        h.anotar_jogo(agora + 3 * HORA, &jogo("HADES"));
        h.anotar_jogo(agora, &jogo("HADES"));
        h.anotar_jogo(agora + MINUTO, &jogo("HADES"));
        assert_eq!(h.partidas.len(), 2);
        assert_eq!(h.partidas[1].fim - h.partidas[1].inicio, MINUTO);
    }

    fn ligado_e_visto(ha: i64) -> (History, i64) {
        let agora = tempo::agora();
        let mut h = historico(vec![
            com_via(agora - ha - HORA, 80, Via::Bluetooth),
            com_via(agora - ha - 20 * MINUTO, 75, Via::Bluetooth),
        ]);
        h.vistos.insert("c".into(), agora - ha);
        (h, agora)
    }

    #[test]
    fn reabrir_o_app_logo_depois_continua_a_mesma_sessao() {
        let (mut h, agora) = ligado_e_visto(2 * MINUTO);
        h.retomar("c", agora, Via::Bluetooth);
        h.adicionar("c", 70, agora, Via::Bluetooth);
        assert_eq!(h.sessoes("c").len(), 1, "atualizar o app cortou a sessao em duas");
    }

    #[test]
    fn reabrir_horas_depois_fecha_a_sessao_na_hora_em_que_foi_vista() {
        let (mut h, agora) = ligado_e_visto(5 * HORA);
        h.retomar("c", agora, Via::Bluetooth);
        h.adicionar("c", 70, agora, Via::Bluetooth);
        h.adicionar("c", 65, agora + 30 * MINUTO, Via::Bluetooth);
        let s = h.sessoes("c");
        assert_eq!(s.len(), 2, "as horas com o PC desligado viraram uso");
        assert_eq!(s[1].fim, agora - 5 * HORA);
    }

    #[test]
    fn reabrir_com_o_controle_desligado_ou_no_cabo_tambem_fecha_a_sessao() {
        for modo in [Via::Desligado, Via::Cabo] {
            let (mut h, agora) = ligado_e_visto(MINUTO);
            h.retomar("c", agora, modo);
            assert!(h.serie("c").last().unwrap().desligado(), "{modo:?}");
        }
    }

    #[test]
    fn quem_ja_tinha_desligado_nao_ganha_outra_marca_ao_reabrir() {
        let (mut h, agora) = ligado_e_visto(3 * HORA);
        h.marcar_desligado("c", 75, agora - 3 * HORA + 2_000);
        let antes = h.serie("c").len();
        h.retomar("c", agora, Via::Desligado);
        assert_eq!(h.serie("c").len(), antes);
    }

    #[test]
    fn o_salto_do_relogio_fecha_a_sessao_antes_da_leitura_nova() {
        let agora = tempo::agora();
        let mut h = historico(vec![
            com_via(agora - 6 * HORA, 80, Via::Bluetooth),
            com_via(agora - 5 * HORA, 70, Via::Bluetooth),
            com_via(agora, 70, Via::Bluetooth),
        ]);
        h.encerrar("c", agora - 5 * HORA + MINUTO);
        let trechos = descargas(h.serie("c"));
        assert_eq!(trechos.len(), 1);
        assert!(trechos[0].horas < 1.1, "as horas dormidas entraram: {}", trechos[0].horas);
    }

    #[test]
    fn desligar_no_instante_da_leitura_ainda_deixa_marca() {
        let agora = tempo::agora();
        let mut h = historico(Vec::new());
        h.adicionar("c", 70, agora, Via::Bluetooth);
        h.marcar_desligado("c", 70, agora);
        assert!(h.serie("c").last().unwrap().desligado());
    }

    #[test]
    fn o_visto_por_ultimo_pede_gravacao_de_tempos_em_tempos() {
        let agora = tempo::agora();
        let mut h = historico(vec![com_via(agora - HORA, 70, Via::Bluetooth)]);
        h.vistos_gravados.insert("c".into(), agora);
        h.anotar_visto("c", agora + 2_000);
        assert!(!h.precisa_salvar());
        h.anotar_visto("c", agora + 6 * MINUTO);
        assert!(h.precisa_salvar());
    }

    #[test]
    fn um_degrau_de_cinco_pontos_nao_sustenta_uma_projecao() {
        let agora = tempo::agora();
        let mut a = sessao(30, 5, 90, 60);
        a.extend([
            com_via(agora - 21 * MINUTO, 80, Via::Bluetooth),
            com_via(agora - MINUTO, 75, Via::Bluetooth),
        ]);
        let taxa = historico(a).consumo_por_hora("c").expect("ha a media da semana");
        assert!((5.5..7.0).contains(&taxa), "vinte minutos viraram quinze por hora: {taxa}");
    }

    #[test]
    fn o_trecho_de_agora_e_medido_da_primeira_a_ultima_queda() {
        let agora = tempo::agora();
        let a = vec![
            com_via(agora - 125 * MINUTO, 80, Via::Bluetooth),
            com_via(agora - 120 * MINUTO, 75, Via::Bluetooth),
            com_via(agora - 60 * MINUTO, 70, Via::Bluetooth),
            com_via(agora, 65, Via::Bluetooth),
        ];
        let taxa = historico(a).consumo_por_hora("c").expect("duas quedas medidas");
        assert!((taxa - 5.0).abs() < 0.01, "o pedaco do primeiro degrau entrou na conta: {taxa}");
    }

    fn semana_em_degraus_de_dez(minutos_por_dia: i64) -> History {
        semana_em_degraus(minutos_por_dia, |carga| (carga / 10 * 10 + 5).min(100))
    }

    fn semana_em_degraus(minutos_por_dia: i64, lida: fn(i32) -> i32) -> History {
        const MINUTOS_POR_PONTO: i64 = 6;
        let agora = tempo::agora();
        let mut h = historico(Vec::new());
        let mut jogados = 0;
        for dia in (1..=6).rev() {
            let inicio = agora - dia * 24 * HORA;
            for minuto in 0..minutos_por_dia {
                let carga = 100 - (jogados / MINUTOS_POR_PONTO) as i32;
                h.adicionar("c", lida(carga), inicio + minuto * MINUTO, Via::SemFio);
                jogados += 1;
            }
            let ultima = h.ultimo("c").unwrap().p;
            h.marcar_desligado("c", ultima, inicio + minutos_por_dia * MINUTO);
        }
        h
    }

    #[test]
    fn degraus_de_dez_nao_inflam_a_media_da_semana() {
        for minutos_por_dia in [70, 80, 90] {
            let taxa = semana_em_degraus_de_dez(minutos_por_dia)
                .consumo_por_hora("c")
                .expect("ha a media da semana");
            assert!(
                (8.0..=12.5).contains(&taxa),
                "{minutos_por_dia} min por dia: gasta 10 por hora e a conta deu {taxa}"
            );
        }
    }

    fn sessao_em_degraus_de_vinte(horas: i64, gasto_por_hora: i64) -> History {
        let agora = tempo::agora();
        let mut h = historico(Vec::new());
        for minuto in 0..horas * 60 {
            let carga = 100 - (minuto * gasto_por_hora / 60) as i32;
            let quando = agora - (horas * 60 - minuto) * MINUTO;
            h.adicionar("c", (carga + 19) / 20 * 20, quando, Via::SemFio);
        }
        h
    }

    #[test]
    fn degraus_de_vinte_so_dao_consumo_entre_duas_quedas() {
        for (horas, gasto) in [(6, 10), (8, 10), (4, 20)] {
            let h = sessao_em_degraus_de_vinte(horas, gasto);
            let semana = h.consumo_da_semana("c").expect("ha duas quedas na sessao");
            assert!((semana - gasto as f64).abs() < 0.5, "gasta {gasto} e a conta deu {semana}");
        }
        assert_eq!(sessao_em_degraus_de_vinte(4, 10).consumo_por_hora("c"), None);

        for minutos_por_dia in [60, 70, 80, 90] {
            let h = semana_em_degraus(minutos_por_dia, |carga| (carga + 19) / 20 * 20);
            assert_eq!(h.consumo_por_hora("c"), None, "uma queda por dia nao mede nada");
        }
    }

    #[test]
    fn um_degrau_que_vai_e_volta_nao_e_troca_de_bateria() {
        let agora = tempo::agora();
        let serie = |cargas: &[i32]| -> Vec<Amostra> {
            let inicio = agora - HORA;
            let passo =
                |(i, p): (usize, &i32)| com_via(inicio + i as i64 * 3 * MINUTO, *p, Via::SemFio);
            cargas.iter().enumerate().map(passo).collect()
        };
        assert_eq!(ultima_troca(&serie(&[60, 40, 60, 60])), None);
        assert_eq!(ultima_troca(&serie(&[60, 40, 40, 60, 40])), None);
        assert!(ultima_troca(&serie(&[40, 20, 100, 100])).is_some(), "pilha nova");
        assert!(ultima_troca(&serie(&[13, 12, 40, 40])).is_some(), "pilha usada");
        assert!(ultima_troca(&serie(&[60, 60, 38, 38, 55])).is_some(), "Xbox lido de um em um");
        assert!(ultima_troca(&serie(&[100, 40, 100])).is_some(), "subida maior que um degrau");
    }

    #[test]
    fn a_carga_parada_em_100_nao_dilui_a_media_de_quem_informa_de_um_em_um() {
        let agora = tempo::agora();
        let mut h = historico(Vec::new());
        for minuto in 0..8 * 60 {
            let gastando = (minuto - 3 * 60).max(0);
            let carga = 100 - (gastando * 8 / 60) as i32;
            h.adicionar("c", carga, agora - (8 * 60 - minuto) * MINUTO, Via::Bluetooth);
        }
        let taxa = h.consumo_da_semana("c").expect("ha a media da semana");
        assert!((7.5..=8.5).contains(&taxa), "gasta 8 por hora e a conta deu {taxa}");
    }

    #[test]
    fn o_cabo_com_carga_nao_se_mistura_com_a_sessao_seguinte() {
        let agora = tempo::agora();
        let h = historico(vec![
            com_via(agora - 200 * MINUTO, 45, Via::Cabo),
            com_via(agora - 160 * MINUTO, 75, Via::Cabo),
            com_via(agora - 120 * MINUTO, 95, Via::Cabo),
            com_via(agora - 119 * MINUTO, 95, Via::SemFio),
            com_via(agora - 60 * MINUTO, 85, Via::SemFio),
            com_via(agora, 75, Via::SemFio),
        ]);
        let sessoes = h.sessoes("c");
        assert_eq!(sessoes.len(), 1, "carregar nao e jogar");
        assert_eq!((sessoes[0].de, sessoes[0].ate), (95, 75));
    }

    #[test]
    fn a_carga_cheia_vem_da_semana_e_nao_da_sessao() {
        let mut a = sessao(30, 5, 90, 40);
        a.extend(sessao(2, 1, 80, 60));
        let h = historico(a);
        let agora_mesmo = h.consumo_por_hora("c").unwrap();
        let cheia = h.saude("c").carga_cheia_minutos.unwrap();
        assert!(agora_mesmo > 15.0, "o trecho de agora gasta vinte por hora: {agora_mesmo}");
        assert!((500..=540).contains(&cheia), "70 pontos em 6 h dao 8h34 de carga: {cheia}");
    }

    #[test]
    fn video_no_navegador_nao_batiza_a_sessao() {
        let mut h = com_jogos(jogando(4, 3, 100, 55, 0), &["Brave Browser"]);
        h.jogos[0].caminho = "C:/Program Files/Brave/brave.exe".into();
        assert_eq!(h.sessoes("c")[0].jogo, None);
        assert_eq!(h.jogos.len(), 1, "o que foi gravado continua la");
    }

    #[test]
    fn o_jogo_que_mudou_de_pasta_ganha_o_caminho_novo() {
        let mut h = com_jogos(Vec::new(), &["HADES"]);
        let novo = Jogo { nome: "HADES".into(), caminho: PathBuf::from("Z:/novo/hades.exe") };
        assert_eq!(h.indice_do_jogo(&novo), 0);
        assert_eq!(h.jogos[0].caminho, "Z:/novo/hades.exe");
    }

    #[test]
    fn o_caminho_que_ainda_existe_nao_alterna_com_o_do_outro_programa() {
        let existente = std::env::current_exe().unwrap().to_string_lossy().to_string();
        let mut h = com_jogos(Vec::new(), &["HADES"]);
        h.jogos[0].caminho = existente.clone();
        h.indice_do_jogo(&jogo("HADES"));
        assert_eq!(h.jogos[0].caminho, existente);
        assert!(!h.precisa_salvar());
    }

    #[test]
    fn a_tabela_guarda_so_os_jogos_que_o_historico_ainda_cita() {
        let agora = tempo::agora();
        let mut h = com_jogos(
            vec![Amostra { jogo: Some(3), ..amostra(agora - HORA, 70) }],
            &["SAIU", "HADES", "SAIU TAMBEM", "ELDEN RING"],
        );
        h.partidas.push(Partida { inicio: agora - HORA, fim: agora, jogo: 1, tela: None });

        let volta = History::de_texto(&h.em_texto().unwrap(), agora).unwrap();
        let nomes: Vec<&str> = volta.jogos.iter().map(|j| j.nome.as_str()).collect();
        assert_eq!(nomes, ["HADES", "ELDEN RING"]);
        assert_eq!(volta.nome_do_jogo(volta.partidas[0].jogo), Some("HADES"));
        assert_eq!(volta.nome_do_jogo(volta.serie("c")[0].jogo.unwrap()), Some("ELDEN RING"));
        assert!(volta.precisa_salvar());
    }

    #[test]
    fn dois_controles_trocam_de_chave_sem_misturar_as_series() {
        let agora = tempo::agora();
        let mut h = History::default();
        h.adicionar("xinput:0", 80, agora, Via::SemFio);
        h.adicionar("xinput:1", 30, agora, Via::SemFio);
        h.trocar_chaves(&[
            ("xinput:0".into(), "xinput:1".into()),
            ("xinput:1".into(), "xinput:0".into()),
        ]);
        assert_eq!(h.serie("xinput:0")[0].p, 30);
        assert_eq!(h.serie("xinput:1")[0].p, 80);
    }
}
