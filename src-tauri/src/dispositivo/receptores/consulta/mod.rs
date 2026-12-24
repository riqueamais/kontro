mod canal;
mod fila;
mod flydigi;
mod gamesir;
mod oito_bitdo;
mod pedidos;

use std::time::Duration;

use super::escuta::{sem_id_vazio, Espera};
use super::{Carga, Exame, Identidade, Motivo};
use canal::{Canal, CanalDoFabricante, Interface};
use pedidos::Pedido;

pub use fila::{ultimas, Consultor, ATUAL_POR_MS, VALIDADE_MS};

const CONTAINERS_QUE_NAO_IDENTIFICAM: [&str; 2] =
    ["00000000000000000000000000000000", "0000000000000000ffffffffffffffff"];

pub struct Modelo {
    pub nome: &'static str,
    vid: u16,
    pids: &'static [u16],
    pagina: u16,
    uso: Option<u16>,
    preferido: Option<u16>,
    conversar: fn(&mut Sessao, u16) -> Conversa,
}

const MODELOS: [&Modelo; 6] = [
    &flydigi::FLYDIGI,
    &gamesir::NOVA_2,
    &gamesir::SUPER_NOVA,
    &gamesir::CYCLONE_2,
    &gamesir::G7_PRO,
    &oito_bitdo::ULTIMATE_2_EM_MODO_X,
];

impl Identidade {
    pub fn modelo_que_responde(self) -> Option<&'static Modelo> {
        MODELOS.iter().find(|m| m.vid == self.vid && m.pids.contains(&self.pid)).copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alvo {
    pub quem: Identidade,
    container: String,
    unico: bool,
}

impl Alvo {
    pub fn novo(quem: Identidade, container: &str, unico: bool) -> Self {
        Alvo { quem, container: container_que_identifica(container), unico }
    }

