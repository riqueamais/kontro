use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::atalho;
use crate::caminhos::{self, Carga};

const ARQUIVO: &str = "settings.json";

static ARQUIVO_NAO_LIDO: AtomicBool = AtomicBool::new(false);

pub const ATALHO_DA_PILULA: &str = "Ctrl+Shift+KeyK";
pub const ATALHO_DE_MOVER: &str = "Ctrl+Shift+KeyM";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseAction {
    MinimizeToTray,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    Sistema,
    Noite,
    Preto,
    Ardosia,
    Brasa,
    Dia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayMode {
    Desligada,
    EmJogo,
    Sempre,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limiares {
    pub critico: i32,
    pub aviso: i32,
}

impl Limiares {
    pub const PADRAO: Limiares = Limiares { critico: 10, aviso: 20 };
}

pub const ENUMS_DA_CONFIG: &[(&str, &[&str])] = &[
    ("CloseAction", &["MinimizeToTray", "Exit"]),
    ("OverlayMode", &["Desligada", "EmJogo", "Sempre"]),
    ("Theme", &["Sistema", "Noite", "Preto", "Ardosia", "Brasa", "Dia"]),
];

pub const CAMPOS_DA_CONFIG: &[(&str, &str)] = &[
    ("StartWithWindows", "boolean"),
    ("StartMinimized", "boolean"),
    ("CloseAction", "CloseAction"),
    ("NotificationsEnabled", "boolean"),
    ("WarnThreshold", "number"),
    ("CriticalThreshold", "number"),
    ("WarnMinutes", "number"),
    ("PinnedController", "string"),
    ("ConnectToastEnabled", "boolean"),
    ("OverlayMode", "OverlayMode"),
    ("OverlayX", "number"),
    ("OverlayY", "number"),
    ("OverlayMonitor", "number"),
    ("OverlayScale", "number"),
    ("OverlayOpacity", "number"),
    ("AutoCheckUpdates", "boolean"),
    ("BetaUpdates", "boolean"),
    ("OverlayShortcutEnabled", "boolean"),
    ("OverlayShortcut", "string"),
    ("OverlayMoveShortcut", "string"),
    ("FirstRunDone", "boolean"),
    ("TrayHintShown", "boolean"),
    ("Theme", "Theme"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub close_action: CloseAction,
    pub notifications_enabled: bool,
    pub warn_threshold: i32,
    pub critical_threshold: i32,
    pub warn_minutes: i32,
    pub pinned_controller: String,
    pub connect_toast_enabled: bool,
    pub overlay_mode: OverlayMode,
    pub overlay_x: f64,
    pub overlay_y: f64,
    pub overlay_monitor: i32,
    pub overlay_scale: f64,
    pub overlay_opacity: f64,
    pub auto_check_updates: bool,
    pub beta_updates: bool,
    pub overlay_shortcut_enabled: bool,
    pub overlay_shortcut: String,
    pub overlay_move_shortcut: String,
    pub first_run_done: bool,
    pub tray_hint_shown: bool,
    pub theme: Theme,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            start_with_windows: false,
            start_minimized: true,
            close_action: CloseAction::MinimizeToTray,
            notifications_enabled: true,
            warn_threshold: 20,
            critical_threshold: 10,
            warn_minutes: 0,
            pinned_controller: String::new(),
            connect_toast_enabled: true,
            overlay_mode: OverlayMode::EmJogo,
            overlay_x: 1.0,
            overlay_y: 1.0,
            overlay_monitor: -1,
            overlay_scale: 1.0,
            overlay_opacity: 0.9,
            auto_check_updates: true,
            beta_updates: false,
            overlay_shortcut_enabled: true,
            overlay_shortcut: ATALHO_DA_PILULA.to_string(),
            overlay_move_shortcut: ATALHO_DE_MOVER.to_string(),
            first_run_done: false,
            tray_hint_shown: false,
            theme: Theme::Sistema,
        }
    }
}

impl Settings {
    pub fn carregar() -> Self {
        let (cfg, descartou) = match caminhos::carregar(ARQUIVO, Self::de_texto) {
            Carga::Pronta(lida) => lida,
            Carga::Ausente | Carga::Ilegivel => return Settings::default(),
            Carga::Indisponivel => {
                ARQUIVO_NAO_LIDO.store(true, Ordering::Relaxed);
                return Settings::default();
            }
        };
        if descartou && caminhos::guardar_copia(ARQUIVO).is_ok() {
            cfg.salvar();
        }
        cfg
    }

    fn de_texto(bruto: &str) -> Option<(Self, bool)> {
        let json: serde_json::Value = serde_json::from_str(bruto).ok()?;
        let (mut cfg, descartou) = aproveitar(json.as_object()?)?;
        if let Some((x, y)) = posicao_do_canto_antigo(bruto) {
            cfg.overlay_x = x;
            cfg.overlay_y = y;
        }
        cfg.ajustar();
        Some((cfg, descartou))
    }

    pub fn tema_claro(&self) -> bool {
        match self.theme {
            Theme::Dia => true,
            Theme::Noite | Theme::Preto | Theme::Ardosia | Theme::Brasa => false,
            Theme::Sistema => crate::sistema::windows_no_claro(),
        }
    }

    pub fn tema_efetivo(&self) -> &'static str {
        match self.theme {
            Theme::Noite => "noite",
            Theme::Preto => "preto",
            Theme::Ardosia => "ardosia",
            Theme::Brasa => "brasa",
            Theme::Dia => "dia",
            Theme::Sistema if crate::sistema::windows_no_claro() => "dia",
            Theme::Sistema => "noite",
        }
    }

    pub fn limiares(&self) -> Limiares {
        Limiares { critico: self.critical_threshold, aviso: self.warn_threshold }
    }

    pub fn ajustar(&mut self) {
        self.warn_threshold = self.warn_threshold.clamp(5, 90);
        self.critical_threshold = self.critical_threshold.clamp(1, self.warn_threshold - 1);
        self.warn_minutes = self.warn_minutes.clamp(0, 240);
        self.overlay_scale = self.overlay_scale.clamp(0.75, 2.0);
        self.overlay_opacity = self.overlay_opacity.clamp(0.3, 1.0);
        self.overlay_x = ponto_valido(self.overlay_x);
        self.overlay_y = ponto_valido(self.overlay_y);
        self.overlay_shortcut = atalho::sanear(&self.overlay_shortcut, ATALHO_DA_PILULA);
        self.overlay_move_shortcut = atalho::sanear(&self.overlay_move_shortcut, ATALHO_DE_MOVER);

        if self.overlay_move_shortcut == self.overlay_shortcut {
            self.overlay_move_shortcut = ATALHO_DE_MOVER.to_string();
            if self.overlay_move_shortcut == self.overlay_shortcut {
                self.overlay_shortcut = ATALHO_DA_PILULA.to_string();
            }
        }
    }

    pub fn esquecer_controle(&mut self, chave: &str) -> bool {
        let era_o_fixado = !chave.is_empty() && self.pinned_controller == chave;
        if era_o_fixado {
            self.pinned_controller.clear();
        }
        era_o_fixado
    }

    pub fn seguir_controle(&mut self, trocas: &[(String, String)]) -> bool {
        let Some((_, nova)) = trocas.iter().find(|(de, _)| *de == self.pinned_controller) else {
            return false;
        };
        self.pinned_controller = nova.clone();
        true
    }

    pub fn salvar(&self) {
        if ARQUIVO_NAO_LIDO.load(Ordering::Relaxed) {
            match caminhos::guardar_copia(ARQUIVO) {
                Err(erro) if erro.kind() != ErrorKind::NotFound => return,
                _ => ARQUIVO_NAO_LIDO.store(false, Ordering::Relaxed),
            }
        }
        if let Ok(texto) = serde_json::to_string_pretty(self) {
            let _ = caminhos::gravar(ARQUIVO, &texto);
        }
    }
}

