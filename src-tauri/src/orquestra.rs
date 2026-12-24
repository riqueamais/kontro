use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::atalho::{EscolhaAMao, Momento, Validade};
use crate::configuracoes::{Limiares, OverlayMode, Settings};
use crate::janelas;
use crate::modelo::{descrever_autonomia, EstadoDoControle, Via};
use crate::monitor::ESPERA_DE_CONFIRMACAO_MS;
use crate::tela;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AvisoDeLigacao {
    Conectou,
    Desconectou,
    TrocouDeVia,
}

const DOIS_CICLOS_MS: u64 = 4_000;

const ESPERA_DO_AVISO: Duration = Duration::from_secs(10);

const ESPERA_DO_AVISO_POR_BLUETOOTH: Duration =
    Duration::from_millis(ESPERA_DE_CONFIRMACAO_MS as u64 + DOIS_CICLOS_MS);

const CARENCIA_DA_ABERTURA: Duration = Duration::from_secs(6);

const TEMPO_DE_UM_AVISO_NA_TELA: Duration = Duration::from_millis(4_300);

const INTERVALO_ENTRE_REAFIRMACOES: Duration = Duration::from_secs(1);

const REAFIRMACOES_ANTES_DE_DESISTIR: u8 = 3;

#[derive(Default)]
struct Topo {
    tentativas: u8,
    ultima: Option<Instant>,
    desistiu: bool,
}

#[derive(Default)]
struct JaAvisado {
    limiares: Vec<i32>,
    tempo: Option<(i32, i32)>,
}

