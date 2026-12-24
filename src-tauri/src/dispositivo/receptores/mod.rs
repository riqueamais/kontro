pub mod consulta;
mod escuta;
pub mod guias;
mod hori;
mod nintendo;
mod oito_bitdo;
mod sony;

use std::time::{Duration, Instant};

use crate::modelo::Leitura;

const PRAZO_DA_ESCUTA: Duration = Duration::from_millis(300);

const TENTATIVAS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Energia {
    NaBateria,
    Carregando,
    NoCabo,
    Indefinida,
}

impl Energia {
    pub fn depois_de(self, antes: Option<Energia>) -> Energia {
        match (self, antes) {
            (Energia::Indefinida, Some(Energia::Carregando | Energia::NoCabo)) => Energia::NoCabo,
            (Energia::Indefinida, Some(antes)) => antes,
            _ => self,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carga {
    pub leitura: Leitura,
    pub energia: Energia,
}

impl Carga {
    fn exata(percentual: i32, energia: Energia) -> Self {
        Carga { leitura: Leitura::exata(percentual), energia }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    NaoAbriu,
    SemRelatorio,
    Curto,
    OutroFormato,
    SemCarga,
    ForaDaFaixa,
    ControleDesligado,
    Parado,
    CrcErrado,
    SemCanal,
    CanalAmbiguo,
    NaoEscreveu,
    OutroModelo,
    Cancelada,
}

impl Motivo {
    pub fn descrever(self) -> &'static str {
        match self {
            Motivo::NaoAbriu => "o Windows nao deixou abrir a interface",
            Motivo::SemRelatorio => "nenhum relatorio chegou no prazo",
            Motivo::Curto => "relatorio curto demais para trazer a carga",
            Motivo::OutroFormato => "relatorio de outro formato, sem a carga",
            Motivo::SemCarga => "o controle nao preencheu a carga",
            Motivo::ForaDaFaixa => "valor acima de 100, descartado",
            Motivo::ControleDesligado => "o receptor diz que o controle esta desligado",
            Motivo::Parado => "relatorios parados: controle desligado ou dormindo",
            Motivo::CrcErrado => "a soma de verificacao nao confere",
            Motivo::SemCanal => "o canal do fabricante nao apareceu",
            Motivo::CanalAmbiguo => "mais de um canal possivel, sem como saber de qual controle e",
            Motivo::NaoEscreveu => "o canal recusou o pedido; outro programa pode estar usando",
            Motivo::OutroModelo => "o receptor diz que o controle e de outro modelo",
            Motivo::Cancelada => "consulta cancelada",
        }
    }
}

pub struct Relatorio<'a> {
    bytes: &'a [u8],
    anterior: Option<&'a [u8]>,
    por_bluetooth: bool,
    pid: u16,
}

impl Relatorio<'_> {
    fn byte(&self, posicao: usize) -> Result<u8, Motivo> {
        self.bytes.get(posicao).copied().ok_or(Motivo::Curto)
    }

    fn trecho(&self, inicio: usize, fim: usize) -> Result<&[u8], Motivo> {
        self.bytes.get(inicio..fim).ok_or(Motivo::Curto)
    }

    fn exigir_preenchido(&self, inicio: usize, fim: usize) -> Result<(), Motivo> {
        if self.trecho(inicio, fim)?.iter().all(|b| *b == 0) {
            return Err(Motivo::SemCarga);
        }
        Ok(())
    }

    fn exigir_movimento(&self, inicio: usize, fim: usize) -> Result<(), Motivo> {
        let agora = self.trecho(inicio, fim)?;
        let antes = self.anterior.and_then(|a| a.get(inicio..fim)).ok_or(Motivo::Parado)?;
        if agora == antes || antes.iter().all(|b| *b == 0) {
            return Err(Motivo::Parado);
        }
        Ok(())
    }
}

pub struct Leitor {
    pub nome: &'static str,
    vid: u16,
    pids: &'static [u16],
    interpretar: fn(&Relatorio) -> Result<Carga, Motivo>,
}

const LEITORES: [&Leitor; 7] = [
    &oito_bitdo::LEITOR,
    &sony::DUALSHOCK_4,
    &sony::DUALSENSE,
    &sony::NACON,
    &sony::RAZER,
    &nintendo::SWITCH_PRO,
    &hori::STEAM,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identidade {
    pub vid: u16,
    pub pid: u16,
}

impl Identidade {
    pub fn de(id: &str) -> Option<Self> {
        let id = id.to_ascii_lowercase();
        Some(Identidade { vid: numero_depois(&id, "vid")?, pid: numero_depois(&id, "pid")? })
    }

    pub fn leitor(self) -> Option<&'static Leitor> {
        LEITORES.iter().find(|l| l.vid == self.vid && l.pids.contains(&self.pid)).copied()
    }
}

fn numero_depois(id: &str, marca: &str) -> Option<u16> {
    let resto = id
        .match_indices(marca)
        .find_map(|(onde, _)| id[onde + marca.len()..].strip_prefix(['_', '&']))?;
    let fim = resto.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(resto.len());
    let inicio = fim.checked_sub(4)?;
    u16::from_str_radix(&resto[inicio..fim], 16).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exame<T = Carga> {
    pub tamanho: Option<usize>,
    pub id: Option<u8>,
    pub resultado: Result<T, Motivo>,
}

pub fn escutar(leitor: &Leitor, pid: u16, id_hid: &str, por_bluetooth: bool) -> Exame {
    let limite = Instant::now() + PRAZO_DA_ESCUTA;
    let Some(mut escuta) = escuta::Escuta::abrir(id_hid) else {
        return Exame { tamanho: None, id: None, resultado: Err(Motivo::NaoAbriu) };
    };
    examinar(leitor, pid, por_bluetooth, || {
        escuta.proximo(limite.saturating_duration_since(Instant::now()))
    })
}

fn examinar(
    leitor: &Leitor,
    pid: u16,
    por_bluetooth: bool,
    mut proximo: impl FnMut() -> Option<Vec<u8>>,
) -> Exame {
    let mut exame = Exame { tamanho: None, id: None, resultado: Err(Motivo::SemRelatorio) };
    let mut anterior: Option<Vec<u8>> = None;
    let mut recusados = 0;

    while recusados < TENTATIVAS {
        let Some(bytes) = proximo() else { break };
        let relatorio =
            Relatorio { bytes: &bytes, anterior: anterior.as_deref(), por_bluetooth, pid };
        exame = Exame {
            tamanho: Some(bytes.len()),
            id: bytes.first().copied(),
            resultado: (leitor.interpretar)(&relatorio),
        };
        match exame.resultado {
            Ok(_) | Err(Motivo::Curto) => break,
            Err(Motivo::Parado) => {}
            Err(_) => recusados += 1,
        }
        anterior = Some(bytes);
    }
    exame
}

#[cfg(test)]
mod testes {
    use super::*;

    pub(super) fn ler(leitor: &Leitor, pid: u16, bytes: &[u8]) -> Result<Carga, Motivo> {
        ler_depois_de(leitor, pid, None, bytes)
    }

    pub(super) fn ler_depois_de(
        leitor: &Leitor,
        pid: u16,
        anterior: Option<&[u8]>,
        bytes: &[u8],
    ) -> Result<Carga, Motivo> {
        (leitor.interpretar)(&Relatorio { bytes, anterior, por_bluetooth: false, pid })
    }

    pub(super) fn ler_no_ar(leitor: &Leitor, pid: u16, bytes: &[u8]) -> Result<Carga, Motivo> {
        (leitor.interpretar)(&Relatorio { bytes, anterior: None, por_bluetooth: true, pid })
    }

    fn leitor(vid: u16, pid: u16) -> Option<&'static str> {
        Identidade { vid, pid }.leitor().map(|l| l.nome)
    }

    #[test]
    fn a_identidade_sai_de_qualquer_formato_de_id() {
        let casos = [
            (r"\\?\HID#VID_054C&PID_0CE6&MI_03#8&1f&0&0000#{4d1e55b2}", 0x054c, 0x0ce6),
            (
                r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0ce6#8&2b&0&0000#",
                0x054c,
                0x0ce6,
            ),
            (
                r"\\?\HID#{00001812-0000}&Dev&VID_045e&PID_0b13&REV_0517&408e2c82242f",
                0x045e,
                0x0b13,
            ),
            (r"BTHLEDEVICE\{0000180F}_DEV_VID&02045E_PID&0B13_REV&0517_408E2C", 0x045e, 0x0b13),
            (r"USB\VID_045E&PID_028E\3039", 0x045e, 0x028e),
        ];
        for (id, vid, pid) in casos {
            assert_eq!(Identidade::de(id), Some(Identidade { vid, pid }), "{id}");
        }
        for sem in ["", "xinput:0", "VID_12&PID_34", "vid", r"USB\VID_045E"] {
            assert_eq!(Identidade::de(sem), None, "{sem}");
        }
    }

    #[test]
    fn so_tem_leitor_quem_esta_na_tabela() {
        assert_eq!(leitor(0x2dc8, 0x6012), Some("8BitDo"));
        assert_eq!(leitor(0x054c, 0x0ba0), Some("DualShock 4"));
        assert_eq!(leitor(0x054c, 0x0df2), Some("DualSense"));
        assert_eq!(leitor(0x3285, 0x0d18), Some("DualSense de terceiros"));
        assert_eq!(leitor(0x1532, 0x100c), Some("DualSense de terceiros"));
        assert_eq!(leitor(0x057e, 0x2009), Some("Switch Pro"));
        assert_eq!(leitor(0x0f0d, 0x01ab), Some("HORI Steam"));
        for (vid, pid) in [(0x2dc8, 0x301b), (0x2dc8, 0x301c), (0x2dc8, 0x301d)] {
            assert_eq!(leitor(vid, pid), None, "o Ultimate 2C nao informa a carga");
        }
        assert_eq!(leitor(0x37d7, 0x2401), None, "o Flydigi e perguntado, nao escutado");
        assert_eq!(leitor(0x054c, 0x6012), None, "o id de um fabricante nao vale para outro");
    }

    fn sim(_: &Relatorio) -> Result<Carga, Motivo> {
        Ok(Carga::exata(50, Energia::NaBateria))
    }

    fn com_movimento(r: &Relatorio) -> Result<Carga, Motivo> {
        r.exigir_movimento(0, 1)?;
        sim(r)
    }

    fn outro(_: &Relatorio) -> Result<Carga, Motivo> {
        Err(Motivo::OutroFormato)
    }

    fn de_teste(interpretar: fn(&Relatorio) -> Result<Carga, Motivo>) -> Leitor {
        Leitor { nome: "teste", vid: 1, pids: &[1], interpretar }
    }

    #[test]
    fn a_escuta_para_no_primeiro_relatorio_que_serve() {
        let mut lidos = 0;
        let exame = examinar(&de_teste(sim), 1, false, || {
            lidos += 1;
            Some(vec![7; 34])
        });
        assert_eq!((lidos, exame.tamanho, exame.id), (1, Some(34), Some(7)));
        assert!(exame.resultado.is_ok());
    }

    #[test]
    fn a_escuta_desiste_de_quem_nao_traz_a_carga() {
        let mut lidos = 0;
        let exame = examinar(&de_teste(outro), 1, false, || {
            lidos += 1;
            Some(vec![1])
        });
        assert_eq!((lidos, exame.resultado), (TENTATIVAS, Err(Motivo::OutroFormato)));
        let calado = examinar(&de_teste(sim), 1, false, || None);
        assert_eq!(calado.resultado, Err(Motivo::SemRelatorio));
    }

    #[test]
    fn relatorio_que_se_repete_ate_o_prazo_nao_e_leitura() {
        let mut restam = 200;
        let parado = examinar(&de_teste(com_movimento), 1, false, || {
            restam -= 1;
            (restam > 0).then(|| vec![5])
        });
        assert_eq!(parado.resultado, Err(Motivo::Parado));

        let mut vez = 0;
        let vivo = examinar(&de_teste(com_movimento), 1, false, || {
            vez += 1;
            Some(vec![if vez < 20 { 5 } else { 6 }])
        });
        assert!(vivo.resultado.is_ok());
    }

    #[test]
    fn carga_cheia_sem_dizer_a_energia_mantem_a_ultima_resposta() {
        use Energia::*;
        assert_eq!(Indefinida.depois_de(Some(Carregando)), NoCabo);
        assert_eq!(Indefinida.depois_de(Some(NoCabo)), NoCabo);
        assert_eq!(Indefinida.depois_de(Some(NaBateria)), NaBateria);
        assert_eq!(Indefinida.depois_de(None), Indefinida);
        assert_eq!(NaBateria.depois_de(Some(Carregando)), NaBateria);
    }
}
