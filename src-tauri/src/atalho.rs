use std::str::FromStr;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{Shortcut, ShortcutState};

use crate::configuracoes::Settings;
use crate::janelas;
use crate::modelo::Via;
use crate::tela;
use crate::Compartilhado;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EscolhaAMao {
    pub mostrar: bool,
    pub partida: Option<u32>,
    pub com_controle: bool,
}

pub struct Momento {
    pub modo_desligada: bool,
    pub ligado: bool,
    pub jogo: Option<u32>,
    pub partida_viva: bool,
    pub automatico: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Validade {
    Vale(EscolhaAMao),
    Suspensa,
    Acabou,
}

impl EscolhaAMao {
    pub fn conferir(self, momento: &Momento) -> Validade {
        if momento.modo_desligada {
            return Validade::Vale(self);
        }

        let partida_acabou = match self.partida {
            Some(_) => !momento.partida_viva,
            None => momento.jogo.is_some(),
        };
        let controle_saiu =
            self.com_controle && !momento.ligado && (self.mostrar || self.partida.is_none());
        let ja_e_o_automatico = self.mostrar && momento.automatico;
        if partida_acabou || controle_saiu || ja_e_o_automatico {
            return Validade::Acabou;
        }

        if momento.jogo.is_some() && momento.jogo != self.partida {
            return Validade::Suspensa;
        }
        Validade::Vale(EscolhaAMao { com_controle: self.com_controle || momento.ligado, ..self })
    }
}

enum Acao {
    MostrarOuEsconder,
    SoltarOuPrender,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Atalho {
    Mostrar,
    Mover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Motivo {
    Invalida,
    EmUso,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recusa {
    pub atalho: Atalho,
    pub combinacao: String,
    pub motivo: Motivo,
}

pub fn combinacao(texto: &str) -> Option<Shortcut> {
    let combinacao = Shortcut::from_str(texto.trim()).ok()?;
    if combinacao.mods.is_empty() {
        return None;
    }
    Some(combinacao)
}

pub fn sanear(texto: &str, padrao: &str) -> String {
    match combinacao(texto) {
        Some(_) => texto.trim().to_string(),
        None => padrao.to_string(),
    }
}

pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, atalho, evento| {
            if evento.state() != ShortcutState::Pressed {
                return;
            }
            match acao(app, atalho) {
                Some(Acao::SoltarOuPrender) => alternar_ajuste(app),
                Some(Acao::MostrarOuEsconder) => alternar(app),
                None => {}
            }
        })
        .build()
}

pub fn pausar(app: &AppHandle) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let _ = app.global_shortcut().unregister_all();
}

pub fn aplicar(app: &AppHandle, cfg: &Settings) -> Vec<Recusa> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;

    let gerenciador = app.global_shortcut();
    let _ = gerenciador.unregister_all();

    if !cfg.overlay_shortcut_enabled {
        return Vec::new();
    }

    let mut recusas = Vec::new();
    for (atalho, texto) in
        [(Atalho::Mostrar, &cfg.overlay_shortcut), (Atalho::Mover, &cfg.overlay_move_shortcut)]
    {
        let motivo = match combinacao(texto) {
            None => Some(Motivo::Invalida),
            Some(c) if gerenciador.register(c).is_err() => Some(Motivo::EmUso),
            Some(_) => None,
        };
        if let Some(motivo) = motivo {
            recusas.push(Recusa { atalho, combinacao: texto.clone(), motivo });
        }
    }
    recusas
}

pub fn devolver_as_invalidas(novas: &mut Settings, anterior: &Settings) -> Vec<Recusa> {
    let campos = [
        (Atalho::Mostrar, &mut novas.overlay_shortcut, &anterior.overlay_shortcut),
        (Atalho::Mover, &mut novas.overlay_move_shortcut, &anterior.overlay_move_shortcut),
    ];

    let mut recusas = Vec::new();
    for (atalho, campo, antes) in campos {
        if combinacao(campo).is_none() {
            let recusada = std::mem::replace(campo, antes.clone());
            recusas.push(Recusa { atalho, combinacao: recusada, motivo: Motivo::Invalida });
        }
    }
    recusas
}