    fn mesmo_aparelho(&self, outro: &Alvo) -> bool {
        self.quem == outro.quem
            && self.container == outro.container
            && (self.unico == outro.unico || !self.container.is_empty())
    }
}

fn container_que_identifica(container: &str) -> String {
    let limpo: String = container
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if CONTAINERS_QUE_NAO_IDENTIFICAM.contains(&limpo.as_str()) {
        String::new()
    } else {
        limpo
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conversa<T = Carga> {
    pub pedido: Option<Pedido>,
    pub exame: Exame<T>,
}

impl<T> Conversa<T> {
    fn sem_pedido(motivo: Motivo) -> Self {
        Conversa { pedido: None, exame: Exame { tamanho: None, id: None, resultado: Err(motivo) } }
    }

    fn com<U>(self, resultado: Result<U, Motivo>) -> Conversa<U> {
        let Exame { tamanho, id, .. } = self.exame;
        Conversa { pedido: self.pedido, exame: Exame { tamanho, id, resultado } }
    }

    fn encerra(&self) -> bool {
        matches!(self.exame.resultado, Ok(_) | Err(Motivo::NaoEscreveu | Motivo::Cancelada))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relato {
    pub quem: Identidade,
    pub modelo: &'static str,
    pub canais: usize,
    pub conversa: Conversa,
}

#[cfg(test)]
impl Relato {
    pub fn da_nova_2_para_teste(resultado: Result<Carga, Motivo>) -> Self {
        Relato {
            quem: Identidade { vid: 0x3537, pid: 0x1098 },
            modelo: gamesir::NOVA_2.nome,
            canais: 1,
            conversa: Conversa {
                pedido: Some(pedidos::GAMESIR_NOVA),
                exame: Exame { tamanho: Some(65), id: None, resultado },
            },
        }
    }
}

pub struct Sessao<'a> {
    canal: &'a mut dyn Canal,
    vale: &'a dyn Fn() -> bool,
}

struct Troca {
    pedidos: &'static [Pedido],
    prazo: Duration,
    repete_a_cada: Duration,
}

fn trocar<T: Copy>(
    sessao: &mut Sessao,
    troca: Troca,
    interpretar: impl Fn(&[u8]) -> Result<T, Motivo>,
) -> Conversa<T> {
    let limite = sessao.canal.agora() + troca.prazo;
    let mut conversa = Conversa::sem_pedido(Motivo::SemRelatorio);
    let mut proximo_pedido = sessao.canal.agora();
    let mut pedidos = troca.pedidos.iter().copied().cycle();

    loop {
        if !(sessao.vale)() {
            return conversa.com(Err(Motivo::Cancelada));
        }
        let agora = sessao.canal.agora();
        if agora >= limite {
            return conversa;
        }
        if agora >= proximo_pedido {
            let Some(pedido) = pedidos.next() else { return conversa };
            conversa.pedido = Some(pedido);
            if let Err(motivo) = sessao.canal.escrever(pedido) {
                return conversa.com(Err(motivo));
            }
            proximo_pedido = agora + troca.repete_a_cada;
        }

        let ate = proximo_pedido.min(limite);
        let espera = ate.saturating_sub(sessao.canal.agora()).max(Duration::from_millis(1));
        let bruto = match sessao.canal.proximo(espera) {
            Espera::Chegou(bruto) => bruto,
            Espera::Nada => continue,
            Espera::Falhou => return conversa,
        };
        let Some(bytes) = sem_id_vazio(&bruto) else { continue };
        let resultado = interpretar(&bytes);
        if resultado.is_ok() || peso(&resultado) >= peso(&conversa.exame.resultado) {
            let id = bruto.first().copied().filter(|id| *id != 0);
            conversa.exame = Exame { tamanho: Some(bruto.len()), id, resultado };
        }
        if resultado.is_ok() {
            return conversa;
        }
    }
}

fn peso<T>(resultado: &Result<T, Motivo>) -> u8 {
    match resultado {
        Ok(_) => 7,
        Err(Motivo::OutroModelo) => 6,
        Err(Motivo::ForaDaFaixa | Motivo::SemCarga) => 5,
        Err(Motivo::ControleDesligado) => 4,
        Err(Motivo::NaoAbriu | Motivo::NaoEscreveu) => 3,
        Err(Motivo::Curto) => 2,
        Err(Motivo::OutroFormato) => 1,
        Err(_) => 0,
    }
}

pub fn consultar(alvo: &Alvo, vale: &dyn Fn() -> bool) -> Relato {
    let Some(modelo) = alvo.quem.modelo_que_responde() else {
        return Relato {
            quem: alvo.quem,
            modelo: "nenhum",
            canais: 0,
            conversa: Conversa::sem_pedido(Motivo::SemCanal),
        };
    };
    let achadas = canal::enumerar(alvo.quem, modelo.pagina).unwrap_or_default();
    let (canais, conversa) = match escolher(achadas, modelo, alvo) {
        Ok(escolhidas) => {
            let abrir = |i: &Interface| CanalDoFabricante::abrir(&i.caminho);
            (escolhidas.len(), percorrer(&escolhidas, modelo, alvo.quem.pid, vale, abrir))
        }
        Err((quantas, motivo)) => (quantas, Conversa::sem_pedido(motivo)),
    };
    Relato { quem: alvo.quem, modelo: modelo.nome, canais, conversa }
}

fn escolher(
    achadas: Vec<Interface>,
    modelo: &Modelo,
    alvo: &Alvo,
) -> Result<Vec<Interface>, (usize, Motivo)> {
    let do_uso: Vec<(String, Interface)> = achadas
        .into_iter()
        .filter(|i| modelo.uso.is_none() || i.uso == modelo.uso)
        .map(|i| (container_que_identifica(&i.container), i))
        .collect();
    let quantas = do_uso.len();

    let tem_o_mesmo =
        !alvo.container.is_empty() && do_uso.iter().any(|(c, _)| *c == alvo.container);
    let mut escolhidas: Vec<Interface> = if tem_o_mesmo {
        do_uso.into_iter().filter(|(c, _)| *c == alvo.container).map(|(_, i)| i).collect()
    } else {
        let sem_dono_certo = |container: &String| alvo.container.is_empty() || container.is_empty();
        let candidatas: Vec<Interface> =
            do_uso.into_iter().filter(|(c, _)| sem_dono_certo(c)).map(|(_, i)| i).collect();
        match candidatas.len() {
            0 => return Err((quantas, Motivo::SemCanal)),
            1 if alvo.unico && quantas == 1 => candidatas,
            _ => return Err((quantas, Motivo::CanalAmbiguo)),
        }
    };
    escolhidas.sort_by_key(|i| modelo.preferido.is_some() && i.uso != modelo.preferido);
    Ok(escolhidas)
}

fn percorrer<C: Canal>(
    interfaces: &[Interface],
    modelo: &Modelo,
    pid: u16,
    vale: &dyn Fn() -> bool,
    abrir: impl Fn(&Interface) -> Option<C>,
) -> Conversa {
    let mut melhor = Conversa::sem_pedido(Motivo::SemCanal);
    let mut recusou_o_principal = None;

    for (i, interface) in interfaces.iter().enumerate() {
        if !vale() {
            return Conversa::sem_pedido(Motivo::Cancelada);
        }
        let conversa = match abrir(interface) {
            Some(mut canal) => (modelo.conversar)(&mut Sessao { canal: &mut canal, vale }, pid),
            None => Conversa::sem_pedido(Motivo::NaoAbriu),
        };
        match conversa.exame.resultado {
            Ok(_) | Err(Motivo::Cancelada) => return conversa,
            Err(Motivo::NaoAbriu | Motivo::NaoEscreveu) if i == 0 => {
                recusou_o_principal = Some(conversa);
            }
            Err(_) => {}
        }
        if i == 0 || peso(&conversa.exame.resultado) > peso(&melhor.exame.resultado) {
            melhor = conversa;
        }
    }

    match recusou_o_principal {
        Some(recusa) if melhor.exame.resultado == Err(Motivo::ControleDesligado) => recusa,
        _ => melhor,
    }
}

#[cfg(test)]
mod testes {
    use std::collections::VecDeque;

    use super::super::Energia;
    use super::pedidos::{GAMESIR_ESTADO, GAMESIR_NOVA, TODOS};
    use super::*;

    #[derive(Clone)]
    pub enum Resposta {
        Chega(Vec<u8>),
        Demora(Duration),
        Falha,
    }

    #[derive(Clone, Default)]
    pub struct CanalDeMentira {
        pub respostas: VecDeque<Resposta>,
        pub sempre: Option<Vec<u8>>,
        pub ao_pedir: Option<(Pedido, Vec<u8>)>,
        pub recusa: bool,
        pub nome: String,
        pub escritos: Vec<Pedido>,
        pub relogio: Duration,
    }

    impl CanalDeMentira {
        pub fn que_responde(bytes: Vec<u8>) -> Self {
            CanalDeMentira { sempre: Some(bytes), ..Default::default() }
        }
    }

    impl Canal for CanalDeMentira {
        fn agora(&self) -> Duration {
            self.relogio
        }

        fn escrever(&mut self, pedido: Pedido) -> Result<(), Motivo> {
            if self.recusa {
                return Err(Motivo::NaoEscreveu);
            }
            self.escritos.push(pedido);
            Ok(())
        }

        fn proximo(&mut self, prazo: Duration) -> Espera {
            let pelo_pedido = self
                .ao_pedir
                .as_ref()
                .filter(|(pedido, _)| self.escritos.last() == Some(pedido))
                .map(|(_, bytes)| bytes.clone());
            let chega = |bytes, relogio: &mut Duration| {
                *relogio += Duration::from_millis(1);
                Espera::Chegou(bytes)
            };
            match self.respostas.pop_front() {
                Some(Resposta::Chega(bytes)) => chega(bytes, &mut self.relogio),
                Some(Resposta::Demora(quanto)) if quanto > prazo => {
                    self.relogio += prazo;
                    self.respostas.push_front(Resposta::Demora(quanto - prazo));
                    Espera::Nada
                }
                Some(Resposta::Demora(quanto)) => {
                    self.relogio += quanto;
                    Espera::Nada
                }
                Some(Resposta::Falha) => Espera::Falhou,
                None => match pelo_pedido.or_else(|| self.sempre.clone()) {
                    Some(bytes) => chega(bytes, &mut self.relogio),
                    None => {
                        self.relogio += prazo;
                        Espera::Nada
                    }
                },
            }
        }

        fn nome_do_aparelho(&self) -> String {
            self.nome.clone()
        }
    }

    fn modelo(vid: u16, pid: u16) -> Option<&'static str> {
        Identidade { vid, pid }.modelo_que_responde().map(|m| m.nome)
    }

    #[test]
    fn so_e_perguntado_quem_esta_na_tabela() {
        for pid in [0x2401, 0x2501, 0x2502] {
            assert_eq!(modelo(0x37d7, pid), Some("Flydigi"));
        }
        assert_eq!(modelo(0x3537, 0x1098), Some("GameSir Nova 2"));
        assert_eq!(modelo(0x3537, 0x100f), Some("GameSir Nova 2"));
        assert_eq!(modelo(0x3537, 0x103e), Some("GameSir Super Nova"));
        for pid in [0x101d, 0x102a, 0x1053, 0x100b, 0x0575] {
            assert_eq!(modelo(0x3537, pid), Some("GameSir Cyclone 2"));
        }
        for pid in [0x10b8, 0x10c6, 0x1032, 0x0913, 0x6701] {
            assert_eq!(modelo(0x3537, pid), Some("GameSir G7 Pro"));
        }
        assert_eq!(modelo(0x2dc8, 0x310b), Some("8BitDo Ultimate 2 em modo X"));

        let de_fora = [
            (0x3537, 0x1040),
            (0x2dc8, 0x310a),
            (0x2dc8, 0x301b),
            (0x2dc8, 0x3106),
            (0x37d7, 0x6001),
            (0x045e, 0x028e),
            (0x045e, 0x0b13),
            (0x0955, 0x7214),
            (0x28de, 0x1142),
        ];
        for (vid, pid) in de_fora {
            assert_eq!(modelo(vid, pid), None, "{vid:04x}:{pid:04x}");
        }
    }

    #[test]
    fn quem_e_escutado_nao_e_perguntado_e_nenhum_modelo_aparece_duas_vezes() {
        let mut vistos = Vec::new();
        for modelo in MODELOS {
            for pid in modelo.pids {
                let quem = Identidade { vid: modelo.vid, pid: *pid };
                assert!(quem.leitor().is_none(), "{quem:?} ja e escutado");
                assert!(!vistos.contains(&quem), "{quem:?} repetido");
                vistos.push(quem);
            }
        }
    }

    #[test]
    fn todo_pedido_enviado_por_uma_familia_esta_na_lista_fechada() {
        for modelo in MODELOS {
            for pid in modelo.pids {
                let mut canal = CanalDeMentira { nome: "Cyclone".into(), ..Default::default() };
                let conversa =
                    (modelo.conversar)(&mut Sessao { canal: &mut canal, vale: &|| true }, *pid);
                assert!(!canal.escritos.is_empty(), "{}", modelo.nome);
                assert!(canal.escritos.iter().all(|p| TODOS.contains(p)));
                assert_eq!(conversa.exame.resultado, Err(Motivo::SemRelatorio));
                assert!(canal.relogio <= Duration::from_secs(3), "{}", modelo.nome);
            }
        }
    }

    fn troca() -> Troca {
        Troca {
            pedidos: &[GAMESIR_NOVA, GAMESIR_ESTADO],
            prazo: Duration::from_millis(1_500),
            repete_a_cada: Duration::from_millis(500),
        }
    }

    fn so_o_sete(bytes: &[u8]) -> Result<Carga, Motivo> {
        match bytes[0] {
            7 => Ok(Carga::exata(50, Energia::NaBateria)),
            8 => Err(Motivo::ControleDesligado),
            _ => Err(Motivo::OutroFormato),
        }
    }

    fn trocar_com(canal: &mut CanalDeMentira) -> Conversa {
        trocar(&mut Sessao { canal, vale: &|| true }, troca(), so_o_sete)
    }

    #[test]
    fn quem_nao_responde_ouve_o_pedido_de_novo_ate_o_prazo_e_mais_nada() {
        let mut calado = CanalDeMentira::default();
        let conversa = trocar_com(&mut calado);
        assert_eq!(conversa.exame.resultado, Err(Motivo::SemRelatorio));
        assert_eq!(calado.escritos, [GAMESIR_NOVA, GAMESIR_ESTADO, GAMESIR_NOVA]);
        assert_eq!(calado.relogio, Duration::from_millis(1_500));
    }

    #[test]
    fn uma_enxurrada_de_botoes_nao_estica_o_prazo_nem_esconde_a_resposta() {
        let mut botoes = CanalDeMentira::que_responde(vec![1; 20]);
        let conversa = trocar_com(&mut botoes);
        assert_eq!(conversa.exame.resultado, Err(Motivo::OutroFormato));
        assert_eq!(botoes.relogio, Duration::from_millis(1_500));

        let mut respostas: VecDeque<Resposta> =
            (0..300).map(|_| Resposta::Chega(vec![1; 20])).collect();
        respostas.push_back(Resposta::Demora(Duration::from_millis(900)));
        respostas.push_back(Resposta::Chega(vec![7, 9]));
        let mut canal = CanalDeMentira { respostas, ..Default::default() };
        let conversa = trocar_com(&mut canal);
        assert_eq!(conversa.exame.resultado, Ok(Carga::exata(50, Energia::NaBateria)));
        assert_eq!((conversa.exame.tamanho, conversa.exame.id), (Some(2), Some(7)));
    }

    #[test]
    fn o_id_do_relatorio_sem_numero_nao_entrega_o_endereco_do_receptor() {
        let mut canal = CanalDeMentira::que_responde(vec![0, 7, 0xf4, 0x96]);
        let conversa = trocar_com(&mut canal);
        assert!(conversa.exame.resultado.is_ok());
        assert_eq!((conversa.exame.tamanho, conversa.exame.id), (Some(4), None));
    }

    #[test]
    fn canal_que_cai_ou_recusa_encerra_a_conversa_na_hora() {
        let mut caiu = CanalDeMentira { respostas: [Resposta::Falha].into(), ..Default::default() };
        assert_eq!(trocar_com(&mut caiu).exame.resultado, Err(Motivo::SemRelatorio));
        assert_eq!(caiu.relogio, Duration::ZERO);

        let mut ocupado = CanalDeMentira { recusa: true, ..Default::default() };
        let conversa = trocar_com(&mut ocupado);
        assert_eq!(conversa.exame.resultado, Err(Motivo::NaoEscreveu));
        assert_eq!(conversa.pedido, Some(GAMESIR_NOVA));
        assert_eq!(ocupado.relogio, Duration::ZERO);
    }

    #[test]
    fn consulta_cancelada_nao_escreve_mais_nada() {
        let mut canal = CanalDeMentira::default();
        let conversa =
            trocar(&mut Sessao { canal: &mut canal, vale: &|| false }, troca(), so_o_sete);
        assert_eq!(conversa.exame.resultado, Err(Motivo::Cancelada));
        assert!(canal.escritos.is_empty());
    }

    const DESTE: &str = "11111111-1111-1111-1111-111111111111";
    const DO_OUTRO: &str = "22222222-2222-2222-2222-222222222222";
    const DO_PC: &str = "00000000-0000-0000-FFFF-FFFFFFFFFFFF";

    fn interface(caminho: &str, container: &str, uso: u16) -> Interface {
        Interface { caminho: caminho.into(), container: container.into(), uso: Some(uso) }
    }

    fn caminhos(
        achadas: &[Interface],
        modelo: &Modelo,
        container: &str,
        unico: bool,
    ) -> Result<Vec<String>, Motivo> {
        let quem = Identidade { vid: modelo.vid, pid: modelo.pids[0] };
        escolher(achadas.to_vec(), modelo, &Alvo::novo(quem, container, unico))
            .map(|lista| lista.into_iter().map(|i| i.caminho).collect())
            .map_err(|(_, motivo)| motivo)
    }

    #[test]
    fn dois_receptores_iguais_nao_trocam_de_carga() {
        let achadas = [interface("a", DESTE, 1), interface("b", DO_OUTRO, 1)];
        let nova = &gamesir::NOVA_2;
        assert_eq!(caminhos(&achadas, nova, DESTE, false), Ok(vec!["a".into()]));
        let com_chaves = format!("{{{}}}", DO_OUTRO.to_lowercase());
        assert_eq!(caminhos(&achadas, nova, &com_chaves, false), Ok(vec!["b".into()]));
        assert_eq!(caminhos(&achadas, nova, "", false), Err(Motivo::CanalAmbiguo));
        assert_eq!(caminhos(&achadas[1..], nova, DESTE, true), Err(Motivo::SemCanal));
    }

    #[test]
    fn sem_container_so_vale_o_unico_candidato() {
        let nova = &gamesir::NOVA_2;
        for sem_dono in ["", DO_PC, "{00000000-0000-0000-0000-000000000000}"] {
            let um = [interface("a", sem_dono, 1)];
            assert_eq!(caminhos(&um, nova, sem_dono, true), Ok(vec!["a".into()]));
            assert_eq!(caminhos(&um, nova, DESTE, true), Ok(vec!["a".into()]));
            assert_eq!(
                caminhos(&um, nova, sem_dono, false),
                Err(Motivo::CanalAmbiguo),
                "ha outro controle igual ligado"
            );
            let dois = [interface("a", sem_dono, 1), interface("b", sem_dono, 1)];
            assert_eq!(caminhos(&dois, nova, sem_dono, true), Err(Motivo::CanalAmbiguo));
            let com_o_do_outro = [interface("a", sem_dono, 1), interface("b", DO_OUTRO, 1)];
            assert_eq!(caminhos(&com_o_do_outro, nova, DESTE, true), Err(Motivo::CanalAmbiguo));
        }
        assert_eq!(caminhos(&[], nova, DESTE, true), Err(Motivo::SemCanal));
    }

    #[test]
    fn a_colecao_certa_vem_antes_e_a_errada_nem_entra() {
        let achadas = [interface("vazia", DESTE, 0x01), interface("viva", DESTE, 0x40)];
        let cyclone = caminhos(&achadas, &gamesir::CYCLONE_2, DESTE, true);
        assert_eq!(cyclone, Ok(vec!["viva".into(), "vazia".into()]));
        let flydigi = caminhos(&achadas, &flydigi::FLYDIGI, DESTE, true);
        assert_eq!(flydigi, Ok(vec!["vazia".into()]));
        assert_eq!(caminhos(&achadas[1..], &flydigi::FLYDIGI, DESTE, true), Err(Motivo::SemCanal));
    }

    fn estado(alavancas: u8, carga: u8) -> Vec<u8> {
        let mut r = vec![0; 64];
        r[0] = 0x12;
        r[1..5].fill(alavancas);
        r[36] = carga;
        r
    }

    fn percorrer_com(canais: [Option<CanalDeMentira>; 2]) -> Result<Carga, Motivo> {
        percorrer_no(&gamesir::CYCLONE_2, 0x102a, canais)
    }

    fn percorrer_no(
        modelo: &Modelo,
        pid: u16,
        canais: [Option<CanalDeMentira>; 2],
    ) -> Result<Carga, Motivo> {
        let interfaces = [interface("0", DESTE, 0x40), interface("1", DESTE, 0x01)];
        let abrir = |i: &Interface| canais[usize::from(i.caminho == "1")].clone();
        percorrer(&interfaces, modelo, pid, &|| true, abrir).exame.resultado
    }

    #[test]
    fn cada_canal_do_cyclone_e_tentado_e_o_que_recusa_e_pulado() {
        let vivo = || Some(CanalDeMentira::que_responde(estado(0x80, 57)));
        let vazio = || Some(CanalDeMentira::que_responde(estado(0, 0)));
        let ocupado = || Some(CanalDeMentira { recusa: true, ..Default::default() });
        let lida = Ok(Carga::exata(57, Energia::NaBateria));
        assert_eq!(percorrer_com([vivo(), vazio()]), lida);
        assert_eq!(percorrer_com([vazio(), vivo()]), lida);
        assert_eq!(percorrer_com([ocupado(), vivo()]), lida);
        assert_eq!(percorrer_com([None, vivo()]), lida);
        assert_eq!(percorrer_com([vazio(), vazio()]), Err(Motivo::ControleDesligado));
        assert_eq!(percorrer_com([vazio(), ocupado()]), Err(Motivo::ControleDesligado));
    }

    #[test]
    fn canal_ocupado_nao_deixa_dizer_que_o_controle_esta_desligado() {
        let vazio = || Some(CanalDeMentira::que_responde(estado(0, 0)));
        let ocupado = Some(CanalDeMentira { recusa: true, ..Default::default() });
        assert_eq!(percorrer_com([ocupado, vazio()]), Err(Motivo::NaoEscreveu));
        assert_eq!(percorrer_com([None, vazio()]), Err(Motivo::NaoAbriu));
        assert_eq!(percorrer_com([None, None]), Err(Motivo::NaoAbriu));
    }

    #[test]
    fn o_canal_vazio_de_um_controle_no_cabo_nao_o_desliga() {
        let vazio = || Some(CanalDeMentira::que_responde(estado(0, 0)));
        let calado = || Some(CanalDeMentira::default());
        let ocupado = || Some(CanalDeMentira { recusa: true, ..Default::default() });
        for pid in [0x101d, 0x1053] {
            let no_cabo = |canais| percorrer_no(&gamesir::CYCLONE_2, pid, canais);
            assert_eq!(no_cabo([calado(), vazio()]), Err(Motivo::OutroFormato));
            assert_eq!(no_cabo([vazio(), ocupado()]), Err(Motivo::NaoEscreveu));
            assert_eq!(no_cabo([ocupado(), vazio()]), Err(Motivo::NaoEscreveu));
        }
        assert_eq!(percorrer_com([calado(), vazio()]), Err(Motivo::ControleDesligado));
    }
}
