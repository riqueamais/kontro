use super::{Carga, Energia, Leitor, Motivo, Relatorio};

const SEM_FIO: u16 = 0x0196;

pub static STEAM: Leitor =
    Leitor { nome: "HORI Steam", vid: 0x0f0d, pids: &[0x01ab, SEM_FIO], interpretar };

const ID_USB: u8 = 0x07;
const ID_BLUETOOTH: u8 = 0x00;
const ACELERACAO: (usize, usize) = (18, 24);
const CARGA: usize = 24;

fn interpretar(r: &Relatorio) -> Result<Carga, Motivo> {
    let sem_fio = r.pid == SEM_FIO;
    let esperado = if sem_fio { ID_BLUETOOTH } else { ID_USB };
    if r.byte(0)? != esperado {
        return Err(Motivo::OutroFormato);
    }
    let bruto = r.byte(CARGA)?;
    r.exigir_preenchido(ACELERACAO.0, ACELERACAO.1)?;

    let percentual = i32::from(bruto & 0x0f) * 10;
    if percentual > 100 {
        return Err(Motivo::ForaDaFaixa);
    }
    let energia = match (bruto & 0x10 != 0, sem_fio) {
        (true, _) => Energia::Carregando,
        (false, true) => Energia::NaBateria,
        (false, false) => Energia::NoCabo,
    };
    Ok(Carga::exata(percentual, energia))
}

#[cfg(test)]
mod testes {
    use super::super::testes::{ler, ler_no_ar};
    use super::*;

    const NO_CABO: u16 = 0x01ab;

    fn relatorio(id: u8, carga: u8) -> Vec<u8> {
        let mut bytes = vec![0; 64];
        bytes[..5].copy_from_slice(&[id, 0x80, 0x80, 0x80, 0x80]);
        bytes[21] = 0x10;
        bytes[24] = carga;
        bytes
    }

    #[test]
    fn o_hori_no_cabo_e_sem_fio() {
        let usb = |carga| ler(&STEAM, NO_CABO, &relatorio(0x07, carga));
        assert_eq!(usb(0x16), Ok(Carga::exata(60, Energia::Carregando)));
        assert_eq!(usb(0x0a), Ok(Carga::exata(100, Energia::NoCabo)));
        assert_eq!(usb(0x0b), Err(Motivo::ForaDaFaixa));
        let sem_fio = ler_no_ar(&STEAM, SEM_FIO, &relatorio(0x00, 0x03));
        assert_eq!(sem_fio, Ok(Carga::exata(30, Energia::NaBateria)));
    }

    #[test]
    fn relatorio_de_outro_tipo_ou_zerado_e_descartado() {
        assert_eq!(ler(&STEAM, NO_CABO, &relatorio(0x05, 0x16)), Err(Motivo::OutroFormato));
        assert_eq!(ler_no_ar(&STEAM, SEM_FIO, &[0; 64]), Err(Motivo::SemCarga));
        assert_eq!(ler(&STEAM, NO_CABO, &relatorio(0x07, 0x16)[..24]), Err(Motivo::Curto));
    }
}