pub fn aplicar_sem_perder_o_anterior(
    app: &AppHandle,
    novas: &mut Settings,
    anterior: &Settings,
) -> Vec<Recusa> {
    let mut recusas = aplicar(app, novas);

    let mut voltou = false;
    for recusa in &recusas {
        let (campo, antes) = match recusa.atalho {
            Atalho::Mostrar => (&mut novas.overlay_shortcut, &anterior.overlay_shortcut),
            Atalho::Mover => (&mut novas.overlay_move_shortcut, &anterior.overlay_move_shortcut),
        };
        if *campo != *antes {
            campo.clone_from(antes);
            voltou = true;
        }
    }

    if voltou {
        for recusa in aplicar(app, novas) {
            if !recusas.iter().any(|r| r.atalho == recusa.atalho) {
                recusas.push(recusa);
            }
        }
    }
    recusas
}

fn acao(app: &AppHandle, atalho: &Shortcut) -> Option<Acao> {
    let compartilhado = app.try_state::<Arc<Compartilhado>>()?;
    let cfg = compartilhado.config.lock().unwrap().clone();

    if combinacao(&cfg.overlay_move_shortcut).as_ref() == Some(atalho) {
        return Some(Acao::SoltarOuPrender);
    }
    if combinacao(&cfg.overlay_shortcut).as_ref() == Some(atalho) {
        return Some(Acao::MostrarOuEsconder);
    }
    None
}

pub(crate) fn alternar(app: &AppHandle) {
    let Some(compartilhado) = app.try_state::<Arc<Compartilhado>>() else {
        return;
    };

    let Some(janela) = app.get_webview_window(janelas::SOBREPOSICAO) else {
        return;
    };

    let solta = *compartilhado.sobreposicao_solta.lock().unwrap();
    if solta {
        crate::soltar_sobreposicao(app, false);
    }

    let visivel = janela.is_visible().unwrap_or(false);
    let alvo = !visivel;

    let em_andamento = *compartilhado.partida.lock().unwrap();
    let partida = tela::programa_em_tela_cheia()
        .or_else(|| em_andamento.filter(|processo| tela::processo_vivo(*processo)));
    let com_controle = compartilhado.estado.lock().unwrap().via != Via::Desligado;
    *compartilhado.sobreposicao_a_mao.lock().unwrap() =
        Some(EscolhaAMao { mostrar: alvo, partida, com_controle });

    if alvo {
        janelas::mostrar_por_cima(&janela);
        let _ = app.emit("kontro://pilula-apareceu", ());
    } else {
        let _ = app.emit("kontro://pilula-vai-sumir", ());
    }
}

fn alternar_ajuste(app: &AppHandle) {
    let Some(compartilhado) = app.try_state::<Arc<Compartilhado>>() else {
        return;
    };

    let solta = *compartilhado.sobreposicao_solta.lock().unwrap();
    crate::soltar_sobreposicao(app, !solta);
}

#[cfg(test)]
mod testes {
    use super::*;

    const JOGO_A: u32 = 100;
    const JOGO_B: u32 = 200;

    fn escondida_no_jogo_a() -> EscolhaAMao {
        EscolhaAMao { mostrar: false, partida: Some(JOGO_A), com_controle: true }
    }

    fn mostrada_na_area_de_trabalho() -> EscolhaAMao {
        EscolhaAMao { mostrar: true, partida: None, com_controle: true }
    }

    fn na_area_de_trabalho() -> Momento {
        Momento {
            modo_desligada: false,
            ligado: true,
            jogo: None,
            partida_viva: true,
            automatico: false,
        }
    }

    fn jogando(jogo: u32) -> Momento {
        Momento { jogo: Some(jogo), automatico: true, ..na_area_de_trabalho() }
    }

    #[test]
    fn sair_do_jogo_com_alt_tab_e_voltar_nao_traz_a_pilula_escondida() {
        let escolha = escondida_no_jogo_a();
        assert_eq!(escolha.conferir(&jogando(JOGO_A)), Validade::Vale(escolha));
        assert_eq!(escolha.conferir(&na_area_de_trabalho()), Validade::Vale(escolha));
        assert_eq!(escolha.conferir(&jogando(JOGO_A)), Validade::Vale(escolha));
    }

    #[test]
    fn fechar_o_jogo_devolve_a_pilula_ao_automatico() {
        let fechou = Momento { partida_viva: false, ..na_area_de_trabalho() };
        assert_eq!(escondida_no_jogo_a().conferir(&fechou), Validade::Acabou);
        let ja_no_outro = Momento { partida_viva: false, ..jogando(JOGO_B) };
        assert_eq!(escondida_no_jogo_a().conferir(&ja_no_outro), Validade::Acabou);
    }

