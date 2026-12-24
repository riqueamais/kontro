mod atalho;
mod atualizacao;
mod avisos;
mod bandeja;
mod caminhos;
mod configuracoes;
mod conhecidos;
mod diagnostico;
mod dispositivo;
mod geometria;
mod gerados;
mod historico;
mod icone_do_jogo;
mod icones;
mod inicio_automatico;
mod janelas;
mod jogo;
mod modelo;
mod monitor;
mod orquestra;
mod primeiro_plano;
mod registro;
mod sistema;
mod tela;
mod tempo;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

use crate::configuracoes::{CloseAction, Limiares, Settings, Theme};
use crate::historico::{Amostra, Sessao};
use crate::modelo::EstadoDoControle;

pub struct Compartilhado {
    estado: Mutex<EstadoDoControle>,
    todos: Mutex<Vec<EstadoDoControle>>,
    serie: Mutex<Vec<Amostra>>,
    sessoes: Mutex<Vec<Sessao>>,
    saude: Mutex<Option<historico::Saude>>,
    sobreposicao_a_mao: Mutex<Option<atalho::EscolhaAMao>>,
    partida: Mutex<Option<u32>>,
    sobreposicao_solta: Mutex<bool>,
    atalhos_recusados: Mutex<Vec<atalho::Recusa>>,
    config: Mutex<Settings>,
    novidade: Mutex<Option<atualizacao::Novidade>>,
    jogos: Mutex<Vec<historico::JogoSalvo>>,
    icones: Mutex<HashMap<String, Option<String>>>,
    pilula: OnceLock<isize>,
    coberta_por: Mutex<Option<String>>,
    abrir_ao_carregar: Mutex<Vec<String>>,
    geometria_da_principal: Mutex<Option<janelas::Geometria>>,
    maximizar_ao_mostrar: AtomicBool,
    painel_escondido_em: Mutex<Option<Instant>>,
    previa_da_pilula: Mutex<bool>,
    veio_de: Mutex<Option<String>>,
    icone_do_painel: Mutex<Option<(f64, f64)>>,
    altura_do_painel: Mutex<f64>,
    saida: Saida,
}

pub(crate) enum Pedido {
    PrimeiroPlanoMudou,
    LerAgora,
    Renomear { chave: String, nome: String },
    Esquecer { chave: String },
    Salvar(mpsc::Sender<()>),
    Encerrar(mpsc::Sender<()>),
    AnteciparChecagem,
    VersaoConsultada { deu_certo: bool },
}

const INTERVALO_DO_CICLO: Duration = Duration::from_secs(2);

const ESPERA_APOS_TROCAR_O_FOCO: Duration = Duration::from_millis(150);

const ALTURA_INICIAL_DO_PAINEL: f64 = 360.0;

const MESMO_GESTO_QUE_FECHOU: Duration = Duration::from_millis(300);

