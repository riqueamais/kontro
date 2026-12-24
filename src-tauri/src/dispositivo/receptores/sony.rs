use super::{Carga, Energia, Leitor, Motivo, Relatorio};

const SONY: u16 = 0x054c;

pub static DUALSHOCK_4: Leitor = Leitor {
    nome: "DualShock 4",
    vid: SONY,
    pids: &[0x05c4, 0x05c5, 0x09cc, 0x0ba0],
    interpretar: do_dualshock_4,
};

pub static DUALSENSE: Leitor =
    Leitor { nome: "DualSense", vid: SONY, pids: &[0x0ce6, 0x0df2], interpretar: do_dualsense };

pub static NACON: Leitor = Leitor {
    nome: "DualSense de terceiros",
    vid: 0x3285,
    pids: &[0x0d18],
    interpretar: do_receptor_de_terceiros,
};

pub static RAZER: Leitor = Leitor {
    nome: "DualSense de terceiros",
    vid: 0x1532,
    pids: &[0x100c, 0x1026],
    interpretar: do_receptor_de_terceiros,
};

const ID_USB: u8 = 0x01;
const TAMANHO_USB: usize = 64;
const TAMANHO_BLUETOOTH: usize = 78;

const DS4_CARGA: usize = 29;
const DS4_ACELERACAO: usize = 18;
const DS4_ESTADO_DO_RECEPTOR: usize = 31;
const DS4_SEM_CONTROLE: u8 = 0x04;

const DS5_ID_BLUETOOTH: u8 = 0x31;
const DS5_CARGA: usize = 52;
const DS5_ACELERACAO: usize = 21;

const TERCEIROS_CARGA: usize = 1 + 29;
const TERCEIROS_SEQUENCIA: (usize, usize) = (1 + 11, 1 + 15);
const TERCEIROS_TAMANHO: usize = 1 + 48;
const TERCEIROS_SEM_NIVEL: u8 = 0x0c;

fn do_dualshock_4(r: &Relatorio) -> Result<Carga, Motivo> {
    let inicio = match r.byte(0)? {
        ID_USB if !r.por_bluetooth => {
            if r.bytes.len() < TAMANHO_USB {
                return Err(Motivo::Curto);
            }
            if r.byte(DS4_ESTADO_DO_RECEPTOR)? & DS4_SEM_CONTROLE != 0 {
                return Err(Motivo::ControleDesligado);
            }
            1
        }
        0x11..=0x19 if r.por_bluetooth => {
            if r.byte(1)? & 0x80 == 0 {
                return Err(Motivo::OutroFormato);
            }
            conferir_crc(r.trecho(0, TAMANHO_BLUETOOTH)?)?;
            3
        }
        _ => return Err(Motivo::OutroFormato),
    };
    r.exigir_preenchido(inicio + DS4_ACELERACAO, inicio + DS4_ACELERACAO + 6)?;

    let bruto = r.byte(inicio + DS4_CARGA)?;
    let nivel = bruto & 0x0f;
    match (bruto & 0x10 != 0, nivel) {
        (false, _) => Ok(Carga::exata(em_degraus(nivel), Energia::NaBateria)),
        (true, 0..=10) => Ok(Carga::exata(em_degraus(nivel), Energia::Carregando)),
        (true, 11) => Ok(Carga::exata(100, Energia::NoCabo)),
        _ => Err(Motivo::SemCarga),
    }
}

fn do_dualsense(r: &Relatorio) -> Result<Carga, Motivo> {
    let inicio = match r.byte(0)? {
        ID_USB if !r.por_bluetooth => {
            if r.bytes.len() < TAMANHO_USB {
                return Err(Motivo::Curto);
            }
            1
        }
        DS5_ID_BLUETOOTH if r.por_bluetooth => {
            conferir_crc(r.bytes)?;
            2
        }
        _ => return Err(Motivo::OutroFormato),
    };
    r.exigir_preenchido(inicio + DS5_ACELERACAO, inicio + DS5_ACELERACAO + 6)?;
    estado_do_dualsense(r.byte(inicio + DS5_CARGA)?)
}