#[derive(Debug, PartialEq)]
enum AvisoDeCarga {
    Limiar(i32),
    Tempo(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ligacao {
    via: Via,
    incerta: bool,
}

impl Ligacao {
    fn de(estado: &EstadoDoControle) -> Self {
        Ligacao { via: estado.via, incerta: estado.cabo_incerto }
    }
}

const DESLIGADO: Ligacao = Ligacao { via: Via::Desligado, incerta: false };

#[derive(Debug, PartialEq)]
enum Transicao {
    Nenhuma,
    EsperarACarga,
    Avisar(AvisoDeLigacao),
}

pub struct Orquestrador {
    aberto_em: Option<Instant>,
    vias: HashMap<String, Ligacao>,
    conexoes_a_avisar: HashMap<String, Instant>,
    fila: VecDeque<(String, AvisoDeLigacao)>,
    na_tela: Option<(String, Instant)>,
    avisados: HashMap<String, JaAvisado>,
    topo: Topo,
}

impl Orquestrador {
    pub fn novo() -> Self {
        Orquestrador {
            aberto_em: None,
            vias: HashMap::new(),
            conexoes_a_avisar: HashMap::new(),
            fila: VecDeque::new(),
            na_tela: None,
            avisados: HashMap::new(),
            topo: Topo::default(),
        }
    }

    pub fn primeiro_plano_mudou(&mut self, app: &AppHandle) {
        self.topo = Topo::default();
        crate::marcar_coberta(app, None);
    }

    pub fn reafirmar_topo(&mut self, app: &AppHandle) {
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

        let Some(compartilhado) = app.try_state::<Arc<crate::Compartilhado>>() else { return };
        let Some(valor) = compartilhado.pilula.get().copied() else { return };
        let pilula = janelas::hwnd_de_valor(valor);

        if !unsafe { IsWindowVisible(pilula).as_bool() } {
            if self.topo.tentativas > 0 || self.topo.desistiu {
                self.topo = Topo::default();
            }
            crate::marcar_coberta(app, None);
            return;
        }

        let Some(ocluidor) = tela::alguem_por_cima(pilula) else {
            self.topo.tentativas = 0;
            self.topo.desistiu = false;
            crate::marcar_coberta(app, None);
            return;
        };

        if self.topo.desistiu {
            return;
        }
        if self.topo.ultima.is_some_and(|u| u.elapsed() < INTERVALO_ENTRE_REAFIRMACOES) {
            return;
        }

        if self.topo.tentativas >= REAFIRMACOES_ANTES_DE_DESISTIR {
            self.topo.desistiu = true;
            let nome = crate::jogo::executavel_de(ocluidor)
                .map(|c| crate::jogo::batizar(&c))
                .unwrap_or_else(|| "Outro programa".into());
            crate::marcar_coberta(app, Some(nome));
            return;
        }

        self.topo.tentativas += 1;
        self.topo.ultima = Some(Instant::now());
        if let Some(janela) = app.get_webview_window(janelas::SOBREPOSICAO) {
            let _ = app.run_on_main_thread(move || janelas::vestir_estilos(&janela));
        }
    }

    pub fn reavaliar(
        &mut self,
        app: &AppHandle,
        principal: &EstadoDoControle,
        todos: &[EstadoDoControle],
        cfg: &Settings,
        mao: Option<EscolhaAMao>,
        solta: bool,
        tela_cheia: bool,
        previa: bool,
    ) {
        self.sobreposicao(app, principal, cfg, mao, solta, tela_cheia, previa);
        self.reafirmar_topo(app);
        for estado in todos {
            self.ligacao(estado, cfg);
            self.carga(app, estado, cfg);
        }
        self.mostrar_o_proximo(app, todos, cfg);
    }

    fn sobreposicao(
        &self,
        app: &AppHandle,
        estado: &EstadoDoControle,
        cfg: &Settings,
        mao: Option<EscolhaAMao>,
        solta: bool,
        tela_cheia: bool,
        previa: bool,
    ) {
        if crate::saindo(app) {
            return;
        }
        let Some(janela) = app.get_webview_window(janelas::SOBREPOSICAO) else { return };

        if solta {
            if !janela.is_visible().unwrap_or(false) {
                janelas::mostrar_por_cima_da_thread_da_interface(app, janela);
                let _ = app.emit("kontro://pilula-apareceu", ());
            }
            return;
        }

        let jogo = tela_cheia.then(tela::programa_em_tela_cheia).flatten();
        if let (Some(processo), Some(c)) = (jogo, app.try_state::<Arc<crate::Compartilhado>>()) {
            *c.partida.lock().unwrap() = Some(processo);
        }

        let ligada = cfg.overlay_mode != OverlayMode::Desligada;
        let tem_leitura = estado.via != Via::Desligado;
        let momento_de_jogo = cfg.overlay_mode == OverlayMode::Sempre || tela_cheia;

        let ajustando = previa
            && app
                .get_webview_window(janelas::PRINCIPAL)
                .and_then(|j| j.is_focused().ok())
                .unwrap_or(false);

        let critico = !estado.carregando
            && !estado.leitura_antiga
            && estado.preenchimento.map(|p| p <= cfg.critical_threshold).unwrap_or(false);

        let automatico = ligada && tem_leitura && (momento_de_jogo || critico);
        let mao =
            mao.and_then(|e| escolha_que_vale(app, e, jogo, !ligada, tem_leitura, automatico));

        let mostrar = match mao {
            Some(escolha) => escolha.mostrar,
            None => automatico || (ligada && ajustando),
        };

        if mostrar {
            janelas::posicionar_sobreposicao(app, cfg, tela_cheia);
            if !janela.is_visible().unwrap_or(false) {
                janelas::mostrar_por_cima_da_thread_da_interface(app, janela);
                let _ = app.emit("kontro://pilula-apareceu", ());
            }
        } else if janela.is_visible().unwrap_or(false) {
            let _ = app.emit("kontro://pilula-vai-sumir", ());
        }
    }

    fn ligacao(&mut self, estado: &EstadoDoControle, cfg: &Settings) {
        let abrindo = na_abertura(&mut self.aberto_em, Instant::now());
        let chave = &estado.chave;
        let agora = Ligacao::de(estado);
        let antes = self.vias.insert(chave.clone(), agora).unwrap_or(DESLIGADO);

        if !cfg.connect_toast_enabled {
            self.conexoes_a_avisar.remove(chave);
            return;
        }

        if !abrindo {
            match transicao(antes, agora) {
                Transicao::Nenhuma => {}
                Transicao::EsperarACarga => {
                    self.conexoes_a_avisar.insert(chave.clone(), Instant::now());
                }
                Transicao::Avisar(assunto) => {
                    let sem_anuncio = self.conexoes_a_avisar.remove(chave).is_some();
                    if !(sem_anuncio && era_so_o_receptor(antes, agora)) {
                        enfileirar(&mut self.fila, chave, assunto);
                    }
                }
            }
        }

        let Some(desde) = self.conexoes_a_avisar.get(chave) else { return };
        let tem_carga = !estado.leitura_antiga && estado.preenchimento.is_some();
        if tem_carga || desde.elapsed() > espera_pela_carga(estado.via) {
            self.conexoes_a_avisar.remove(chave);
            enfileirar(&mut self.fila, chave, AvisoDeLigacao::Conectou);
        }
    }

    fn mostrar_o_proximo(&mut self, app: &AppHandle, todos: &[EstadoDoControle], cfg: &Settings) {
        if crate::saindo(app) {
            return;
        }
        if !cfg.connect_toast_enabled {
            self.fila.clear();
            return;
        }
        let ocupada = self
            .na_tela
            .as_ref()
            .filter(|(_, desde)| desde.elapsed() < TEMPO_DE_UM_AVISO_NA_TELA)
            .map(|(chave, _)| chave.as_str());
        let Some((chave, assunto)) = proximo_da_fila(&mut self.fila, ocupada) else { return };
        let Some(estado) = todos.iter().find(|e| e.chave == chave) else { return };
        if (estado.via == Via::Desligado) != (assunto == AvisoDeLigacao::Desconectou) {
            return;
        }

        if assunto != AvisoDeLigacao::Desconectou && estado.leitura_antiga {
            mostrar_aviso(app, &estado.sem_carga(), cfg, assunto);
        } else {
            mostrar_aviso(app, estado, cfg, assunto);
        }
        self.na_tela = Some((chave, Instant::now()));
    }

    fn carga(&mut self, app: &AppHandle, estado: &EstadoDoControle, cfg: &Settings) {
        if !cfg.notifications_enabled || estado.via == Via::Desligado {
            return;
        }
        let Some(pct) = carga_que_pede_aviso(estado) else { return };

        let ja_avisado = self.avisados.entry(estado.chave.clone()).or_default();
        let minutos = estado.autonomia_minutos;
        let Some(aviso) = decidir_aviso(ja_avisado, pct, minutos, cfg.limiares(), cfg.warn_minutes)
        else {
            return;
        };

        let nome = if estado.nome.trim().is_empty() { "O controle" } else { estado.nome.as_str() };
        let (titulo, corpo) = match aviso {
            AvisoDeCarga::Limiar(limite) => {
                let titulo =
                    if limite == cfg.critical_threshold { "Carga crítica" } else { "Carga baixa" };
                let corpo = match minutos {
                    Some(m) => format!("{nome} está com {pct}% · {}.", descrever_autonomia(m)),
                    None => format!("{nome} está com {pct}% de carga."),
                };
                (titulo, corpo)
            }
            AvisoDeCarga::Tempo(m) => {
                ("Falta pouco", format!("{nome} tem {} e {pct}% de carga.", descrever_autonomia(m)))
            }
        };

        let imagem = crate::avisos::imagem_do_nivel(estado, cfg.limiares());
        crate::avisos::mostrar(app, titulo, &corpo, imagem);
    }
}

fn carga_que_pede_aviso(estado: &EstadoDoControle) -> Option<i32> {
    let gastando = !estado.leitura_antiga && !estado.carregando;
    estado.percentual.filter(|_| estado.tem_numero && gastando)
}

fn transicao(antes: Ligacao, depois: Ligacao) -> Transicao {
    let so_ficou_sabendo = matches!(
        (antes, depois),
        (Ligacao { incerta: true, .. }, Ligacao { via: Via::SemFio, .. })
            | (Ligacao { via: Via::SemFio, .. }, Ligacao { incerta: true, .. })
    );
    match (antes.via, depois.via) {
        (a, d) if a == d || so_ficou_sabendo => Transicao::Nenhuma,
        (_, Via::Desligado) => Transicao::Avisar(AvisoDeLigacao::Desconectou),
        (Via::Desligado, _) => Transicao::EsperarACarga,
        _ => Transicao::Avisar(AvisoDeLigacao::TrocouDeVia),
    }
}

fn era_so_o_receptor(antes: Ligacao, depois: Ligacao) -> bool {
    antes.incerta && depois.via == Via::Desligado
}

fn na_abertura(primeira: &mut Option<Instant>, agora: Instant) -> bool {
    agora.duration_since(*primeira.get_or_insert(agora)) < CARENCIA_DA_ABERTURA
}

fn espera_pela_carga(via: Via) -> Duration {
    if via == Via::Bluetooth {
        ESPERA_DO_AVISO_POR_BLUETOOTH
    } else {
        ESPERA_DO_AVISO
    }
}

fn enfileirar(fila: &mut VecDeque<(String, AvisoDeLigacao)>, chave: &str, assunto: AvisoDeLigacao) {
    fila.retain(|(outra, _)| outra != chave);
    fila.push_back((chave.to_string(), assunto));
}

fn proximo_da_fila(
    fila: &mut VecDeque<(String, AvisoDeLigacao)>,
    na_tela: Option<&str>,
) -> Option<(String, AvisoDeLigacao)> {
    let posicao = match na_tela {
        Some(ocupada) => fila.iter().position(|(chave, _)| chave == ocupada)?,
        None => 0,
    };
    fila.remove(posicao)
}

fn escolha_que_vale(
    app: &AppHandle,
    escolha: EscolhaAMao,
    jogo: Option<u32>,
    modo_desligada: bool,
    ligado: bool,
    automatico: bool,
) -> Option<EscolhaAMao> {
    let partida_viva = escolha.partida.is_some_and(tela::processo_vivo);
    let momento = Momento { modo_desligada, ligado, jogo, partida_viva, automatico };
    let (guardar, vale) = match escolha.conferir(&momento) {
        Validade::Vale(atual) => (Some(atual), Some(atual)),
        Validade::Suspensa => (Some(escolha), None),
        Validade::Acabou => (None, None),
    };

    if let Some(compartilhado) = app.try_state::<Arc<crate::Compartilhado>>() {
        let mut guardada = compartilhado.sobreposicao_a_mao.lock().unwrap();
        if *guardada == Some(escolha) {
            *guardada = guardar;
        }
    }
    vale
}

#[derive(Serialize, Clone)]
struct Pacote<'a> {
    assunto: AvisoDeLigacao,
    estado: &'a EstadoDoControle,
}

fn mostrar_aviso(
    app: &AppHandle,
    estado: &EstadoDoControle,
    cfg: &Settings,
    assunto: AvisoDeLigacao,
) {
    let Some(janela) = app.get_webview_window(janelas::AVISO) else { return };

    janelas::posicionar_aviso(app, cfg);
    janelas::mostrar_por_cima_da_thread_da_interface(app, janela);
    let _ = app.emit("kontro://aviso", Pacote { assunto, estado });
}

const SUBIDA_QUE_REARMA: i32 = 5;

fn decidir_aviso(
    ja_avisado: &mut JaAvisado,
    pct: i32,
    minutos: Option<i64>,
    limiares: Limiares,
    warn_minutes: i32,
) -> Option<AvisoDeCarga> {
    ja_avisado.limiares.retain(|limite| pct <= limite + SUBIDA_QUE_REARMA);
    ja_avisado.tempo = ja_avisado
        .tempo
        .filter(|(prazo, carga)| *prazo == warn_minutes && pct <= carga + SUBIDA_QUE_REARMA);

    let acabando = minutos.filter(|m| warn_minutes > 0 && *m <= i64::from(warn_minutes));
    let por_tempo = acabando.filter(|_| ja_avisado.tempo.is_none());
    if por_tempo.is_some() {
        ja_avisado.tempo = Some((warn_minutes, pct));
    }

    let cruzados: Vec<i32> = [limiares.critico, limiares.aviso]
        .into_iter()
        .filter(|limite| pct <= *limite && !ja_avisado.limiares.contains(limite))
        .collect();
    let mais_urgente = cruzados.iter().copied().min();
    ja_avisado.limiares.extend(cruzados);

    mais_urgente.map(AvisoDeCarga::Limiar).or(por_tempo.map(AvisoDeCarga::Tempo))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::modelo::{Bruto, Precisao};

    const LIMIARES: Limiares = Limiares { critico: 10, aviso: 20 };

    fn avisos_da_descida(ja: &mut JaAvisado, cargas: &[i32]) -> Vec<AvisoDeCarga> {
        cargas.iter().filter_map(|pct| decidir_aviso(ja, *pct, None, LIMIARES, 0)).collect()
    }

    use AvisoDeCarga::{Limiar, Tempo};

    #[test]
    fn a_carencia_conta_da_primeira_observacao_e_nao_da_abertura() {
        let mut primeira = None;
        let depois_de_um_ciclo_lento = Instant::now() + Duration::from_secs(30);
        assert!(na_abertura(&mut primeira, depois_de_um_ciclo_lento));
        assert!(na_abertura(&mut primeira, depois_de_um_ciclo_lento + Duration::from_secs(5)));
        assert!(!na_abertura(&mut primeira, depois_de_um_ciclo_lento + CARENCIA_DA_ABERTURA));
    }

    #[test]
    fn uma_queda_que_cruza_os_dois_limiares_avisa_uma_vez_so() {
        let mut ja = JaAvisado::default();
        assert_eq!(avisos_da_descida(&mut ja, &[25, 8, 8, 7]), [Limiar(10)]);
    }

    #[test]
    fn descer_em_degraus_avisa_cada_limiar_na_sua_vez() {
        let mut ja = JaAvisado::default();
        assert_eq!(avisos_da_descida(&mut ja, &[25, 18, 9]), [Limiar(20), Limiar(10)]);
    }

    #[test]
    fn carregar_rearma_e_a_proxima_queda_avisa_de_novo() {
        let mut ja = JaAvisado::default();
        assert_eq!(avisos_da_descida(&mut ja, &[8, 40, 8]), [Limiar(10), Limiar(10)]);
    }

    #[test]
    fn carregar_de_um_em_um_tambem_rearma() {
        let mut ja = JaAvisado::default();
        avisos_da_descida(&mut ja, &[8]);
        let subida: Vec<i32> = (9..=40).collect();
        assert_eq!(avisos_da_descida(&mut ja, &subida), []);
        assert_eq!(avisos_da_descida(&mut ja, &[20, 10]), [Limiar(20), Limiar(10)]);
    }

    #[test]
    fn oscilar_em_volta_do_limiar_nao_repete_o_aviso() {
        let mut ja = JaAvisado::default();
        assert_eq!(avisos_da_descida(&mut ja, &[20, 25, 20, 24, 19, 25, 20]), [Limiar(20)]);
    }

    #[test]
    fn cada_limiar_rearma_na_sua_propria_folga() {
        let mut ja = JaAvisado::default();
        avisos_da_descida(&mut ja, &[9]);
        assert_eq!(avisos_da_descida(&mut ja, &[16, 10]), [Limiar(10)], "o de 20 segue avisado");
    }

    fn por_tempo(ja: &mut JaAvisado, pct: i32, minutos: i64) -> Option<AvisoDeCarga> {
        decidir_aviso(ja, pct, Some(minutos), LIMIARES, 60)
    }

    #[test]
    fn falta_pouco_avisa_uma_vez_por_descarga() {
        let mut ja = JaAvisado::default();
        assert_eq!(por_tempo(&mut ja, 45, 61), None);
        assert_eq!(por_tempo(&mut ja, 40, 60), Some(Tempo(60)), "igual ao limite ja conta");
        assert_eq!(por_tempo(&mut ja, 35, 50), None);
        assert_eq!(por_tempo(&mut ja, 35, 90), None);
        assert_eq!(por_tempo(&mut ja, 35, 55), None, "a conta oscilou, a descarga e a mesma");
        assert_eq!(por_tempo(&mut ja, 46, 100), None);
        assert_eq!(por_tempo(&mut ja, 40, 58), Some(Tempo(58)), "carregou e desceu de novo");
    }

    #[test]
    fn no_mesmo_ciclo_so_sai_o_aviso_de_porcentagem() {
        let mut ja = JaAvisado::default();
        assert_eq!(por_tempo(&mut ja, 20, 45), Some(Limiar(20)));
        assert_eq!(por_tempo(&mut ja, 20, 45), None, "o de tempo nao vem dois segundos depois");
    }

    #[test]
    fn sem_prazo_ou_sem_medida_nao_ha_aviso_por_tempo() {
        let mut ja = JaAvisado::default();
        assert_eq!(decidir_aviso(&mut ja, 40, Some(1), LIMIARES, 0), None);
        assert_eq!(decidir_aviso(&mut ja, 40, None, LIMIARES, 60), None);
    }

    #[test]
    fn a_espera_do_aviso_passa_da_confirmacao_da_leitura() {
        let confirmacao = Duration::from_millis(ESPERA_DE_CONFIRMACAO_MS as u64);
        assert!(espera_pela_carga(Via::Bluetooth) >= confirmacao + Duration::from_secs(2));
    }

    #[test]
    fn cada_mudanca_de_ligacao_tem_o_seu_aviso() {
        use AvisoDeLigacao::{Desconectou, TrocouDeVia};
        let entre = |antes, depois| {
            transicao(
                Ligacao { via: antes, incerta: false },
                Ligacao { via: depois, incerta: false },
            )
        };
        assert_eq!(entre(Via::Cabo, Via::Cabo), Transicao::Nenhuma);
        assert_eq!(entre(Via::Desligado, Via::Bluetooth), Transicao::EsperarACarga);
        assert_eq!(entre(Via::Bluetooth, Via::Desligado), Transicao::Avisar(Desconectou));
        assert_eq!(entre(Via::Bluetooth, Via::Cabo), Transicao::Avisar(TrocouDeVia));
    }

    #[test]
    fn carregando_nao_pede_aviso_de_carga_baixa() {
        let com = |via, carregando, leitura_antiga| {
            carga_que_pede_aviso(&EstadoDoControle::montar(Bruto {
                via,
                carregando,
                leitura_antiga,
                percentual: Some(15),
                precisao: Precisao::Exata,
                ..Default::default()
            }))
        };
        assert_eq!(com(Via::Cabo, true, false), None);
        assert_eq!(com(Via::SemFio, false, true), None);
        assert_eq!(com(Via::SemFio, false, false), Some(15));
        assert_eq!(com(Via::Cabo, false, false), Some(15));
    }

    #[test]
    fn descobrir_que_o_receptor_e_sem_fio_nao_e_trocar_de_via() {
        use AvisoDeLigacao::{Desconectou, TrocouDeVia};
        let por_usb = Ligacao { via: Via::Cabo, incerta: true };
        let certa = |via| Ligacao { via, incerta: false };
        assert_eq!(transicao(por_usb, certa(Via::SemFio)), Transicao::Nenhuma);
        assert_eq!(transicao(certa(Via::SemFio), por_usb), Transicao::Nenhuma);
        assert_eq!(transicao(por_usb, certa(Via::Cabo)), Transicao::Nenhuma);
        assert_eq!(transicao(DESLIGADO, por_usb), Transicao::EsperarACarga);
        assert_eq!(transicao(por_usb, DESLIGADO), Transicao::Avisar(Desconectou));
        assert_eq!(transicao(certa(Via::Bluetooth), por_usb), Transicao::Avisar(TrocouDeVia));
    }

    #[test]
    fn receptor_que_se_revela_vazio_nao_desconectou_ninguem() {
        let por_usb = Ligacao { via: Via::Cabo, incerta: true };
        let sem_fio = Ligacao { via: Via::SemFio, incerta: false };
        assert!(era_so_o_receptor(por_usb, DESLIGADO));
        assert!(!era_so_o_receptor(sem_fio, DESLIGADO));
        assert!(!era_so_o_receptor(por_usb, sem_fio));
    }

    #[test]
    fn dois_avisos_juntos_saem_um_depois_do_outro() {
        use AvisoDeLigacao::{Conectou, Desconectou};
        let mut fila = VecDeque::new();
        enfileirar(&mut fila, "a", Conectou);
        enfileirar(&mut fila, "b", Conectou);
        enfileirar(&mut fila, "a", Desconectou);

        assert_eq!(proximo_da_fila(&mut fila, None), Some(("b".into(), Conectou)));
        assert_eq!(proximo_da_fila(&mut fila, Some("b")), None, "o de b ainda esta na tela");
        assert_eq!(proximo_da_fila(&mut fila, None), Some(("a".into(), Desconectou)));
        assert_eq!(proximo_da_fila(&mut fila, None), None);
    }

    #[test]
    fn a_novidade_do_mesmo_controle_troca_o_aviso_que_esta_na_tela() {
        let mut fila = VecDeque::new();
        enfileirar(&mut fila, "a", AvisoDeLigacao::Desconectou);
        assert!(proximo_da_fila(&mut fila, Some("a")).is_some());
    }
}