pub fn executar() {
    let argumentos: Vec<String> = std::env::args().collect();
    if let Some(i) = argumentos.iter().position(|a| a == "--diagnose") {
        let destino =
            argumentos.get(i + 1).cloned().unwrap_or_else(|| "kontro-diagnostico.txt".to_string());

        dispositivo::iniciar_apartamento();
        match diagnostico::escrever(&destino, None) {
            Ok(()) => println!("diagnostico salvo em {destino}"),
            Err(e) => eprintln!("nao consegui salvar o diagnostico: {e}"),
        }
        return;
    }

    if let Some(i) = argumentos.iter().position(|a| a == "--icon-preview") {
        let destino = argumentos.get(i + 1).cloned().unwrap_or_else(|| "icone.png".into());
        let tamanho = argumentos
            .get(i + 2)
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(bandeja::tamanho_do_icone);
        let fundo_claro = argumentos.iter().any(|a| a == "--claro");
        match bandeja::salvar_previa(&destino, tamanho, fundo_claro) {
            Some(()) => println!("previa de {tamanho}px salva em {destino}"),
            None => eprintln!("nao consegui desenhar a previa"),
        }
        return;
    }

    if let Some(i) = argumentos.iter().position(|a| a == "--gerar") {
        let raiz = argumentos.get(i + 1).cloned().unwrap_or_else(|| ".".into());
        match gerados::tudo(&raiz) {
            Ok(()) => println!("artefatos redesenhados a partir de {raiz}"),
            Err(e) => eprintln!("nao consegui gravar os artefatos: {e}"),
        }
        return;
    }

    inicio_automatico::conferir();

    let mut config = Settings::carregar();

    config.start_with_windows = inicio_automatico::ligado();

    let geometria = janelas::Geometria::carregar();

    let compartilhado = Arc::new(Compartilhado {
        estado: Mutex::new(modelo::EstadoDoControle::montar(modelo::Bruto {
            leitura_antiga: true,
            procurando: true,
            nome: "Procurando controle…".to_string(),
            chave: "wired".to_string(),
            ..Default::default()
        })),
        serie: Mutex::new(Vec::new()),
        sessoes: Mutex::new(Vec::new()),
        saude: Mutex::new(None),
        sobreposicao_a_mao: Mutex::new(None),
        partida: Mutex::new(None),
        sobreposicao_solta: Mutex::new(false),
        atalhos_recusados: Mutex::new(Vec::new()),
        todos: Mutex::new(Vec::new()),
        config: Mutex::new(config),
        novidade: Mutex::new(None),
        jogos: Mutex::new(Vec::new()),
        icones: Mutex::new(HashMap::new()),
        pilula: OnceLock::new(),
        coberta_por: Mutex::new(None),
        abrir_ao_carregar: Mutex::new(Vec::new()),
        geometria_da_principal: Mutex::new(geometria),
        maximizar_ao_mostrar: AtomicBool::new(geometria.is_some_and(|g| g.maximizada)),
        painel_escondido_em: Mutex::new(None),
        previa_da_pilula: Mutex::new(false),
        veio_de: Mutex::new(None),
        icone_do_painel: Mutex::new(None),
        altura_do_painel: Mutex::new(ALTURA_INICIAL_DO_PAINEL),
        saida: Saida::default(),
    });

    let (envio, recebimento) = mpsc::channel::<Pedido>();
    let ao_encerrar = envio.clone();
    let envio_do_ciclo = envio.clone();
    let ao_sair = compartilhado.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            trazer_principal(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(atalho::plugin())
        .manage(compartilhado.clone())
        .manage(envio.clone())
        .invoke_handler(tauri::generate_handler![
            estado_atual,
            controles,
            renomear_controle,
            esquecer_controle,
            serie_do_historico,
            sessoes_do_controle,
            saude_da_bateria,
            resumo_do_controle,
            janela_pronta,
            configuracoes,
            salvar_configuracoes,
            ler_agora,
            versao_do_app,
            icone_do_jogo,
            abrir_guia,
            salvar_cartao,
            windows_no_claro,
            ultima_verificacao,
            versao_disponivel,
            procurar_atualizacao,
            instalar_atualizacao,
            mostrar_janela,
            abrir_aba,
            esconder_janela,
            soltar_a_pilula,
            pilula_solta,
            atalhos_recusados,
            pausar_atalhos,
            previa_da_pilula,
            mostrar_snap_layouts,
            pilula_coberta,
            telas,
            salvar_diagnostico,
            ajustar_altura_do_painel,
            ajustar_tamanho_da_sobreposicao
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let nascimento = janelas::Nascimento::de(&compartilhado.config.lock().unwrap());
            let geometria = *compartilhado.geometria_da_principal.lock().unwrap();
            janelas::criar_todas(&handle, &nascimento, geometria)?;
            if let Some(pilula) =
                handle.get_webview_window(janelas::SOBREPOSICAO).and_then(|j| janelas::hwnd_de(&j))
            {
                let _ = compartilhado.pilula.set(pilula.0 as isize);
            }
            {
                let cfg = compartilhado.config.lock().unwrap().clone();
                janelas::vestir_material(&handle, &cfg);
            }
            {
                let estado = compartilhado.estado.lock().unwrap().clone();
                let limiares = compartilhado.config.lock().unwrap().limiares();
                montar_bandeja(&handle, &estado, limiares)?;
            }

            {
                let cfg = compartilhado.config.lock().unwrap().clone();
                let recusados = atalho::aplicar(&handle, &cfg);
                *compartilhado.atalhos_recusados.lock().unwrap() = recusados;
            }

            let pedido_explicito = std::env::args().any(|a| a == "--show");
            let veio_de = versao_de_origem(consumir_marca_de_atualizacao());
            let voltou_de_atualizacao = veio_de.is_some();
            *compartilhado.veio_de.lock().unwrap() = veio_de;

            if std::env::args().any(|a| a == "--painel") {
                compartilhado.abrir_ao_carregar.lock().unwrap().push(janelas::PAINEL.to_string());
            }
            let subiu_com_o_sistema = std::env::args().any(|a| a == "--minimizado");
            let abrir_direto = pedido_explicito || voltou_de_atualizacao || {
                let cfg = compartilhado.config.lock().unwrap();
                !cfg.first_run_done || (!subiu_com_o_sistema && !cfg.start_minimized)
            };
            if abrir_direto {
                compartilhado
                    .abrir_ao_carregar
                    .lock()
                    .unwrap()
                    .push(janelas::PRINCIPAL.to_string());
            }
            abrir_mesmo_sem_aviso(&handle, compartilhado.clone());

            let guardada = atualizacao::versao_encontrada();
            if atualizacao::falta_instalar(guardada.as_deref(), env!("CARGO_PKG_VERSION")) {
                let _ = envio_do_ciclo.send(Pedido::AnteciparChecagem);
            }

            primeiro_plano::vigiar(envio_do_ciclo.clone());
            iniciar_ciclo(handle, compartilhado.clone(), recebimento, envio_do_ciclo.clone());
            Ok(())
        })
        .on_window_event(|janela, evento| {
            let app = janela.app_handle();
            if janela.label() == janelas::PAINEL {
                if let tauri::WindowEvent::Focused(false) = evento {
                    if let Some(c) = app.try_state::<Arc<Compartilhado>>() {
                        *c.painel_escondido_em.lock().unwrap() = Some(Instant::now());
                    }
                    let _ = app.emit_to(janelas::PAINEL, "kontro://painel-fechar", ());
                }
                return;
            }
            if janela.label() == janelas::SOBREPOSICAO {
                if let tauri::WindowEvent::Moved(_) = evento {
                    let solta = app
                        .try_state::<Arc<Compartilhado>>()
                        .is_some_and(|c| *c.sobreposicao_solta.lock().unwrap());
                    if solta {
                        if let Some(pouso) = janelas::onde_a_sobreposicao_parou(app) {
                            let _ = app.emit("kontro://pouso", pouso);
                        }
                    }
                }
                return;
            }
            if janela.label() != janelas::PRINCIPAL {
                return;
            }
            let config =
                || app.try_state::<Arc<Compartilhado>>().map(|c| c.config.lock().unwrap().clone());

            match evento {
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                    let Some(c) = app.try_state::<Arc<Compartilhado>>() else { return };
                    let Some(janela) = app.get_webview_window(janelas::PRINCIPAL) else { return };
                    let anterior = *c.geometria_da_principal.lock().unwrap();
                    if let Some(mut geometria) = janelas::Geometria::medir(&janela, anterior) {
                        geometria.maximizada |= c.maximizar_ao_mostrar.load(Ordering::Relaxed);
                        *c.geometria_da_principal.lock().unwrap() = Some(geometria);
                    }
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    guardar_geometria(app);
                    soltar_sobreposicao(app, false);
                    if config().is_some_and(|c| c.close_action == CloseAction::Exit) {
                        app.exit(0);
                        return;
                    }
                    api.prevent_close();
                    let _ = janela.hide();
                    avisar_que_fica_na_bandeja(app);
                }
                tauri::WindowEvent::ThemeChanged(_) => {
                    let _ = app.emit("kontro://tema-do-sistema", sistema::windows_no_claro());
                    if let Some(cfg) = config().filter(|c| c.theme == Theme::Sistema) {
                        janelas::vestir_material(app, &cfg);
                    }
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("não foi possível iniciar o Kontro");

    app.run(move |app, evento| match evento {
        tauri::RunEvent::ExitRequested { code, api, .. } => match ao_sair.saida.pedir() {
            PassoDaSaida::Sair => {}
            PassoDaSaida::Esperar => api.prevent_exit(),
            PassoDaSaida::Gravar => {
                api.prevent_exit();
                guardar_geometria(app);
                sumir_da_vista(app);
                let (app, envio, c) = (app.clone(), ao_encerrar.clone(), ao_sair.clone());
                std::thread::spawn(move || {
                    pedir_ao_ciclo(&envio, Pedido::Encerrar, ESPERA_PELO_CICLO);
                    c.saida.concluir();
                    app.exit(code.unwrap_or(0));
                });
            }
        },
        tauri::RunEvent::Exit if !ao_sair.saida.concluida() => {
            ao_sair.saida.pedir();
            guardar_geometria(app);
            pedir_ao_ciclo(&ao_encerrar, Pedido::Encerrar, ESPERA_AO_DESLIGAR_O_WINDOWS);
        }
        _ => {}
    });
}

const ESPERA_PELO_CICLO: Duration = Duration::from_secs(15);

const ESPERA_AO_DESLIGAR_O_WINDOWS: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq, Eq)]
enum PassoDaSaida {
    Gravar,
    Esperar,
    Sair,
}

#[derive(Default)]
struct Saida {
    pedida: AtomicBool,
    gravada: AtomicBool,
}

impl Saida {
    fn pedir(&self) -> PassoDaSaida {
        if self.concluida() {
            PassoDaSaida::Sair
        } else if self.pedida.swap(true, Ordering::SeqCst) {
            PassoDaSaida::Esperar
        } else {
            PassoDaSaida::Gravar
        }
    }

    fn comecou(&self) -> bool {
        self.pedida.load(Ordering::SeqCst)
    }

    fn concluir(&self) {
        self.gravada.store(true, Ordering::SeqCst);
    }

    fn concluida(&self) -> bool {
        self.gravada.load(Ordering::SeqCst)
    }
}

pub(crate) fn saindo(app: &AppHandle) -> bool {
    app.try_state::<Arc<Compartilhado>>().is_some_and(|c| c.saida.comecou())
}

fn pedir_ao_ciclo(
    envio: &mpsc::Sender<Pedido>,
    pedido: fn(mpsc::Sender<()>) -> Pedido,
    espera: Duration,
) -> bool {
    let (feito, esperar) = mpsc::channel();
    envio.send(pedido(feito)).is_ok() && esperar.recv_timeout(espera).is_ok()
}

pub(crate) fn gravar_tudo(app: &AppHandle) {
    guardar_geometria(app);
    if let Some(envio) = app.try_state::<mpsc::Sender<Pedido>>() {
        pedir_ao_ciclo(&envio, Pedido::Salvar, ESPERA_PELO_CICLO);
    }
}

fn sumir_da_vista(app: &AppHandle) {
    for rotulo in [janelas::PRINCIPAL, janelas::PAINEL, janelas::SOBREPOSICAO, janelas::AVISO] {
        if let Some(janela) = app.get_webview_window(rotulo) {
            let _ = janela.hide();
        }
    }
    if let Some(bandeja) = app.tray_by_id("kontro") {
        let _ = bandeja.set_visible(false);
    }
}

fn iniciar_ciclo(
    app: AppHandle,
    compartilhado: Arc<Compartilhado>,
    pedidos: mpsc::Receiver<Pedido>,
    envio: mpsc::Sender<Pedido>,
) {
    std::thread::spawn(move || {
        dispositivo::iniciar_apartamento();

        let mut monitor = monitor::Monitor::novo();
        let mut ultimo_icone = String::new();
        let mut ultima_dica = String::new();
        let mut orquestrador = orquestra::Orquestrador::novo();
        let falta_para_checar =
            atualizacao::ultima_checagem() + atualizacao::JANELA_MS - tempo::agora();
        let daqui_a = |ms: i64| Instant::now() + Duration::from_millis(ms.unsigned_abs());
        let mut proxima_checagem = daqui_a(
            falta_para_checar.clamp(atualizacao::CARENCIA_DA_SUBIDA_MS, atualizacao::JANELA_MS),
        );
        let mut ultimo_material = sistema::material_disponivel();

        loop {
            monitor.fixar(&compartilhado.config.lock().unwrap().pinned_controller);
            if let Some(panorama) = monitor.ciclo() {
                let principal = panorama.principal.clone();
                {
                    let mut atual = compartilhado.estado.lock().unwrap();
                    *atual = principal.clone();
                }
                {
                    let mut todos = compartilhado.todos.lock().unwrap();
                    *todos = panorama.todos.clone();
                }
                {
                    let mut serie = compartilhado.serie.lock().unwrap();
                    *serie = monitor.historico().serie(&principal.chave).to_vec();
                }
                {
                    let mut saude = compartilhado.saude.lock().unwrap();
                    *saude = Some(monitor.historico().saude(&principal.chave));
                }
                {
                    let mut sessoes = compartilhado.sessoes.lock().unwrap();
                    *sessoes = monitor.historico().sessoes(&principal.chave);
                }
                {
                    let mut jogos = compartilhado.jogos.lock().unwrap();
                    let novos = monitor.historico().jogos_conhecidos();
                    if historico::algum_jogo_mudou_de_lugar(&jogos, &novos) {
                        compartilhado.icones.lock().unwrap().clear();
                    }
                    *jogos = novos;
                }

                let _ = app.emit("kontro://estado", &principal);
                let _ = app.emit("kontro://controles", &panorama.todos);
                let _ = app.emit("kontro://historico", ());
            }

            let trocas = monitor.tomar_trocas_de_chave();
            mudar_config(&app, &compartilhado, |cfg| cfg.seguir_controle(&trocas));

            {
                let estado = compartilhado.estado.lock().unwrap().clone();
                let limiares = compartilhado.config.lock().unwrap().limiares();
                atualizar_bandeja(&app, &estado, limiares, &mut ultimo_icone, &mut ultima_dica);
            }

            let material = sistema::material_disponivel();
            if material != ultimo_material {
                ultimo_material = material;
                let cfg = compartilhado.config.lock().unwrap().clone();
                janelas::vestir_material(&app, &cfg);
                let _ = app.emit("kontro://material", material);
            }

            if Instant::now() >= proxima_checagem {
                proxima_checagem = daqui_a(atualizacao::JANELA_MS);
                let cfg = compartilhado.config.lock().unwrap().clone();
                if cfg.auto_check_updates && cfg.first_run_done {
                    avisar_versao_nova(&app, cfg.beta_updates, envio.clone());
                }
            }

            {
                let estado = compartilhado.estado.lock().unwrap().clone();
                let todos = compartilhado.todos.lock().unwrap().clone();
                let cfg = compartilhado.config.lock().unwrap().clone();
                let mao = *compartilhado.sobreposicao_a_mao.lock().unwrap();
                let solta = *compartilhado.sobreposicao_solta.lock().unwrap();
                let previa = *compartilhado.previa_da_pilula.lock().unwrap();
                orquestrador.reavaliar(
                    &app,
                    &estado,
                    &todos,
                    &cfg,
                    mao,
                    solta,
                    monitor.tela_cheia(),
                    previa,
                );
            }

            let prazo = Instant::now() + INTERVALO_DO_CICLO;
            let mut conferir_topo_em: Option<Instant> = None;
            loop {
                let ate = conferir_topo_em.map_or(prazo, |c| c.min(prazo));
                match pedidos.recv_timeout(ate.saturating_duration_since(Instant::now())) {
                    Ok(Pedido::PrimeiroPlanoMudou) => {
                        orquestrador.primeiro_plano_mudou(&app);
                        conferir_topo_em
                            .get_or_insert_with(|| Instant::now() + ESPERA_APOS_TROCAR_O_FOCO);
                    }
                    Ok(Pedido::Salvar(feito)) => {
                        monitor.salvar();
                        let _ = feito.send(());
                    }
                    Ok(Pedido::AnteciparChecagem) => {
                        proxima_checagem = daqui_a(atualizacao::CARENCIA_DA_SUBIDA_MS);
                    }
                    Ok(Pedido::Encerrar(feito)) => {
                        monitor.salvar();
                        let _ = feito.send(());
                        return;
                    }
                    Ok(Pedido::Renomear { chave, nome }) => {
                        monitor.renomear(&chave, &nome);
                        break;
                    }
                    Ok(Pedido::Esquecer { chave }) => {
                        monitor.esquecer(&chave);
                        mudar_config(&app, &compartilhado, |cfg| cfg.esquecer_controle(&chave));
                        break;
                    }
                    Ok(Pedido::VersaoConsultada { deu_certo }) => {
                        let espera = if deu_certo {
                            atualizacao::JANELA_MS
                        } else {
                            atualizacao::REPETE_SEM_REDE_MS
                        };
                        proxima_checagem = daqui_a(espera);
                    }
                    Ok(Pedido::LerAgora) => {
                        monitor.ler_agora();
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => match conferir_topo_em {
                        Some(quando) if Instant::now() >= quando => {
                            conferir_topo_em = None;
                            orquestrador.reafirmar_topo(&app);
                        }
                        _ => break,
                    },
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    });
}

fn mudar_config(
    app: &AppHandle,
    compartilhado: &Compartilhado,
    mudar: impl FnOnce(&mut Settings) -> bool,
) {
    let cfg = {
        let mut atual = compartilhado.config.lock().unwrap();
        if !mudar(&mut atual) {
            return;
        }
        atual.salvar();
        atual.clone()
    };
    let _ = app.emit("kontro://config", &cfg);
}

const ESPERA_MAXIMA_PELA_PAGINA: Duration = Duration::from_secs(5);

fn abrir_painel(app: &AppHandle, icone: Option<(f64, f64)>) {
    let Some(painel) = app.get_webview_window(janelas::PAINEL) else { return };
    if let Some(c) = app.try_state::<Arc<Compartilhado>>() {
        *c.icone_do_painel.lock().unwrap() = icone;
        janelas::assentar_painel(app, icone, *c.altura_do_painel.lock().unwrap());
    }
    let _ = painel.show();
    let _ = painel.set_focus();
    let _ = app.emit("kontro://painel-abriu", ());
}

fn abrir_pendente(app: &AppHandle, rotulo: &str) {
    if rotulo == janelas::PAINEL {
        abrir_painel(app, None);
        return;
    }
    if rotulo == janelas::PRINCIPAL {
        trazer_principal(app);
        return;
    }
    let Some(janela) = app.get_webview_window(rotulo) else { return };
    let _ = janela.show();
}

fn avisar_que_fica_na_bandeja(app: &AppHandle) {
    let Some(c) = app.try_state::<Arc<Compartilhado>>() else { return };
    let cfg = {
        let mut atual = c.config.lock().unwrap();
        if atual.tray_hint_shown {
            return;
        }
        atual.tray_hint_shown = true;
        atual.salvar();
        atual.clone()
    };
    let _ = app.emit("kontro://config", &cfg);
    avisos::mostrar_com_destino(
        app,
        "O Kontro continua na bandeja",
        "Clique no ícone para ver a bateria.",
        avisos::imagem_do_app(),
        None,
    );
}

#[tauri::command]
fn mostrar_snap_layouts(app: AppHandle) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_LWIN,
    };

    let tecla = |vk: VIRTUAL_KEY, soltar: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if soltar { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    let z = VIRTUAL_KEY(u16::from(b'Z'));
    let principal = app.get_webview_window(janelas::PRINCIPAL).and_then(|j| janelas::hwnd_de(&j));
    if !sistema::tem_material() || !principal.is_some_and(tela::em_primeiro_plano) {
        return;
    }

    let sequencia = [tecla(VK_LWIN, false), tecla(z, false), tecla(z, true), tecla(VK_LWIN, true)];
    unsafe {
        SendInput(&sequencia, std::mem::size_of::<INPUT>() as i32);
    }
}

fn guardar_geometria(app: &AppHandle) {
    let Some(c) = app.try_state::<Arc<Compartilhado>>() else { return };
    let geometria = *c.geometria_da_principal.lock().unwrap();
    if let Some(geometria) = geometria {
        geometria.salvar();
    }
}

fn trazer_principal(app: &AppHandle) {
    if let Some(painel) = app.get_webview_window(janelas::PAINEL) {
        let _ = painel.hide();
    }
    let Some(janela) = app.get_webview_window(janelas::PRINCIPAL) else { return };
    let _ = janela.unminimize();
    let _ = janela.show();
    let maximizar = app
        .try_state::<Arc<Compartilhado>>()
        .is_some_and(|c| c.maximizar_ao_mostrar.swap(false, Ordering::Relaxed));
    if maximizar {
        let _ = janela.maximize();
    }
    let _ = janela.set_focus();
}

pub(crate) fn abrir_aba_principal(app: &AppHandle, aba: Option<&str>) {
    trazer_principal(app);
    if let Some(aba) = aba {
        let _ = app.emit_to(janelas::PRINCIPAL, "kontro://abrir-aba", aba);
    }
}

fn abrir_mesmo_sem_aviso(app: &AppHandle, compartilhado: Arc<Compartilhado>) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(ESPERA_MAXIMA_PELA_PAGINA);
        let pendentes: Vec<String> =
            compartilhado.abrir_ao_carregar.lock().unwrap().drain(..).collect();
        if pendentes.is_empty() {
            return;
        }
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            for rotulo in pendentes {
                abrir_pendente(&handle, &rotulo);
            }
        });
    });
}

