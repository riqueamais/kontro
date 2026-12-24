use crate::modelo::Leitura;

use super::{Carga, Energia, Leitor, Motivo, Relatorio};

pub static SWITCH_PRO: Leitor =
    Leitor { nome: "Switch Pro", vid: 0x057e, pids: &[0x2009], interpretar };

const ID_COMPLETO: u8 = 0x30;
const ID_COMPLETO_COM_MCU: u8 = 0x31;
const CARGA_E_LIGACAO: usize = 2;
const DIRECIONAIS: (usize, usize) = (6, 12);

fn interpretar(r: &Relatorio) -> Result<Carga, Motivo> {
    if ![ID_COMPLETO, ID_COMPLETO_COM_MCU].contains(&r.byte(0)?) {
        return Err(Motivo::OutroFormato);
    }
    r.exigir_preenchido(DIRECIONAIS.0, DIRECIONAIS.1)?;

    let bruto = r.byte(CARGA_E_LIGACAO)?;
    let nivel = match (bruto & 0xe0) >> 4 {
        0 => 0,
        2 => 1,
        4 | 6 => 2,
        8 => 3,
        _ => return Err(Motivo::ForaDaFaixa),
    };
    let carregando = bruto & 0x10 != 0;
    let pelo_usb = bruto & 0x01 != 0;
    let energia = match (carregando, nivel) {
        (true, 3) => Energia::NoCabo,
        (true, _) => Energia::Carregando,
        (false, _) if pelo_usb => Energia::NoCabo,
        (false, _) => Energia::NaBateria,
    };
    Ok(Carga { leitura: Leitura::degrau(nivel), energia })
}

#[cfg(test)]
mod testes {
    use super::super::testes::{ler, ler_no_ar};
    use super::*;

    const PRO: u16 = 0x2009;

    fn relatorio(id: u8, carga: u8) -> Vec<u8> {
        let mut bytes = vec![0; 49];
        bytes[..12].copy_from_slice(&[id, 1, carga, 0, 0, 0, 0, 8, 0x80, 0, 8, 0x80]);
        bytes
    }

    #[test]
    fn a_carga_do_switch_e_um_degrau_e_nao_uma_porcentagem() {
        let no = |carga| ler_no_ar(&SWITCH_PRO, PRO, &relatorio(0x30, carga));
        let degrau = |nivel, energia| Ok(Carga { leitura: Leitura::degrau(nivel), energia });
        assert_eq!(no(0x80), degrau(3, Energia::NaBateria));
        assert_eq!(no(0x60), degrau(2, Energia::NaBateria));
        assert_eq!(no(0x40), degrau(2, Energia::NaBateria));
        assert_eq!(no(0x20), degrau(1, Energia::NaBateria));
        assert_eq!(no(0x00), degrau(0, Energia::NaBateria));
        assert_eq!(no(0x50), degrau(2, Energia::Carregando));
        assert_eq!(no(0x90), degrau(3, Energia::NoCabo));
        assert_eq!(no(0x81), degrau(3, Energia::NoCabo));
        assert_eq!(no(0xa0), Err(Motivo::ForaDaFaixa));
    }

    #[test]
    fn o_relatorio_simples_do_switch_nao_traz_a_carga() {
        let simples = ler_no_ar(&SWITCH_PRO, PRO, &relatorio(0x3f, 0x80));
        assert_eq!(simples, Err(Motivo::OutroFormato));
        let mut zerado = vec![0; 49];
        zerado[0] = 0x30;
        assert_eq!(ler(&SWITCH_PRO, PRO, &zerado), Err(Motivo::SemCarga));
        assert_eq!(ler(&SWITCH_PRO, PRO, &[0x30, 1]), Err(Motivo::Curto));
    }
}