fn aproveitar(gravados: &serde_json::Map<String, serde_json::Value>) -> Option<(Settings, bool)> {
    let mut campos = serde_json::to_value(Settings::default()).ok()?;
    let mut cfg = Settings::default();
    let mut descartou = false;

    for (nome, valor) in gravados {
        let Some(campo) = campos.get_mut(nome) else { continue };
        let padrao = std::mem::replace(campo, valor.clone());
        match serde_json::from_value(campos.clone()) {
            Ok(lida) => cfg = lida,
            Err(_) => {
                campos[nome] = padrao;
                descartou = true;
            }
        }
    }
    Some((cfg, descartou))
}

fn ponto_valido(valor: f64) -> f64 {
    if valor.is_finite() {
        valor.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn posicao_do_canto_antigo(bruto: &str) -> Option<(f64, f64)> {
    let json: serde_json::Value = serde_json::from_str(bruto).ok()?;
    let campos = json.as_object()?;
    if campos.contains_key("OverlayX") || campos.contains_key("OverlayY") {
        return None;
    }

    match campos.get("OverlayCorner")?.as_str()? {
        "SuperiorEsquerdo" => Some((0.0, 0.0)),
        "SuperiorDireito" => Some((1.0, 0.0)),
        "InferiorEsquerdo" => Some((0.0, 1.0)),
        "InferiorDireito" => Some((1.0, 1.0)),
        _ => None,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_critico_cabe_abaixo_do_aviso() {
        let mut cfg = Settings { warn_threshold: 10, critical_threshold: 40, ..Default::default() };
        cfg.ajustar();
        assert!(cfg.critical_threshold < cfg.warn_threshold);
    }

    #[test]
    fn a_pilula_nao_aceita_tamanho_absurdo() {
        let mut cfg = Settings { overlay_scale: 12.0, overlay_opacity: 0.0, ..Default::default() };
        cfg.ajustar();
        assert_eq!(cfg.overlay_scale, 2.0);
        assert_eq!(cfg.overlay_opacity, 0.3);
    }

    #[test]
    fn a_pilula_nao_e_largada_fora_da_tela() {
        let mut cfg = Settings { overlay_x: 4.0, overlay_y: -2.0, ..Default::default() };
        cfg.ajustar();
        assert_eq!(cfg.overlay_x, 1.0);
        assert_eq!(cfg.overlay_y, 0.0);
    }

    #[test]
    fn o_canto_escolhido_na_versao_antiga_vira_ponto_na_tela() {
        let antigo = r#"{"OverlayCorner":"SuperiorEsquerdo","OverlayScale":1.0}"#;
        assert_eq!(posicao_do_canto_antigo(antigo), Some((0.0, 0.0)));
    }

    #[test]
    fn quem_ja_arrastou_a_pilula_nao_volta_para_o_canto() {
        let novo = r#"{"OverlayCorner":"SuperiorEsquerdo","OverlayX":0.5,"OverlayY":0.0}"#;
        assert_eq!(posicao_do_canto_antigo(novo), None);
    }

    #[test]
    fn atalho_que_o_sistema_nao_entende_volta_para_o_padrao() {
        let mut cfg = Settings {
            overlay_shortcut: "Banana+Uva".to_string(),
            overlay_move_shortcut: "  Ctrl+Alt+KeyP  ".to_string(),
            ..Default::default()
        };
        cfg.ajustar();
        assert_eq!(cfg.overlay_shortcut, ATALHO_DA_PILULA);
        assert_eq!(cfg.overlay_move_shortcut, "Ctrl+Alt+KeyP");
    }

    #[test]
    fn atalho_sem_modificador_volta_para_o_padrao() {
        let mut cfg = Settings { overlay_shortcut: "KeyK".to_string(), ..Default::default() };
        cfg.ajustar();
        assert_eq!(cfg.overlay_shortcut, ATALHO_DA_PILULA);
    }

    #[test]
    fn os_dois_atalhos_nunca_ficam_iguais() {
        let mut cfg = Settings {
            overlay_shortcut: "Ctrl+Alt+KeyJ".to_string(),
            overlay_move_shortcut: "Ctrl+Alt+KeyJ".to_string(),
            ..Default::default()
        };
        cfg.ajustar();
        assert_ne!(cfg.overlay_shortcut, cfg.overlay_move_shortcut);
    }

    #[test]
    fn a_descricao_da_config_cobre_exatamente_os_campos_gravados() {
        let json = serde_json::to_value(Settings::default()).unwrap();
        let mut reais: Vec<String> = json.as_object().unwrap().keys().cloned().collect();
        let mut descritos: Vec<String> =
            CAMPOS_DA_CONFIG.iter().map(|(nome, _)| nome.to_string()).collect();
        reais.sort();
        descritos.sort();

        assert_eq!(
            descritos, reais,
            "campo novo em Settings sem entrada em CAMPOS_DA_CONFIG: o front nao veria"
        );
    }

    #[test]
    fn os_valores_descritos_dos_enums_ainda_sao_aceitos() {
        for (tipo, valores) in ENUMS_DA_CONFIG {
            for valor in *valores {
                let mut base = serde_json::to_value(Settings::default()).unwrap();
                base[*tipo] = serde_json::Value::String(valor.to_string());

                assert!(
                    serde_json::from_value::<Settings>(base).is_ok(),
                    "{tipo}::{valor} nao e mais aceito, mas continua descrito"
                );
            }
        }
    }

    #[test]
    fn o_padrao_dos_limiares_acompanha_o_padrao_das_configuracoes() {
        assert_eq!(Settings::default().limiares(), Limiares::PADRAO);
    }

    #[test]
    fn o_padrao_ja_esta_ajustado() {
        let mut cfg = Settings::default();
        let antes = cfg.clone();
        cfg.ajustar();
        assert_eq!(cfg.warn_threshold, antes.warn_threshold);
        assert_eq!(cfg.critical_threshold, antes.critical_threshold);
        assert_eq!(cfg.overlay_scale, antes.overlay_scale);
    }

    #[test]
    fn um_valor_desconhecido_nao_derruba_as_outras_configuracoes() {
        let bruto = r#"{"Theme":"Futuro","WarnThreshold":35,"FirstRunDone":true,
            "OverlayCorner":"SuperiorEsquerdo","BetaUpdates":"sim","CloseAction":"Exit"}"#;
        let (cfg, descartou) = Settings::de_texto(bruto).expect("o arquivo e legivel");
        assert!(descartou, "a copia do arquivo depende disto");
        assert_eq!(cfg.theme, Theme::Sistema);
        assert!(!cfg.beta_updates);
        assert_eq!(cfg.warn_threshold, 35);
        assert_eq!(cfg.close_action, CloseAction::Exit);
        assert!(cfg.first_run_done, "o passo a passo reabriria");
        assert_eq!((cfg.overlay_x, cfg.overlay_y), (0.0, 0.0));
    }

    #[test]
    fn arquivo_inteiro_nao_descarta_nada_e_arquivo_cortado_nao_e_lido() {
        let escolhida = Settings { warn_minutes: 60, theme: Theme::Brasa, ..Default::default() };
        let texto = serde_json::to_string_pretty(&escolhida).unwrap();
        let (cfg, descartou) = Settings::de_texto(&texto).unwrap();
        assert!(!descartou);
        assert_eq!((cfg.warn_minutes, cfg.theme), (60, Theme::Brasa));
        assert!(Settings::de_texto(&texto[..texto.len() / 2]).is_none());
        assert!(Settings::de_texto("[]").is_none());
    }

    #[test]
    fn o_aviso_por_tempo_nasce_desligado_e_cabe_em_quatro_horas() {
        assert_eq!(Settings::default().warn_minutes, 0);
        for (pedido, fica) in [(-5, 0), (90, 90), (9_000, 240)] {
            let mut cfg = Settings { warn_minutes: pedido, ..Default::default() };
            cfg.ajustar();
            assert_eq!(cfg.warn_minutes, fica);
        }
    }

    #[test]
    fn o_controle_fixado_sai_ao_ser_esquecido_e_segue_a_troca_de_chave() {
        let mut cfg = Settings { pinned_controller: "xinput:0".into(), ..Default::default() };
        assert!(!cfg.esquecer_controle("xinput:1"));
        assert!(cfg.seguir_controle(&[
            ("xinput:0".into(), "xinput:1".into()),
            ("xinput:1".into(), "xinput:0".into()),
        ]));
        assert_eq!(cfg.pinned_controller, "xinput:1");
        assert!(cfg.esquecer_controle("xinput:1"));
        assert_eq!(cfg.pinned_controller, "");
        assert!(!cfg.esquecer_controle(""));
    }
}