#[tauri::command]
fn janela_pronta(app: AppHandle, compartilhado: tauri::State<Arc<Compartilhado>>, rotulo: String) {
    let estava = {
        let mut pendentes = compartilhado.abrir_ao_carregar.lock().unwrap();
        let antes = pendentes.len();
        pendentes.retain(|r| *r != rotulo);
        pendentes.len() != antes
    };
    if estava {
        abrir_pendente(&app, &rotulo);
    }
}

pub(crate) fn marcar_coberta(app: &AppHandle, por: Option<String>) {
    let Some(compartilhado) = app.try_state::<Arc<Compartilhado>>() else { return };
    {
        let mut atual = compartilhado.coberta_por.lock().unwrap();
        if *atual == por {
            return;
        }
        *atual = por.clone();
    }
    let _ = app.emit("kontro://coberta", por);
}

struct MenusDaBandeja {
    estado: MenuItem<tauri::Wry>,
    pilula: CheckMenuItem<tauri::Wry>,
}

fn montar_bandeja(
    app: &AppHandle,
    inicial: &EstadoDoControle,
    limiares: Limiares,
) -> tauri::Result<()> {
    let estado = MenuItem::with_id(app, "estado", "Kontro", false, None::<&str>)?;
    let abrir = MenuItem::with_id(app, "abrir", "&Abrir o Kontro", true, None::<&str>)?;
    let configurar = MenuItem::with_id(app, "configurar", "&Configurações", true, None::<&str>)?;
    let ler = MenuItem::with_id(app, "ler", "&Ler a bateria agora", true, None::<&str>)?;
    let pilula =
        CheckMenuItem::with_id(app, "pilula", "Mostrar a &pílula", true, false, None::<&str>)?;
    let sair = MenuItem::with_id(app, "sair", "&Sair do Kontro", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &estado,
            &PredefinedMenuItem::separator(app)?,
            &abrir,
            &configurar,
            &PredefinedMenuItem::separator(app)?,
            &ler,
            &pilula,
            &PredefinedMenuItem::separator(app)?,
            &sair,
        ],
    )?;
    app.manage(MenusDaBandeja { estado, pilula });

    let mut construtor = TrayIconBuilder::with_id("kontro").tooltip("Kontro · procurando controle");
    let desenho =
        bandeja::desenhar(inicial, bandeja::tamanho_do_icone(), limiares, sistema::barra_clara());
    if let Some(icone) = desenho {
        construtor = construtor.icon(icone);
    }

    construtor
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, evento| match evento.id.as_ref() {
            "abrir" => abrir_aba_principal(app, None),
            "configurar" => abrir_aba_principal(app, Some("config")),
            "pilula" => {
                atalho::alternar(app);
                marcar_pilula_no_menu(app);
            }
            "ler" => {
                if let Some(envio) = app.try_state::<mpsc::Sender<Pedido>>() {
                    let _ = envio.send(Pedido::LerAgora);
                }
            }
            "sair" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|icone, evento| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = evento
            {
                let app = icone.app_handle();
                let mesmo_gesto = app.try_state::<Arc<Compartilhado>>().is_some_and(|c| {
                    c.painel_escondido_em
                        .lock()
                        .unwrap()
                        .is_some_and(|quando| quando.elapsed() < MESMO_GESTO_QUE_FECHOU)
                });
                if mesmo_gesto {
                    return;
                }
                if let Some(painel) = app.get_webview_window(janelas::PAINEL) {
                    if painel.is_visible().unwrap_or(false) {
                        let _ = painel.hide();
                    } else {
                        let canto = rect.position.to_physical::<f64>(1.0);
                        let tamanho = rect.size.to_physical::<f64>(1.0);
                        let centro =
                            (canto.x + tamanho.width / 2.0, canto.y + tamanho.height / 2.0);
                        abrir_painel(app, Some(centro));
                    }
                }
            }
        })
        .build(app)?;

    Ok(())
}

