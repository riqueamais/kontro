use crate::modelo::{Guia, Via};

use super::Identidade;

struct Ficha {
    chave: &'static str,
    texto: &'static str,
    link: Option<&'static str>,
    serve: fn(Identidade, Via) -> bool,
}

const OITO_BITDO: u16 = 0x2dc8;
const SONY: u16 = 0x054c;
const SUPORTE_DA_8BITDO: &str = "https://support.8bitdo.com/";

const SEM_CARGA_EM_MODO_NENHUM: [u16; 3] = [0x301b, 0x301c, 0x301d];
const ULTIMATE_2: [u16; 2] = [0x6011, 0x6012];

const FICHAS: [Ficha; 4] = [
    Ficha {
        chave: "8bitdo-modo",
        texto: "Alguns modelos da 8BitDo só informam a carga em modo D ou por Bluetooth. \
                Em modo D, alguns jogos podem não reconhecer o controle.",
        link: Some(SUPORTE_DA_8BITDO),
        serve: |quem, via| {
            quem.vid == OITO_BITDO
                && via != Via::Bluetooth
                && quem.leitor().is_none()
                && !SEM_CARGA_EM_MODO_NENHUM.contains(&quem.pid)
        },
    },
    Ficha {
        chave: "8bitdo-firmware",
        texto: "Se o controle está ligado e a carga não aparece, o firmware pode ser antigo: \
                o Ultimate 2 só passou a enviar a carga na versão 1.03.",
        link: Some(SUPORTE_DA_8BITDO),
        serve: |quem, _| quem.vid == OITO_BITDO && ULTIMATE_2.contains(&quem.pid),
    },
    Ficha {
        chave: "sony-bluetooth",
        texto: "Por Bluetooth, este controle só envia a carga depois que um jogo ou programa \
                liga o modo completo dele. O Kontro não faz isso, porque alguns jogos param de \
                reconhecer o controle.",
        link: None,
        serve: |quem, via| quem.vid == SONY && via == Via::Bluetooth && quem.leitor().is_some(),
    },
    Ficha {
        chave: "por-comando",
        texto: "Este modelo só informa a carga a um programa que envie um comando a ele. \
                O Kontro só escuta, para não atrapalhar o jogo nem o programa do fabricante.",
        link: None,
        serve: |quem, _| {
            matches!(
                (quem.vid, quem.pid),
                (0x37d7, 0x2401 | 0x2501 | 0x2502) | (0x04b4, 0x2412) | (0x0955, 0x7210 | 0x7214)
            )
        },
    },
];

pub fn para(quem: Identidade, via: Via) -> Option<Guia> {
    FICHAS.iter().find(|f| (f.serve)(quem, via)).map(|f| Guia {
        chave: f.chave.to_string(),
        texto: f.texto.to_string(),
        link: f.link.map(str::to_string),
    })
}

pub fn link(chave: &str) -> Option<&'static str> {
    FICHAS.iter().find(|f| f.chave == chave)?.link
}

#[cfg(test)]
mod testes {
    use super::*;

    fn chave(vid: u16, pid: u16, via: Via) -> Option<String> {
        para(Identidade { vid, pid }, via).map(|g| g.chave)
    }

    #[test]
    fn a_8bitdo_em_modo_x_recebe_o_guia_com_o_aviso_dos_jogos() {
        let guia = para(Identidade { vid: OITO_BITDO, pid: 0x3106 }, Via::Cabo).unwrap();
        assert_eq!(guia.chave, "8bitdo-modo");
        assert!(guia.texto.contains("alguns jogos podem não reconhecer o controle"));
        assert_eq!(guia.link.as_deref(), Some("https://support.8bitdo.com/"));
        assert_eq!(chave(OITO_BITDO, 0x3106, Via::Bluetooth), None);
    }

    #[test]
    fn quem_ja_esta_em_modo_d_nao_e_mandado_para_o_modo_d() {
        assert_eq!(chave(OITO_BITDO, 0x6012, Via::Cabo).as_deref(), Some("8bitdo-firmware"));
        assert_eq!(chave(OITO_BITDO, 0x6003, Via::Cabo), None);
        assert_eq!(chave(OITO_BITDO, 0x301c, Via::Cabo), None);
    }

    #[test]
    fn o_guia_da_sony_so_vale_por_bluetooth() {
        assert_eq!(chave(SONY, 0x0ce6, Via::Bluetooth).as_deref(), Some("sony-bluetooth"));
        assert_eq!(chave(SONY, 0x0ce6, Via::Cabo), None);
    }

    #[test]
    fn marca_sem_ficha_fica_sem_guia() {
        assert_eq!(chave(0x37d7, 0x2401, Via::Cabo).as_deref(), Some("por-comando"));
        assert_eq!(chave(0x3537, 0x1234, Via::Cabo), None);
        assert_eq!(chave(0x045e, 0x028e, Via::Cabo), None);
    }

    #[test]
    fn so_abre_link_que_esta_na_tabela() {
        assert_eq!(link("8bitdo-modo"), Some("https://support.8bitdo.com/"));
        for recusado in ["sony-bluetooth", "", "https://exemplo.com", "calc.exe"] {
            assert_eq!(link(recusado), None);
        }
        assert!(FICHAS.iter().filter_map(|f| f.link).all(|l| l.starts_with("https://")));
    }
}