    #[test]
    fn esconder_num_jogo_nao_esconde_em_outro_aberto_ao_mesmo_tempo() {
        assert_eq!(escondida_no_jogo_a().conferir(&jogando(JOGO_B)), Validade::Suspensa);
    }

    #[test]
    fn o_controle_que_cai_no_meio_do_jogo_nao_traz_a_pilula_escondida() {
        let escolha = escondida_no_jogo_a();
        let caiu = Momento { ligado: false, automatico: false, ..jogando(JOGO_A) };
        assert_eq!(escolha.conferir(&caiu), Validade::Vale(escolha));
    }

    #[test]
    fn a_pilula_mostrada_na_area_de_trabalho_sai_quando_o_controle_desliga() {
        let desligou = Momento { ligado: false, ..na_area_de_trabalho() };
        assert_eq!(mostrada_na_area_de_trabalho().conferir(&desligou), Validade::Acabou);
        assert_eq!(
            mostrada_na_area_de_trabalho().conferir(&na_area_de_trabalho()),
            Validade::Vale(mostrada_na_area_de_trabalho())
        );
    }

    #[test]
    fn mostrar_antes_de_ligar_o_controle_dura_ate_ele_desligar() {
        let sem_controle = EscolhaAMao { com_controle: false, ..mostrada_na_area_de_trabalho() };
        let desligado = Momento { ligado: false, ..na_area_de_trabalho() };
        assert_eq!(sem_controle.conferir(&desligado), Validade::Vale(sem_controle));
        assert_eq!(
            sem_controle.conferir(&na_area_de_trabalho()),
            Validade::Vale(mostrada_na_area_de_trabalho())
        );
    }

    #[test]
    fn mostrar_de_novo_no_jogo_devolve_ao_automatico() {
        let escolha = EscolhaAMao { mostrar: true, ..escondida_no_jogo_a() };
        assert_eq!(escolha.conferir(&jogando(JOGO_A)), Validade::Acabou);
    }

    #[test]
    fn no_modo_desligada_o_atalho_continua_mandando() {
        let escolha = mostrada_na_area_de_trabalho();
        let sem_nada = Momento {
            modo_desligada: true,
            ligado: false,
            partida_viva: false,
            automatico: false,
            jogo: Some(JOGO_B),
        };
        assert_eq!(escolha.conferir(&sem_nada), Validade::Vale(escolha));
    }

    #[test]
    fn a_tecla_que_o_windows_nao_aceita_devolve_o_atalho_de_antes() {
        let anterior =
            Settings { overlay_shortcut: "Ctrl+Alt+KeyP".to_string(), ..Default::default() };
        let mut novas =
            Settings { overlay_shortcut: "Ctrl+Alt+IntlRo".to_string(), ..Default::default() };

        let recusas = devolver_as_invalidas(&mut novas, &anterior);
        novas.ajustar();

        assert_eq!(novas.overlay_shortcut, "Ctrl+Alt+KeyP");
        assert_eq!(
            recusas,
            vec![Recusa {
                atalho: Atalho::Mostrar,
                combinacao: "Ctrl+Alt+IntlRo".to_string(),
                motivo: Motivo::Invalida,
            }]
        );
    }

    #[test]
    fn atalho_que_serve_passa_sem_recusa() {
        let anterior = Settings::default();
        let mut novas =
            Settings { overlay_move_shortcut: "Ctrl+Alt+Digit4".to_string(), ..Default::default() };
        assert!(devolver_as_invalidas(&mut novas, &anterior).is_empty());
        assert_eq!(novas.overlay_move_shortcut, "Ctrl+Alt+Digit4");
    }

    #[test]
    fn combinacao_sem_modificador_nao_serve_como_atalho_global() {
        assert!(combinacao("KeyK").is_none());
        assert!(combinacao("F5").is_none());
    }

    #[test]
    fn o_que_o_teclado_do_navegador_manda_e_entendido() {
        assert!(combinacao("Ctrl+Shift+KeyK").is_some());
        assert!(combinacao("Ctrl+Alt+Digit4").is_some());
        assert!(combinacao("Shift+Alt+ArrowUp").is_some());
    }

    #[test]
    fn texto_sem_sentido_nao_vira_atalho() {
        assert!(combinacao("Ctrl+Banana").is_none());
        assert!(combinacao("").is_none());
    }
}