fn atualizar_bandeja(
    app: &AppHandle,
    estado: &EstadoDoControle,
    limiares: Limiares,
    ultimo: &mut String,
    ultima_dica: &mut String,
) {
    if saindo(app) {
        return;
    }
    let Some(bandeja) = app.tray_by_id("kontro") else { return };

    let dica = bandeja::dica(estado, limiares);
    if dica != *ultima_dica {
        let _ = bandeja.set_tooltip(Some(dica.as_str()));
        *ultima_dica = dica;
    }

    marcar_pilula_no_menu(app);
    if let Some(menus) = app.try_state::<MenusDaBandeja>() {
        let linha = bandeja::linha_do_menu(estado, limiares);
        if menus.estado.text().ok().as_deref() != Some(linha.as_str()) {
            let _ = menus.estado.set_text(linha);
        }
    }

    let tamanho = bandeja::tamanho_do_icone();
    let barra_clara = sistema::barra_clara();
    let assinatura = format!(
        "{:?}|{:?}|{tamanho}|{}|{}|{barra_clara}",
        estado.via, estado.preenchimento, limiares.critico, limiares.aviso
    );
    if assinatura == *ultimo {
        return;
    }
    *ultimo = assinatura;

    if let Some(icone) = bandeja::desenhar(estado, tamanho, limiares, barra_clara) {
        let _ = bandeja.set_icon(Some(icone));
    }
}