fn do_receptor_de_terceiros(r: &Relatorio) -> Result<Carga, Motivo> {
    if r.byte(0)? != ID_USB || r.por_bluetooth {
        return Err(Motivo::OutroFormato);
    }
    if r.bytes.len() < TERCEIROS_TAMANHO {
        return Err(Motivo::Curto);
    }
    r.exigir_movimento(TERCEIROS_SEQUENCIA.0, TERCEIROS_SEQUENCIA.1)?;
    let bruto = r.byte(TERCEIROS_CARGA)?;
    if bruto == 0 || bruto & 0x0f == TERCEIROS_SEM_NIVEL {
        return Err(Motivo::SemCarga);
    }
    estado_do_dualsense(bruto)
}

fn estado_do_dualsense(bruto: u8) -> Result<Carga, Motivo> {
    let nivel = em_degraus(bruto & 0x0f);
    match bruto >> 4 {
        0 => Ok(Carga::exata(nivel, Energia::NaBateria)),
        1 => Ok(Carga::exata(nivel, Energia::Carregando)),
        2 => Ok(Carga::exata(100, Energia::NoCabo)),
        _ => Err(Motivo::SemCarga),
    }
}

fn em_degraus(nivel: u8) -> i32 {
    (i32::from(nivel) * 10 + 5).min(100)
}

fn conferir_crc(bytes: &[u8]) -> Result<(), Motivo> {
    const CABECALHO: u8 = 0xa1;
    let Some((corpo, soma)) = bytes.split_last_chunk::<4>() else { return Err(Motivo::Curto) };
    if crc32([CABECALHO].iter().chain(corpo)) != u32::from_le_bytes(*soma) {
        return Err(Motivo::CrcErrado);
    }
    Ok(())
}

fn crc32<'a>(bytes: impl Iterator<Item = &'a u8>) -> u32 {
    let resto = bytes.fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |c, _| {
            if c & 1 != 0 {
                (c >> 1) ^ 0xedb8_8320
            } else {
                c >> 1
            }
        })
    });
    !resto
}

#[cfg(test)]
mod testes {
    use super::super::testes::{ler, ler_depois_de, ler_no_ar};
    use super::*;

    const DS4: u16 = 0x09cc;
    const DS4_NO_RECEPTOR: u16 = 0x0ba0;
    const DS5: u16 = 0x0ce6;

    fn na_bateria(p: i32) -> Result<Carga, Motivo> {
        Ok(Carga::exata(p, Energia::NaBateria))
    }

    fn carregando(p: i32) -> Result<Carga, Motivo> {
        Ok(Carga::exata(p, Energia::Carregando))
    }

    fn cheia_no_cabo() -> Result<Carga, Motivo> {
        Ok(Carga::exata(100, Energia::NoCabo))
    }

    fn com_crc(mut bytes: Vec<u8>) -> Vec<u8> {
        let corpo = bytes.len() - 4;
        let soma = crc32([0xa1].iter().chain(&bytes[..corpo]));
        bytes[corpo..].copy_from_slice(&soma.to_le_bytes());
        bytes
    }

    fn ds4_usb(carga: u8) -> Vec<u8> {
        let mut bytes = vec![0; 64];
        bytes[..5].copy_from_slice(&[0x01, 0x80, 0x80, 0x80, 0x80]);
        bytes[22] = 0x20;
        bytes[30] = carga;
        bytes
    }

    fn ds4_bluetooth(carga: u8) -> Vec<u8> {
        let mut bytes = vec![0; 78];
        bytes[..3].copy_from_slice(&[0x11, 0xc0, 0x00]);
        bytes[24] = 0x20;
        bytes[32] = carga;
        com_crc(bytes)
    }

    fn ds5_usb(carga: u8) -> Vec<u8> {
        let mut bytes = vec![0; 64];
        bytes[0] = 0x01;
        bytes[25] = 0x20;
        bytes[53] = carga;
        bytes
    }

    fn ds5_bluetooth(carga: u8) -> Vec<u8> {
        let mut bytes = vec![0; 78];
        bytes[0] = 0x31;
        bytes[26] = 0x20;
        bytes[54] = carga;
        com_crc(bytes)
    }

    #[test]
    fn a_soma_de_verificacao_e_o_crc32_de_sempre() {
        assert_eq!(crc32(b"123456789".iter()), 0xcbf4_3926);
    }

