use super::{Carga, Energia, Leitor, Motivo, Relatorio};

const ULTIMATE_2: [u16; 2] = [0x6011, 0x6012];
const ULTIMATE_3: [u16; 2] = [0x202f, 0x2067];

pub static LEITOR: Leitor = Leitor {
    nome: "8BitDo",
    vid: 0x2dc8,
    pids: &[0x6000, 0x6100, 0x6001, 0x6101, 0x6003, 0x6006, 0x6009, 0x6011, 0x6012, 0x202f, 0x2067],
    interpretar,
};

const ID_SEM_MODO_COMPLETO: u8 = 0x03;
const ID_COMPLETO_USB: u8 = 0x04;
const ID_COMPLETO_BLUETOOTH: u8 = 0x01;

const TAMANHO_DO_ULTIMATE_2: usize = 34;
const CARGA: usize = 14;
const SENSORES: (usize, usize) = (15, 27);

fn interpretar(r: &Relatorio) -> Result<Carga, Motivo> {
    let id = r.byte(0)?;
    if ULTIMATE_2.contains(&r.pid) || ULTIMATE_3.contains(&r.pid) {
        if ![ID_SEM_MODO_COMPLETO, ID_COMPLETO_USB, ID_COMPLETO_BLUETOOTH].contains(&id) {
            return Err(Motivo::OutroFormato);
        }
    } else {
        let completo = if r.por_bluetooth { ID_COMPLETO_BLUETOOTH } else { ID_COMPLETO_USB };
        if id != completo {
            return Err(Motivo::OutroFormato);
        }
    }

    if ULTIMATE_2.contains(&r.pid) && r.bytes.len() < TAMANHO_DO_ULTIMATE_2 {
        return Err(Motivo::Curto);
    }
    let bruto = r.byte(CARGA)?;

    if ULTIMATE_3.contains(&r.pid) {
        if bruto == 0 {
            return Err(Motivo::SemCarga);
        }
    } else {
        r.exigir_preenchido(SENSORES.0, SENSORES.1)?;
        r.exigir_movimento(SENSORES.0, SENSORES.1)?;
    }

    let nivel = i32::from(bruto & 0x7f);
    if nivel > 100 {
        return Err(Motivo::ForaDaFaixa);
    }
    let energia = match (bruto & 0x80 != 0, nivel) {
        (true, 100) => Energia::NoCabo,
        (true, _) => Energia::Carregando,
        (false, 100) => Energia::Indefinida,
        (false, _) => Energia::NaBateria,
    };
    Ok(Carga::exata(nivel, energia))
}

#[cfg(test)]
mod testes {
    use super::super::testes::{ler, ler_depois_de};
    use super::*;

    const ULTIMATE_2_NO_RECEPTOR: u16 = 0x6012;
    const PRO_2: u16 = 0x6003;
    const ULTIMATE_3C: u16 = 0x2067;

    fn relatorio(id: u8, tamanho: usize, carga: u8, giro: u8) -> Vec<u8> {
        let mut bytes = vec![0; tamanho];
        bytes[..10].copy_from_slice(&[id, 0x0f, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0, 0, 0]);
        if tamanho > 26 {
            bytes[14] = carga;
            bytes[19] = 0x10;
            bytes[21] = giro;
        }
        bytes
    }

    fn vivo(pid: u16, id: u8, carga: u8) -> Result<Carga, Motivo> {
        let antes = relatorio(id, 34, carga, 1);
        ler_depois_de(&LEITOR, pid, Some(&antes), &relatorio(id, 34, carga, 2))
    }

    #[test]
    fn o_ultimate_2_no_receptor_diz_a_carga_e_se_esta_carregando() {
        let no = |carga| vivo(ULTIMATE_2_NO_RECEPTOR, 0x04, carga);
        assert_eq!(no(73), Ok(Carga::exata(73, Energia::NaBateria)));
        assert_eq!(no(0x80 | 73), Ok(Carga::exata(73, Energia::Carregando)));
        assert_eq!(no(0x80 | 100), Ok(Carga::exata(100, Energia::NoCabo)));
        assert_eq!(no(100), Ok(Carga::exata(100, Energia::Indefinida)));
        assert_eq!(no(0), Ok(Carga::exata(0, Energia::NaBateria)));
        assert_eq!(no(101), Err(Motivo::ForaDaFaixa));
        assert_eq!(no(0xff), Err(Motivo::ForaDaFaixa));
    }

    #[test]
    fn o_firmware_antigo_do_ultimate_2_manda_relatorio_curto() {
        let curto = relatorio(0x04, 12, 0, 0);
        assert_eq!(ler(&LEITOR, ULTIMATE_2_NO_RECEPTOR, &curto), Err(Motivo::Curto));
    }

    #[test]
    fn receptor_com_o_controle_desligado_nao_e_leitura() {
        let zerado = {
            let mut bytes = vec![0; 34];
            bytes[0] = 0x04;
            bytes
        };
        assert_eq!(ler(&LEITOR, ULTIMATE_2_NO_RECEPTOR, &zerado), Err(Motivo::SemCarga));

        let ultimo = relatorio(0x04, 34, 60, 1);
        let repetido = ler_depois_de(&LEITOR, ULTIMATE_2_NO_RECEPTOR, Some(&ultimo), &ultimo);
        assert_eq!(repetido, Err(Motivo::Parado));
    }

    #[test]
    fn o_pro_2_so_e_lido_no_modo_completo() {
        assert_eq!(vivo(PRO_2, 0x04, 40), Ok(Carga::exata(40, Energia::NaBateria)));
        assert_eq!(vivo(PRO_2, 0x03, 40), Err(Motivo::OutroFormato));
        assert_eq!(vivo(PRO_2, 0x01, 40), Err(Motivo::OutroFormato));
        assert!(ler(&LEITOR, PRO_2, &[0, 0, 8, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0]).is_err());
    }

    #[test]
    fn o_ultimate_3c_nao_tem_sensor_e_dispensa_a_prova_de_movimento() {
        let mut bytes = vec![0; 20];
        bytes[0] = 0x04;
        assert_eq!(ler(&LEITOR, ULTIMATE_3C, &bytes), Err(Motivo::SemCarga));
        bytes[14] = 55;
        let esperado = Ok(Carga::exata(55, Energia::NaBateria));
        assert_eq!(ler(&LEITOR, ULTIMATE_3C, &bytes), esperado);
        assert_eq!(ler(&LEITOR, ULTIMATE_3C, &bytes[..14]), Err(Motivo::Curto));
    }
}