fn avisar_versao_nova(app: &AppHandle, beta: bool, envio: mpsc::Sender<Pedido>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let ja_avisada = atualizacao::versao_encontrada();
        let consulta = atualizacao::procurar_bloqueando(&app, beta);
        let deu_certo = !matches!(consulta, atualizacao::Consulta::Falhou(_));
        let _ = envio.send(Pedido::VersaoConsultada { deu_certo });

        let novidade = match consulta {
            atualizacao::Consulta::Nova(novidade, _) => novidade,
            atualizacao::Consulta::EmDia => {
                let compartilhado = app.state::<Arc<Compartilhado>>();
                *compartilhado.novidade.lock().unwrap() = None;
                emitir_novidade(&app);
                return;
            }
            atualizacao::Consulta::Falhou(_) => return,
        };

        let titulo = if novidade.beta {
            format!("Kontro {} disponível (beta)", novidade.versao)
        } else {
            format!("Kontro {} disponível", novidade.versao)
        };
        let repetida = ja_avisada.as_deref() == Some(novidade.versao.as_str());
        let compartilhado = app.state::<Arc<Compartilhado>>();
        *compartilhado.novidade.lock().unwrap() = Some(novidade);
        emitir_novidade(&app);
        if repetida {
            return;
        }

        avisos::mostrar_com_destino(
            &app,
            &titulo,
            "Abra as configurações do Kontro para instalar.",
            avisos::imagem_do_app(),
            Some("config"),
        );
    });
}

fn versao_nova(compartilhado: &Compartilhado) -> Option<VersaoNova> {
    compartilhado.novidade.lock().unwrap().clone().map(|n| VersaoNova {
        versao: n.versao,
        notas: n.notas,
        beta: n.beta,
        atual: env!("CARGO_PKG_VERSION").to_string(),
    })
}

fn emitir_novidade(app: &AppHandle) {
    let Some(compartilhado) = app.try_state::<Arc<Compartilhado>>() else { return };
    let _ = app.emit("kontro://novidade", versao_nova(&compartilhado));
}

#[tauri::command]
fn estado_atual(compartilhado: tauri::State<Arc<Compartilhado>>) -> EstadoDoControle {
    compartilhado.estado.lock().unwrap().clone()
}

#[tauri::command]
fn controles(compartilhado: tauri::State<Arc<Compartilhado>>) -> Vec<EstadoDoControle> {
    compartilhado.todos.lock().unwrap().clone()
}