    #[test]
    fn o_dualshock_4_no_cabo_e_no_receptor() {
        let no = |pid, carga| ler(&DUALSHOCK_4, pid, &ds4_usb(carga));
        assert_eq!(no(DS4, 0x17), carregando(75));
        assert_eq!(no(DS4, 0x1a), carregando(100));
        assert_eq!(no(DS4, 0x1b), cheia_no_cabo());
        assert_eq!(no(DS4, 0x1e), Err(Motivo::SemCarga));
        assert_eq!(no(DS4_NO_RECEPTOR, 0x06), na_bateria(65));
        assert_eq!(no(DS4_NO_RECEPTOR, 0x00), na_bateria(5));
    }

    #[test]
    fn o_receptor_do_dualshock_4_diz_que_o_controle_esta_desligado() {
        let mut bytes = ds4_usb(0x06);
        bytes[31] = 0x04;
        assert_eq!(ler(&DUALSHOCK_4, DS4_NO_RECEPTOR, &bytes), Err(Motivo::ControleDesligado));
    }

    #[test]
    fn relatorio_zerado_nao_vira_cinco_por_cento() {
        let mut zerado = vec![0; 64];
        zerado[0] = 0x01;
        assert_eq!(ler(&DUALSHOCK_4, DS4_NO_RECEPTOR, &zerado), Err(Motivo::SemCarga));
        assert_eq!(ler(&DUALSENSE, DS5, &zerado), Err(Motivo::SemCarga));
    }

    #[test]
    fn o_dualshock_4_por_bluetooth_so_vale_no_relatorio_completo() {
        let mut bytes = ds4_bluetooth(0x08);
        assert_eq!(ler_no_ar(&DUALSHOCK_4, DS4, &bytes), na_bateria(85));
        bytes.resize(547, 0);
        assert_eq!(ler_no_ar(&DUALSHOCK_4, DS4, &bytes), na_bateria(85), "o Windows completa");
        bytes[32] = 0x01;
        assert_eq!(ler_no_ar(&DUALSHOCK_4, DS4, &bytes), Err(Motivo::CrcErrado));

        let mut simples = ds4_usb(0x08);
        simples.resize(547, 0);
        assert_eq!(ler_no_ar(&DUALSHOCK_4, DS4, &simples), Err(Motivo::OutroFormato));
    }

    #[test]
    fn o_dualsense_no_cabo() {
        let no = |carga| ler(&DUALSENSE, DS5, &ds5_usb(carga));
        assert_eq!(no(0x04), na_bateria(45));
        assert_eq!(no(0x14), carregando(45));
        assert_eq!(no(0x0a), na_bateria(100));
        assert_eq!(no(0x2a), cheia_no_cabo());
        assert_eq!(no(0xb4), Err(Motivo::SemCarga));
        assert_eq!(ler(&DUALSENSE, DS5, &ds5_usb(4)[..10]), Err(Motivo::Curto));
    }

    #[test]
    fn o_dualsense_por_bluetooth_so_vale_no_relatorio_completo() {
        let mut bytes = ds5_bluetooth(0x03);
        assert_eq!(ler_no_ar(&DUALSENSE, DS5, &bytes), na_bateria(35));
        bytes[54] = 0x09;
        assert_eq!(ler_no_ar(&DUALSENSE, DS5, &bytes), Err(Motivo::CrcErrado));

        let mut simples = ds5_usb(0x03);
        simples.resize(78, 0);
        assert_eq!(ler_no_ar(&DUALSENSE, DS5, &simples), Err(Motivo::OutroFormato));
    }

    #[test]
    fn o_receptor_de_terceiros_exige_a_sequencia_andando() {
        let relatorio = |sequencia: u8, carga: u8| {
            let mut bytes = vec![0; 64];
            bytes[0] = 0x01;
            bytes[12] = sequencia;
            bytes[30] = carga;
            bytes
        };
        let no = |antes: u8, depois: u8, carga: u8| {
            let antes = relatorio(antes, carga);
            ler_depois_de(&RAZER, 0x100c, Some(&antes), &relatorio(depois, carga))
        };
        assert_eq!(no(1, 2, 0x07), na_bateria(75));
        assert_eq!(no(1, 2, 0x17), carregando(75));
        assert_eq!(no(1, 2, 0x0c), Err(Motivo::SemCarga));
        assert_eq!(no(1, 2, 0x00), Err(Motivo::SemCarga));
        assert_eq!(no(2, 2, 0x07), Err(Motivo::Parado));
        assert_eq!(no(0, 0, 0x07), Err(Motivo::Parado));
        assert_eq!(ler(&NACON, 0x0d18, &relatorio(2, 0x07)), Err(Motivo::Parado));
    }
}
