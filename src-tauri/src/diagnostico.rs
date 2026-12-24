use std::fmt::Write;

use crate::conhecidos::Conhecidos;
use crate::dispositivo::descoberta::{self, Controle};
use crate::dispositivo::receptores::consulta::{self, Relato};
use crate::dispositivo::receptores::{self, Exame, Identidade};
use crate::dispositivo::{gatt, hid, pnp, vigia, xinput};
use crate::historico::Sessao;
use crate::modelo::{EstadoDoControle, Precisao};

pub struct AoVivo<'a> {
    pub principal: &'a str,
    pub estados: &'a [EstadoDoControle],
    pub sessoes: &'a [Sessao],
    pub pilula: Option<isize>,
}

pub fn escrever(caminho: &str, ao_vivo: Option<AoVivo>) -> std::io::Result<()> {
    let mut t = String::new();

    let _ = writeln!(t, "Kontro {} - diagnostico", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(t, "{}", "=".repeat(60));
    let _ = writeln!(t);

    let controles = descoberta::descobrir();
    let mut enderecos: Vec<u64> = controles.iter().map(|c| c.endereco).collect();
    enderecos.extend(Conhecidos::carregar().itens().iter().map(|c| c.como_controle().endereco));
    if let Some(v) = &ao_vivo {
        enderecos.extend(v.estados.iter().filter_map(|e| u64::from_str_radix(&e.chave, 16).ok()));
    }

    secao_versao(&mut t);
    secao_xinput(&mut t);
    secao_bluetooth(&mut t, &enderecos);
    secao_pnp(&mut t, &controles);
    secao_hid(&mut t, &controles);
    secao_receptores(&mut t, &controles);
    secao_descoberta(&mut t, &controles);
    secao_tela(&mut t, ao_vivo.as_ref().and_then(|v| v.pilula));
    match ao_vivo {
        Some(v) => {
            let _ = writeln!(t, "=== Vigia de dispositivos ===");
            contar_avisos_do_vigia(&mut t);
            let _ = writeln!(t);
            secao_do_app(&mut t, &v)
        }
        None => {
            secao_vigia(&mut t);
            secao_monitor(&mut t);
        }
    }
    secao_consultas(&mut t, &controles, &consulta::ultimas());

    std::fs::write(caminho, t)
}

fn secao_versao(t: &mut String) {
    let _ = writeln!(t, "=== Versao ===");
    let _ = writeln!(t, "   instalada: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(t, "   publicadas em github.com/riqueamais/kontro/releases");
    let _ = writeln!(t);
}

fn secao_xinput(t: &mut String) {
    let _ = writeln!(t, "=== XInput (cabo, adaptador sem fio e dongle) ===");
    let linhas = xinput::descrever();
    if linhas.is_empty() {
        let _ = writeln!(t, "   (nenhum controle visivel ao XInput)");
    } else {
        for l in linhas {
            let _ = writeln!(t, "   {l}");
        }
    }
    let _ = writeln!(t, "   slots ocupados: {:?}", xinput::slots_conectados());
    let alimentacao = xinput::alimentacao();
    let _ = writeln!(t, "   algum no cabo : {}", alimentacao.algum_no_cabo);
    let _ = writeln!(t, "   algum na bateria: {}", alimentacao.algum_na_bateria);
    let _ = writeln!(t);
}

fn mascarar(identificador: &str) -> String {
    const FIM_DO_UUID_DO_BLUETOOTH: &str = "00805f9b34fb";
    const QUANTO_FICA: usize = 4;

    let mut saida = String::new();
    let mut trecho = String::new();
    let fechar = |trecho: &mut String, saida: &mut String| {
        let identifica = trecho.len() >= 12
            && trecho.contains(|c: char| c.is_ascii_digit())
            && !trecho.eq_ignore_ascii_case(FIM_DO_UUID_DO_BLUETOOTH);
        if identifica {
            saida.push_str("***");
            saida.push_str(&trecho[trecho.len() - QUANTO_FICA..]);
        } else {
            saida.push_str(trecho);
        }
        trecho.clear();
    };

    for letra in identificador.chars() {
        if letra.is_ascii_alphanumeric() {
            trecho.push(letra);
        } else {
            fechar(&mut trecho, &mut saida);
            saida.push(letra);
        }
    }
    fechar(&mut trecho, &mut saida);
    saida
}

fn mascarar_container(container: &str) -> String {
    let limpo: String = container.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    mascarar(&limpo)
}

fn no_e_de_controle(no: &pnp::NoDeBateria, controles: &[Controle]) -> bool {
    let instancia = no.instancia.to_lowercase();
    controles.iter().any(|c| {
        let mesmo_container =
            !c.container.is_empty() && c.container.eq_ignore_ascii_case(&no.container);
        let mesmo_endereco = c.endereco != 0 && instancia.contains(&format!("{:012x}", c.endereco));
        mesmo_container || mesmo_endereco
    })
}

fn secao_bluetooth(t: &mut String, enderecos: &[u64]) {
    let _ = writeln!(t, "=== Bluetooth LE pareados ===");
    let _ = writeln!(t, "   Nome so de controle; do endereco ficam os 4 ultimos digitos.");
    let (controles, outros): (Vec<_>, Vec<_>) =
        gatt::pareados().into_iter().partition(|(endereco, _)| enderecos.contains(endereco));
    if controles.is_empty() {
        let _ = writeln!(t, "   (nenhum controle pareado)");
    }
    for (endereco, nome) in controles {
        let estado = if gatt::conectado(endereco) { "conectado" } else { "desconectado" };
        let _ = writeln!(t, "   {nome}   [{}]   {estado}", mascarar(&format!("{endereco:012x}")));
    }
    let _ = writeln!(t, "   outros aparelhos pareados: {}", outros.len());
    let _ = writeln!(t);
}

fn secao_pnp(t: &mut String, controles: &[Controle]) {
    let _ = writeln!(t, "=== Carga que o Windows guarda, por dispositivo ===");
    let _ = writeln!(t, "   A data importa: valor anterior a ligacao atual e de outra sessao.");
    let (nos, outros): (Vec<_>, Vec<_>) =
        pnp::nos_com_bateria().into_iter().partition(|no| no_e_de_controle(no, controles));
    if nos.is_empty() {
        let _ = writeln!(t, "   (nenhum controle ligado expoe carga por esta via)");
    }
    for no in nos {
        let quando = match no.medido_em {
            Some(ms) => crate::tempo::para_texto(ms),
            None => "sem data".to_string(),
        };
        let _ = writeln!(t, "   {}: {}%   ({quando})", no.nome, no.percentual);
        let _ = writeln!(t, "      instancia={}", mascarar(&no.instancia));
        let _ = writeln!(t, "      container={}", mascarar_container(&no.container));
    }
    let _ = writeln!(t, "   outros aparelhos com carga guardada: {}", outros.len());
    let _ = writeln!(t);
}

fn secao_hid(t: &mut String, controles: &[Controle]) {
    let _ = writeln!(t, "=== HID: carga informada pelo proprio dispositivo ===");
    let _ = writeln!(t, "   E por aqui que muitos controles de dongle publicam a bateria.");

    let com_hid: Vec<_> = controles.iter().filter(|c| !c.id_hid.is_empty()).collect();
    if com_hid.is_empty() {
        let _ = writeln!(t, "   (nenhum controle HID presente)");
    }
    for c in com_hid {
        let leitura = hid::ler(&c.id_hid);
        let resposta = if leitura.tem() {
            format!("{}%", leitura.valor)
        } else {
            "sem controle de carga".to_string()
        };
        let _ = writeln!(t, "   {}: {resposta}", c.nome);
    }
    let _ = writeln!(t);
}

fn secao_receptores(t: &mut String, controles: &[Controle]) {
    let _ = writeln!(t, "=== Carga escutada dos relatorios do controle ===");
    let _ = writeln!(t, "   Aqui so se escuta. Os modelos que precisam de um pedido estao em");
    let _ = writeln!(t, "   \"Carga perguntada ao receptor\", no fim.");

    let mut algum = false;
    for c in controles {
        let Some(quem) = c.identidade() else { continue };
        algum = true;
        let leitor = quem.leitor();
        let exame = leitor
            .filter(|_| !c.id_hid.is_empty())
            .map(|l| receptores::escutar(l, quem.pid, &c.id_hid, c.por_bluetooth()));
        let _ = writeln!(t, "   {}", c.nome);
        let _ = writeln!(t, "      {}", descrever_exame(quem, leitor.map(|l| l.nome), exame));
    }
    if !algum {
        let _ = writeln!(t, "   (nenhum controle com fabricante e modelo conhecidos)");
    }
    let _ = writeln!(t);
}

fn descrever_exame(quem: Identidade, leitor: Option<&str>, exame: Option<Exame>) -> String {
    let mut linha = format!(
        "vid={:04x} pid={:04x}   leitor={}",
        quem.vid,
        quem.pid,
        leitor.unwrap_or("nenhum")
    );
    if let Some(exame) = exame {
        descrever_resultado(&mut linha, exame);
    }
    linha
}

fn descrever_resultado(linha: &mut String, exame: Exame) {
    if let Some(tamanho) = exame.tamanho {
        let id = exame.id.map_or("sem id".to_string(), |id| format!("id=0x{id:02x}"));
        let _ = write!(linha, "   ultimo relatorio: {id} com {tamanho} bytes");
    }
    let _ = match exame.resultado {
        Ok(carga) if !carga.leitura.tem() => {
            write!(linha, "   respondeu sem numero   {:?}", carga.energia)
        }
        Ok(carga) => write!(
            linha,
            "   leu {}{}   {:?}",
            carga.leitura.valor,
            if carga.leitura.precisao == Precisao::Exata { "%" } else { " de 3" },
            carga.energia
        ),
        Err(motivo) => write!(linha, "   nao leu: {}", motivo.descrever()),
    };
}

fn secao_consultas(t: &mut String, controles: &[Controle], relatos: &[(String, Relato)]) {
    let _ = writeln!(t, "=== Carga perguntada ao receptor ===");
    let _ =
        writeln!(t, "   Uma consulta por minuto, so com pedidos de leitura: nenhum troca modo,");
    let _ = writeln!(t, "   luz ou vibracao. O endereco que vier na resposta nao entra aqui.");

    for (chave, relato) in relatos {
        let _ = writeln!(t, "   chave={}", mascarar(chave));
        let _ = writeln!(t, "      {}", descrever_relato(relato));
    }
    let sem_relato = controles.iter().filter(|c| !c.por_bluetooth()).filter_map(|c| {
        let quem = c.identidade()?;
        let modelo = quem.modelo_que_responde()?;
        relatos.iter().all(|(_, r)| r.quem != quem).then_some((quem, modelo.nome))
    });
    let mut faltou = false;
    for (quem, modelo) in sem_relato {
        faltou = true;
        let _ = writeln!(
            t,
            "   vid={:04x} pid={:04x}   modelo={modelo}   ainda sem resposta",
            quem.vid, quem.pid
        );
    }
    if relatos.is_empty() && !faltou {
        let _ = writeln!(t, "   (nenhum controle ligado precisa de pedido)");
    }
    let _ = writeln!(t);
}

fn descrever_relato(relato: &Relato) -> String {
    let mut linha = format!(
        "vid={:04x} pid={:04x}   modelo={}   canais={}",
        relato.quem.vid, relato.quem.pid, relato.modelo, relato.canais
    );
    if let Some(pedido) = relato.conversa.pedido {
        let _ = write!(linha, "   pedido={pedido:?}");
    }
    descrever_resultado(&mut linha, relato.conversa.exame);
    linha
}

fn secao_vigia(t: &mut String) {
    let _ = writeln!(t, "=== Vigia de dispositivos ===");

    let (aviso, avisos) = std::sync::mpsc::channel();
    let vigia = vigia::observar(aviso);
    let _ = writeln!(t, "   observadores de pe: {} (esperado: 4)", vigia.quantos());

    std::thread::sleep(std::time::Duration::from_secs(2));
    let _ = writeln!(t, "   avisos em 2 segundos: {}", avisos.try_iter().count());
    contar_avisos_do_vigia(t);
    let _ = writeln!(t);
}

fn contar_avisos_do_vigia(t: &mut String) {
    let _ = writeln!(
        t,
        "   avisos depois da enumeracao inicial: {}   (ligar e desligar um controle soma)",
        vigia::avisos_depois_da_enumeracao()
    );
}

fn secao_monitor(t: &mut String) {
    let mut monitor = crate::monitor::Monitor::novo();
    let mut panorama = None;
    let comeco = crate::tempo::agora();

    while crate::tempo::agora() - comeco < 15_000 {
        if let Some(p) = monitor.ciclo() {
            panorama = Some(p);
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }

    let Some(panorama) = panorama else {
        let _ = writeln!(
            t,
            "=== O que o monitor conclui ===\n   (o ciclo nao chegou a produzir estado)"
        );
        return;
    };

    let sessoes: Vec<Sessao> = monitor.historico().sessoes(&panorama.principal.chave);
    secao_do_app(
        t,
        &AoVivo {
            principal: &panorama.principal.chave,
            estados: &panorama.todos,
            sessoes: &sessoes,
            pilula: None,
        },
    );
}

fn secao_tela(t: &mut String, pilula: Option<isize>) {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongPtrW, IsWindowVisible, GWL_EXSTYLE, WS_EX_APPWINDOW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    use crate::tela::{self, Tela};

    let _ = writeln!(t, "=== Tela ===");
    let _ =
        writeln!(t, "   Quem entra aqui e so o nome do programa, nunca o caminho nem o titulo.");

    let estado = Tela::atual();
    let _ = writeln!(t, "   QUNS={}   {}", estado.bruto(), estado.descrever());
    let _ = writeln!(t, "   conta como jogo: {}", estado.conta_como_jogo());

    let em_foco = unsafe { GetForegroundWindow() };
    if em_foco.is_invalid() {
        let _ = writeln!(t, "   em foco: (nenhuma janela)");
    } else {
        let nome = crate::jogo::executavel_de(em_foco)
            .map(|c| crate::jogo::batizar(&c))
            .unwrap_or_else(|| "(sem acesso ao processo)".into());
        let _ = writeln!(t, "   em foco: {nome}");

        let mut info =
            MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = unsafe { MonitorFromWindow(em_foco, MONITOR_DEFAULTTONEAREST) };
        let tem_monitor = unsafe { GetMonitorInfoW(monitor, &mut info).as_bool() };
        match (tela::retangulo(em_foco), tem_monitor) {
            (Some(j), true) => {
                let m = info.rcMonitor;
                let cobre = j.left <= m.left
                    && j.top <= m.top
                    && j.right >= m.right
                    && j.bottom >= m.bottom;
                let _ = writeln!(
                    t,
                    "   janela {}x{} em ({},{})   monitor {}x{} em ({},{})   cobre o monitor: {cobre}",
                    j.right - j.left,
                    j.bottom - j.top,
                    j.left,
                    j.top,
                    m.right - m.left,
                    m.bottom - m.top,
                    m.left,
                    m.top
                );
            }
            _ => {
                let _ = writeln!(t, "   janela em foco sem retangulo legivel");
            }
        }
    }

    let Some(valor) = pilula else {
        let _ = writeln!(t, "   (sem pilula: modo --diagnose)");
        let _ = writeln!(t);
        return;
    };

    let alvo = crate::janelas::hwnd_de_valor(valor);
    let estilo = unsafe { GetWindowLongPtrW(alvo, GWL_EXSTYLE) } as u32;
    let nomes = [
        (WS_EX_TOPMOST.0, "TOPMOST"),
        (WS_EX_TOOLWINDOW.0, "TOOLWINDOW"),
        (WS_EX_NOACTIVATE.0, "NOACTIVATE"),
        (WS_EX_LAYERED.0, "LAYERED"),
        (WS_EX_TRANSPARENT.0, "TRANSPARENT"),
        (WS_EX_APPWINDOW.0, "APPWINDOW"),
    ];
    let ligados: Vec<&str> =
        nomes.iter().filter(|(bit, _)| estilo & bit != 0).map(|(_, nome)| *nome).collect();
    let _ = writeln!(t, "   pilula: EXSTYLE=0x{estilo:08x}   {}", ligados.join(" | "));
    let _ = writeln!(t, "   pilula visivel: {}", unsafe { IsWindowVisible(alvo).as_bool() });

    let por_cima = tela::alguem_por_cima(alvo)
        .map(|j| {
            crate::jogo::executavel_de(j)
                .map(|c| crate::jogo::batizar(&c))
                .unwrap_or_else(|| "(sem acesso ao processo)".into())
        })
        .unwrap_or_else(|| "ninguem".into());
    let _ = writeln!(t, "   por cima da pilula: {por_cima}");
    let _ = writeln!(t);
}

fn secao_do_app(t: &mut String, v: &AoVivo) {
    use crate::modelo::Via;

    let _ = writeln!(t, "=== O que o monitor conclui ===");

    for estado in v.estados {
        let marca = if estado.chave == v.principal { "  <- principal" } else { "" };
        let _ = writeln!(t, "   {}{marca}", estado.nome);
        let _ = writeln!(t, "      chave={}", mascarar(&estado.chave));
        let _ = writeln!(
            t,
            "      via={:?}   carga={}   precisao={:?}",
            estado.via,
            if estado.texto_da_carga.is_empty() { "nenhuma" } else { &estado.texto_da_carga },
            estado.precisao
        );
        let quando = match estado.lido_em {
            Some(ms) => crate::tempo::para_texto(ms),
            None => "nunca".to_string(),
        };
        let _ = writeln!(
            t,
            "      lido em {quando}   {}",
            if estado.leitura_antiga { "(ultima conhecida)" } else { "(ao vivo)" }
        );
        if estado.via == Via::Cabo {
            let _ = writeln!(
                t,
                "      carregando={}   cabo confirmado={}",
                estado.carregando, !estado.cabo_incerto
            );
        }
        if let Some(a) = &estado.autonomia {
            let _ = writeln!(t, "      autonomia: {a}");
        }

        if estado.chave != v.principal {
            continue;
        }
        if v.sessoes.is_empty() {
            let _ = writeln!(t, "      sessoes: nenhuma registrada");
        }
        for s in v.sessoes.iter().take(6) {
            let minutos = (s.fim - s.inicio) / 60_000;
            let _ = writeln!(
                t,
                "      sessao {} -> {}   {}% -> {}%   {minutos} min",
                crate::tempo::para_texto(s.inicio),
                crate::tempo::para_texto(s.fim),
                s.de,
                s.ate
            );
        }
    }
    let _ = writeln!(t);
}

fn secao_descoberta(t: &mut String, controles: &[Controle]) {
    let _ = writeln!(t, "=== Resultado final da descoberta (o que o app mostra) ===");
    if controles.is_empty() {
        let _ = writeln!(t, "   (nenhum controle ligado agora)");
    }
    for c in controles {
        let via = if c.endereco != 0 {
            "Bluetooth".to_string()
        } else if c.slot_xinput >= 0 {
            format!("somente XInput, slot {}", c.slot_xinput)
        } else {
            "HID".to_string()
        };
        let _ = writeln!(t, "   {}", c.nome);
        let _ = writeln!(t, "      chave={}   via={via}", mascarar(&c.chave()));
        if !c.container.is_empty() {
            let _ = writeln!(t, "      container={}", mascarar_container(&c.container));
        }
        if !c.id_hid.is_empty() {
            let _ = writeln!(t, "      hid={}", mascarar(&c.id_hid));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_mascara_deixa_so_o_fim_do_endereco() {
        assert_eq!(mascarar("408e2c82242f"), "***242f");
        assert_eq!(
            mascarar(
                r"BTHLEDEVICE\{0000180F-0000-1000-8000-00805F9B34FB}_DEV_VID&02045E_PID&0B13_REV&0517_408E2C82242F\9&1A2B3C4D&0&0030"
            ),
            r"BTHLEDEVICE\{0000180F-0000-1000-8000-00805F9B34FB}_DEV_VID&02045E_PID&0B13_REV&0517_***242F\9&1A2B3C4D&0&0030"
        );
    }

    #[test]
    fn a_mascara_cobre_o_numero_de_serie_e_a_chave_por_hid() {
        assert_eq!(
            mascarar(r"USB\VID_045E&PID_0B12\3039373133313930333931333332"),
            r"USB\VID_045E&PID_0B12\***3332"
        );
        assert_eq!(mascarar("hid:c0ce6mi0381f2e3d4c0000004d1e55b2f16f11cf"), "hid:***11cf");
        assert_eq!(mascarar("xinput:0"), "xinput:0");
    }

    #[test]
    fn o_exame_diz_o_que_leu_ou_por_que_nao_leu() {
        use crate::dispositivo::receptores::Motivo;

        let quem = Identidade { vid: 0x2dc8, pid: 0x6012 };
        let curto = Exame { tamanho: Some(12), id: Some(4), resultado: Err(Motivo::Curto) };
        assert_eq!(
            descrever_exame(quem, Some("8BitDo"), Some(curto)),
            "vid=2dc8 pid=6012   leitor=8BitDo   ultimo relatorio: id=0x04 com 12 bytes   \
             nao leu: relatorio curto demais para trazer a carga"
        );
        assert_eq!(descrever_exame(quem, None, None), "vid=2dc8 pid=6012   leitor=nenhum");
    }

    #[test]
    fn a_consulta_diz_o_canal_o_pedido_e_o_motivo_sem_o_endereco_do_receptor() {
        use crate::dispositivo::receptores::Motivo;

        let quem = Identidade { vid: 0x3537, pid: 0x1098 };
        let nova = |resultado| Relato::da_nova_2_para_teste(resultado);
        assert_eq!(
            descrever_relato(&nova(Err(Motivo::SemCarga))),
            "vid=3537 pid=1098   modelo=GameSir Nova 2   canais=1   pedido=00 01 01   \
             ultimo relatorio: sem id com 65 bytes   nao leu: o controle nao preencheu a carga"
        );

        let mut t = String::new();
        let controles = [Controle {
            id_instancia: r"USB\VID_3537&PID_1098&MI_00\7&1".into(),
            slot_xinput: 0,
            ..Default::default()
        }];
        assert_eq!(controles[0].identidade(), Some(quem));
        secao_consultas(&mut t, &controles, &[]);
        assert!(t.contains("modelo=GameSir Nova 2   ainda sem resposta"), "{t}");
        t.clear();
        secao_consultas(&mut t, &controles, &[("xinput:0".into(), nova(Err(Motivo::SemCanal)))]);
        assert!(!t.contains("ainda sem resposta"), "{t}");
        t.clear();
        secao_consultas(&mut t, &[], &[]);
        assert!(t.contains("nenhum controle ligado precisa de pedido"), "{t}");
    }

    #[test]
    fn o_container_so_serve_para_cruzar_linhas() {
        let container = "{5D6E1B1A-0000-1234-FFFF-408E2C82242F}";
        assert_eq!(mascarar_container(container), "***242F");
        assert_eq!(mascarar_container(""), "");
    }

    #[test]
    fn fone_com_bateria_nao_e_controle() {
        let no = |container: &str, instancia: &str| pnp::NoDeBateria {
            nome: "aparelho".into(),
            instancia: instancia.into(),
            container: container.into(),
            percentual: 50,
            medido_em: None,
        };
        let controles =
            [Controle { endereco: 0x408e2c82242f, container: "{C1}".into(), ..Default::default() }];
        assert!(no_e_de_controle(&no("{c1}", ""), &controles));
        assert!(no_e_de_controle(&no("", r"BTHLE\DEV_408E2C82242F\7&1"), &controles));
        assert!(!no_e_de_controle(&no("{c2}", r"BTHLE\DEV_001122334455\7&1"), &controles));
        assert!(!no_e_de_controle(&no("", ""), &controles));
    }
}