#[tauri::command]
fn renomear_controle(chave: String, nome: String, envio: tauri::State<mpsc::Sender<Pedido>>) {
    let _ = envio.send(Pedido::Renomear { chave, nome });
}

#[tauri::command]
fn esquecer_controle(chave: String, envio: tauri::State<mpsc::Sender<Pedido>>) {
    let _ = envio.send(Pedido::Esquecer { chave });
}

#[tauri::command]
fn serie_do_historico(compartilhado: tauri::State<Arc<Compartilhado>>) -> Vec<Amostra> {
    compartilhado.serie.lock().unwrap().clone()
}

#[tauri::command]
fn sessoes_do_controle(compartilhado: tauri::State<Arc<Compartilhado>>) -> Vec<Sessao> {
    compartilhado.sessoes.lock().unwrap().clone()
}

#[tauri::command]
fn saude_da_bateria(compartilhado: tauri::State<Arc<Compartilhado>>) -> Option<historico::Saude> {
    compartilhado.saude.lock().unwrap().clone()
}

#[derive(serde::Serialize)]
struct ResumoDoControle {
    serie: Vec<Amostra>,
    sessoes: Vec<Sessao>,
    saude: Option<historico::Saude>,
}

#[tauri::command]
fn resumo_do_controle(compartilhado: tauri::State<Arc<Compartilhado>>) -> ResumoDoControle {
    ResumoDoControle {
        serie: compartilhado.serie.lock().unwrap().clone(),
        sessoes: compartilhado.sessoes.lock().unwrap().clone(),
        saude: compartilhado.saude.lock().unwrap().clone(),
    }
}

#[tauri::command]
fn configuracoes(compartilhado: tauri::State<Arc<Compartilhado>>) -> Settings {
    compartilhado.config.lock().unwrap().clone()
}

#[tauri::command]
fn salvar_configuracoes(
    app: AppHandle,
    compartilhado: tauri::State<Arc<Compartilhado>>,
    novas: Settings,
) -> Salvo {
    let mut novas = novas;
    let mut recusadas = Vec::new();

    {
        let anterior = compartilhado.config.lock().unwrap().start_with_windows;
        if novas.start_with_windows != anterior
            && !inicio_automatico::definir(novas.start_with_windows)
        {
            novas.start_with_windows = inicio_automatico::ligado();
            recusadas.push("StartWithWindows".to_string());
        }
    }

    {
        let anterior = compartilhado.config.lock().unwrap().overlay_mode;
        if novas.overlay_mode != anterior {
            *compartilhado.sobreposicao_a_mao.lock().unwrap() = None;
        }
    }

    let anterior = compartilhado.config.lock().unwrap().clone();
    let mut recusas = atalho::devolver_as_invalidas(&mut novas, &anterior);
    novas.ajustar();

    for recusa in atalho::aplicar_sem_perder_o_anterior(&app, &mut novas, &anterior) {
        if !recusas.iter().any(|r| r.atalho == recusa.atalho) {
            recusas.push(recusa);
        }
    }
    *compartilhado.atalhos_recusados.lock().unwrap() = recusas.clone();
    let _ = app.emit("kontro://atalhos", &recusas);

    novas.salvar();
    *compartilhado.config.lock().unwrap() = novas.clone();

    if novas.theme != anterior.theme {
        janelas::vestir_material(&app, &novas);
    }

    if !*compartilhado.sobreposicao_solta.lock().unwrap() {
        janelas::posicionar_sobreposicao(&app, &novas, tela::Tela::atual().conta_como_jogo());
    }

    let _ = app.emit("kontro://config", &novas);

    Salvo { config: novas, recusadas }
}

#[derive(serde::Serialize)]
struct Salvo {
    config: Settings,
    recusadas: Vec<String>,
}

pub(crate) fn soltar_sobreposicao(app: &AppHandle, solta: bool) {
    let Some(compartilhado) = app.try_state::<Arc<Compartilhado>>() else { return };
    let Some(janela) = app.get_webview_window(janelas::SOBREPOSICAO) else { return };

    {
        let mut agora = compartilhado.sobreposicao_solta.lock().unwrap();
        if *agora == solta {
            return;
        }
        *agora = solta;
    }

    let _ = janela.set_ignore_cursor_events(!solta);
    janelas::vestir_estilos(&janela);

    let mut cfg = compartilhado.config.lock().unwrap().clone();

    if solta {
        janelas::posicionar_sobreposicao(app, &cfg, tela::Tela::atual().conta_como_jogo());
        janelas::mostrar_por_cima(&janela);
        let _ = app.emit("kontro://pilula-apareceu", ());
    } else {
        if let Some(pouso) = janelas::onde_a_sobreposicao_parou(app) {
            cfg.overlay_x = pouso.x;
            cfg.overlay_y = pouso.y;
            if cfg.overlay_monitor >= 0 && pouso.monitor >= 0 {
                cfg.overlay_monitor = pouso.monitor;
            }
            cfg.salvar();
            *compartilhado.config.lock().unwrap() = cfg.clone();
            let _ = app.emit("kontro://config", &cfg);
        }
        janelas::posicionar_sobreposicao(app, &cfg, tela::Tela::atual().conta_como_jogo());
    }

    let _ = app.emit("kontro://solta", solta);
}

#[tauri::command]
fn soltar_a_pilula(app: AppHandle, solta: bool) {
    soltar_sobreposicao(&app, solta);
}

#[tauri::command]
fn pilula_solta(compartilhado: tauri::State<Arc<Compartilhado>>) -> bool {
    *compartilhado.sobreposicao_solta.lock().unwrap()
}

#[tauri::command]
fn pilula_coberta(compartilhado: tauri::State<Arc<Compartilhado>>) -> Option<String> {
    compartilhado.coberta_por.lock().unwrap().clone()
}

#[tauri::command]
fn atalhos_recusados(compartilhado: tauri::State<Arc<Compartilhado>>) -> Vec<atalho::Recusa> {
    compartilhado.atalhos_recusados.lock().unwrap().clone()
}

#[tauri::command]
fn previa_da_pilula(compartilhado: tauri::State<Arc<Compartilhado>>, ligada: bool) {
    *compartilhado.previa_da_pilula.lock().unwrap() = ligada;
}

#[tauri::command]
fn pausar_atalhos(app: AppHandle, compartilhado: tauri::State<Arc<Compartilhado>>, pausar: bool) {
    if pausar {
        atalho::pausar(&app);
        return;
    }
    let cfg = compartilhado.config.lock().unwrap().clone();
    let recusas = atalho::aplicar(&app, &cfg);
    let _ = app.emit("kontro://atalhos", &recusas);
    *compartilhado.atalhos_recusados.lock().unwrap() = recusas;
}

#[tauri::command]
fn ler_agora(envio: tauri::State<mpsc::Sender<Pedido>>) {
    let _ = envio.send(Pedido::LerAgora);
}

#[derive(Clone, serde::Serialize)]
struct VersaoNova {
    versao: String,
    notas: Option<String>,
    beta: bool,
    atual: String,
}

fn consumir_marca_de_atualizacao() -> Option<String> {
    let marca = caminhos::arquivo("atualizando");
    let versao = std::fs::read_to_string(&marca).ok()?;
    let _ = std::fs::remove_file(&marca);
    Some(versao)
}

fn versao_de_origem(marca: Option<String>) -> Option<String> {
    marca.map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v != env!("CARGO_PKG_VERSION"))
}

pub(crate) fn marcar_atualizacao() {
    let _ = caminhos::gravar("atualizando", env!("CARGO_PKG_VERSION"));
}

pub(crate) fn desmarcar_atualizacao() {
    let _ = std::fs::remove_file(caminhos::arquivo("atualizando"));
}

#[tauri::command]
fn icone_do_jogo(compartilhado: tauri::State<Arc<Compartilhado>>, nome: String) -> Option<String> {
    if let Some(guardado) = compartilhado.icones.lock().unwrap().get(&nome) {
        return guardado.clone();
    }

    let caminho = compartilhado
        .jogos
        .lock()
        .unwrap()
        .iter()
        .find(|j| j.nome == nome)
        .map(|j| j.caminho.clone());

    let uri =
        caminho.map(PathBuf::from).filter(|c| c.exists()).and_then(|c| icone_do_jogo::como_uri(&c));

    compartilhado.icones.lock().unwrap().insert(nome, uri.clone());
    uri
}

#[tauri::command]
fn salvar_cartao(app: AppHandle, png: String) -> Result<String, String> {
    let bytes = de_base64(&png).ok_or("a imagem veio ilegível")?;

    let pasta = pasta_de_downloads(
        app.path().download_dir().ok(),
        std::env::var_os("USERPROFILE").map(PathBuf::from),
    )
    .ok_or("não achei a pasta Downloads")?;
    std::fs::create_dir_all(&pasta).map_err(|_| "não deu para gravar em Downloads")?;

    let destino = pasta.join(format!("kontro-{}.png", tempo::agora()));
    std::fs::write(&destino, bytes).map_err(|_| "não deu para gravar em Downloads")?;

    let _ = std::process::Command::new("explorer").arg("/select,").arg(&destino).spawn();

    Ok(destino.to_string_lossy().to_string())
}

fn pasta_de_downloads(do_windows: Option<PathBuf>, casa: Option<PathBuf>) -> Option<PathBuf> {
    do_windows.or_else(|| casa.map(|c| c.join("Downloads")))
}

fn de_base64(texto: &str) -> Option<Vec<u8>> {
    const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let mut juntos: u32 = 0;
    let mut quantos = 0;
    let mut saida = Vec::with_capacity(texto.len() / 4 * 3);

    for letra in texto.bytes() {
        if letra == b'=' || letra.is_ascii_whitespace() {
            continue;
        }
        let valor = ALFABETO.iter().position(|c| *c == letra)? as u32;
        juntos = (juntos << 6) | valor;
        quantos += 6;
        if quantos >= 8 {
            quantos -= 8;
            saida.push((juntos >> quantos) as u8);
        }
    }

    Some(saida)
}

#[tauri::command]
async fn abrir_guia(chave: String) -> Result<(), String> {
    let link = dispositivo::receptores::guias::link(&chave).ok_or("este guia não tem link")?;
    tauri::async_runtime::spawn_blocking(move || sistema::abrir_no_navegador(link))
        .await
        .ok()
        .filter(|abriu| *abriu)
        .map(|_| ())
        .ok_or_else(|| "não deu para abrir o navegador".to_string())
}

#[tauri::command]
fn windows_no_claro() -> bool {
    sistema::windows_no_claro()
}

#[tauri::command]
fn versao_do_app(compartilhado: tauri::State<Arc<Compartilhado>>) -> Versao {
    Versao {
        atual: env!("CARGO_PKG_VERSION").to_string(),
        veio_de: compartilhado.veio_de.lock().unwrap().clone(),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Versao {
    atual: String,
    veio_de: Option<String>,
}

#[tauri::command]
fn ultima_verificacao() -> i64 {
    atualizacao::ultima_checagem()
}

#[tauri::command]
fn versao_disponivel(compartilhado: tauri::State<Arc<Compartilhado>>) -> Option<VersaoNova> {
    versao_nova(&compartilhado)
}

#[derive(serde::Serialize)]
struct Busca {
    estado: &'static str,
    versao: Option<String>,
    notas: Option<String>,
    beta: bool,
    atual: String,
    motivo: Option<String>,
}

#[tauri::command]
async fn procurar_atualizacao(
    app: AppHandle,
    compartilhado: tauri::State<'_, Arc<Compartilhado>>,
) -> Result<Busca, String> {
    let atual = env!("CARGO_PKG_VERSION").to_string();
    let beta = compartilhado.config.lock().unwrap().beta_updates;
    let achado = atualizacao::procurar(&app, beta).await;

    Ok(match achado {
        atualizacao::Consulta::Nova(n, _) => {
            *compartilhado.novidade.lock().unwrap() = Some(n.clone());
            emitir_novidade(&app);
            Busca {
                estado: "nova",
                versao: Some(n.versao),
                notas: n.notas,
                beta: n.beta,
                atual,
                motivo: None,
            }
        }
        atualizacao::Consulta::EmDia => {
            *compartilhado.novidade.lock().unwrap() = None;
            emitir_novidade(&app);
            Busca { estado: "em-dia", versao: None, notas: None, beta: false, atual, motivo: None }
        }
        atualizacao::Consulta::Falhou(motivo) => Busca {
            estado: "falhou",
            versao: None,
            notas: None,
            beta: false,
            atual,
            motivo: Some(motivo),
        },
    })
}

#[tauri::command]
async fn instalar_atualizacao(
    app: AppHandle,
    compartilhado: tauri::State<'_, Arc<Compartilhado>>,
) -> Result<bool, String> {
    let _vez = atualizacao::vez_de_instalar().ok_or("a atualização já está em andamento")?;
    let beta = compartilhado.config.lock().unwrap().beta_updates;

    match atualizacao::procurar(&app, beta).await {
        atualizacao::Consulta::Nova(novidade, pacote) => {
            *compartilhado.novidade.lock().unwrap() = Some(novidade);
            emitir_novidade(&app);
            atualizacao::instalar(&app, pacote).await?;
            Ok(true)
        }
        atualizacao::Consulta::EmDia => {
            *compartilhado.novidade.lock().unwrap() = None;
            emitir_novidade(&app);
            Ok(false)
        }
        atualizacao::Consulta::Falhou(motivo) => Err(motivo),
    }
}

#[tauri::command]
async fn salvar_diagnostico(
    compartilhado: tauri::State<'_, Arc<Compartilhado>>,
) -> Result<String, String> {
    let destino = caminhos::arquivo("diagnostico.txt");
    let estados = compartilhado.todos.lock().unwrap().clone();
    let principal = compartilhado.estado.lock().unwrap().chave.clone();
    let sessoes = compartilhado.sessoes.lock().unwrap().clone();
    let pilula = compartilhado.pilula.get().copied();

    let coleta = move || {
        dispositivo::iniciar_apartamento();
        caminhos::garantir_dir();
        diagnostico::escrever(
            &destino.to_string_lossy(),
            Some(diagnostico::AoVivo {
                principal: &principal,
                estados: &estados,
                sessoes: &sessoes,
                pilula,
            }),
        )
        .map_err(|e| e.to_string())?;

        let _ = std::process::Command::new("explorer").arg("/select,").arg(&destino).spawn();

        Ok(destino.to_string_lossy().to_string())
    };
    tauri::async_runtime::spawn_blocking(coleta).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn telas(app: AppHandle) -> Vec<Tela> {
    let principal = app.primary_monitor().ok().flatten().map(|m| *m.position());
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let tamanho = m.size().to_logical::<f64>(m.scale_factor());
            Tela {
                largura: tamanho.width.round() as u32,
                altura: tamanho.height.round() as u32,
                principal: Some(*m.position()) == principal,
            }
        })
        .collect()
}

#[derive(serde::Serialize)]
struct Tela {
    largura: u32,
    altura: u32,
    principal: bool,
}

#[tauri::command]
fn mostrar_janela(app: AppHandle, rotulo: String) {
    if rotulo == janelas::PRINCIPAL {
        trazer_principal(&app);
        return;
    }
    if let Some(j) = app.get_webview_window(&rotulo) {
        let _ = j.show();
    }
}

#[tauri::command]
fn abrir_aba(app: AppHandle, aba: Option<String>) {
    abrir_aba_principal(&app, aba.as_deref());
}

fn marcar_pilula_no_menu(app: &AppHandle) {
    let Some(menus) = app.try_state::<MenusDaBandeja>() else { return };
    let visivel = app
        .get_webview_window(janelas::SOBREPOSICAO)
        .and_then(|j| j.is_visible().ok())
        .unwrap_or(false);
    if menus.pilula.is_checked().ok() != Some(visivel) {
        let _ = menus.pilula.set_checked(visivel);
    }
}

#[tauri::command]
fn ajustar_tamanho_da_sobreposicao(
    app: AppHandle,
    compartilhado: tauri::State<Arc<Compartilhado>>,
    largura: f64,
    altura: f64,
) {
    let largura = largura.clamp(80.0, 1200.0);
    let altura = altura.clamp(40.0, 400.0);

    let cfg = compartilhado.config.lock().unwrap().clone();
    let solta = *compartilhado.sobreposicao_solta.lock().unwrap();
    janelas::redimensionar_sobreposicao(&app, &cfg, solta, largura, altura);
}

#[tauri::command]
fn ajustar_altura_do_painel(app: AppHandle, altura: f64) {
    let Some(janela) = app.get_webview_window(janelas::PAINEL) else { return };
    if !janela.is_visible().unwrap_or(false) {
        return;
    }
    let Some(c) = app.try_state::<Arc<Compartilhado>>() else { return };
    let altura = altura.clamp(200.0, 900.0);
    *c.altura_do_painel.lock().unwrap() = altura;
    let icone = *c.icone_do_painel.lock().unwrap();
    janelas::assentar_painel(&app, icone, altura);
}

#[tauri::command]
fn esconder_janela(app: AppHandle, rotulo: String) {
    if let Some(j) = app.get_webview_window(&rotulo) {
        let _ = j.hide();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_marca_da_propria_versao_nao_conta_como_atualizacao() {
        assert_eq!(versao_de_origem(None), None);
        assert_eq!(versao_de_origem(Some(format!("{}\n", env!("CARGO_PKG_VERSION")))), None);
        assert_eq!(versao_de_origem(Some("0.0.1\n".into())), Some("0.0.1".into()));
    }

    #[test]
    fn a_saida_segura_o_primeiro_pedido_e_libera_depois_de_gravar() {
        let saida = Saida::default();
        assert!(!saida.comecou());
        assert_eq!(saida.pedir(), PassoDaSaida::Gravar);
        assert!(saida.comecou());
        assert_eq!(saida.pedir(), PassoDaSaida::Esperar);
        assert!(!saida.concluida());
        saida.concluir();
        assert_eq!(saida.pedir(), PassoDaSaida::Sair);
    }

    #[test]
    fn quem_pede_ao_ciclo_espera_a_gravacao_terminar() {
        let (envio, pedidos) = mpsc::channel::<Pedido>();
        let gravou = Arc::new(AtomicBool::new(false));
        let marca = gravou.clone();
        let ciclo = std::thread::spawn(move || {
            if let Ok(Pedido::Encerrar(feito)) = pedidos.recv() {
                std::thread::sleep(Duration::from_millis(50));
                marca.store(true, Ordering::SeqCst);
                let _ = feito.send(());
            }
        });
        assert!(pedir_ao_ciclo(&envio, Pedido::Encerrar, Duration::from_secs(5)));
        assert!(gravou.load(Ordering::SeqCst));
        let _ = ciclo.join();
        assert!(!pedir_ao_ciclo(&envio, Pedido::Encerrar, Duration::from_secs(5)));
    }

    #[test]
    fn a_pasta_downloads_e_a_que_o_windows_informa() {
        let movida = PathBuf::from(r"D:\Downloads");
        let casa = PathBuf::from(r"C:\Users\ana");
        assert_eq!(pasta_de_downloads(Some(movida.clone()), Some(casa.clone())), Some(movida));
        assert_eq!(pasta_de_downloads(None, Some(casa.clone())), Some(casa.join("Downloads")));
        assert_eq!(pasta_de_downloads(None, None), None);
    }

    #[test]
    fn o_base64_que_o_front_manda_volta_a_ser_bytes() {
        let bytes: Vec<u8> = (0u8..=255).collect();
        let texto = crate::icone_do_jogo::base64_para_teste(&bytes);
        assert_eq!(de_base64(&texto), Some(bytes));
    }

    #[test]
    fn base64_com_quebra_de_linha_ainda_volta() {
        assert_eq!(de_base64("Zm9v\nYmFy"), Some(b"foobar".to_vec()));
    }
}
