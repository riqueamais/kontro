use std::time::Duration;

use super::super::{Carga, Energia, Motivo};
use super::pedidos::{
    Pedido, FLYDIGI_INFO, FLYDIGI_INFO_DO_SDL, FLYDIGI_INFO_NUMERADO, FLYDIGI_INFO_NUMERADO_DO_SDL,
};
use super::{trocar, Conversa, Modelo, Sessao, Troca};

const COM_RELATORIO_NUMERADO: u16 = 0x2501;
const EM_DEGRAUS_DE_DEZ: u16 = 0x2502;

pub static FLYDIGI: Modelo = Modelo {
    nome: "Flydigi",
    vid: 0x37d7,
    pids: &[0x2401, COM_RELATORIO_NUMERADO, EM_DEGRAUS_DE_DEZ],
    pagina: 0xffa0,
    uso: Some(0x01),
    preferido: None,
    conversar,
};

const MARCA: [u8; 2] = [0x5a, 0xa5];
const RESPOSTA_DE_INFO: u8 = 0x01;
const CARGA: usize = 11;

const PEDIDOS: [Pedido; 2] = [FLYDIGI_INFO, FLYDIGI_INFO_DO_SDL];
const PEDIDOS_NUMERADOS: [Pedido; 2] = [FLYDIGI_INFO_NUMERADO, FLYDIGI_INFO_NUMERADO_DO_SDL];

fn conversar(sessao: &mut Sessao, pid: u16) -> Conversa {
    let pedidos = if pid == COM_RELATORIO_NUMERADO { &PEDIDOS_NUMERADOS[..] } else { &PEDIDOS[..] };
    let troca = Troca {
        pedidos,
        prazo: Duration::from_millis(1_500),
        repete_a_cada: Duration::from_millis(500),
    };
    trocar(sessao, troca, |bytes| interpretar(bytes, pid))
}

fn interpretar(bytes: &[u8], pid: u16) -> Result<Carga, Motivo> {
    let r = match bytes {
        [_, resto @ ..] if resto.starts_with(&MARCA) => resto,
        _ => bytes,
    };
    if !r.starts_with(&MARCA) || r.get(2) != Some(&RESPOSTA_DE_INFO) {
        return Err(Motivo::OutroFormato);
    }
    let bruto = *r.get(CARGA).ok_or(Motivo::Curto)?;
    if r[3..].iter().all(|b| *b == 0) {
        return Err(Motivo::ControleDesligado);
    }

    let degrau = if pid == EM_DEGRAUS_DE_DEZ { 10 } else { 20 };
    let nivel = i32::from(bruto & 0x0f) * degrau;
    let energia = match bruto >> 4 {
        0 => Energia::NaBateria,
        1 => Energia::Carregando,
        2 => return Ok(Carga::exata(100, Energia::NoCabo)),
        _ => return Err(Motivo::SemCarga),
    };
    match nivel {
        0 => Err(Motivo::SemCarga),
        1..=100 => Ok(Carga::exata(nivel, energia)),
        _ => Err(Motivo::ForaDaFaixa),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn resposta(id: &[u8], bruto: u8) -> Vec<u8> {
        let corpo = [0x5a, 0xa5, 0x01, 0, 0, 130, 1, 0, 0, 0, 0, bruto, 0, 0, 0, 0, 0];
        [id, &corpo].concat()
    }

    #[test]
    fn o_flydigi_informa_de_vinte_em_vinte_e_o_apex_6_de_dez_em_dez() {
        let ler = |pid, bruto| interpretar(&resposta(&[], bruto), pid);
        assert_eq!(ler(0x2401, 0x04), Ok(Carga::exata(80, Energia::NaBateria)));
        assert_eq!(ler(0x2401, 0x01), Ok(Carga::exata(20, Energia::NaBateria)));
        assert_eq!(ler(0x2502, 0x07), Ok(Carga::exata(70, Energia::NaBateria)));
        assert_eq!(ler(0x2401, 0x25), Ok(Carga::exata(100, Energia::NoCabo)));
        assert_eq!(
            interpretar(&resposta(&[0x03], 0x13), 0x2501),
            Ok(Carga::exata(60, Energia::Carregando))
        );
    }

    #[test]
    fn o_flydigi_sem_nivel_ou_com_estado_estranho_nao_vira_carga() {
        let ler = |bruto| interpretar(&resposta(&[], bruto), 0x2401);
        assert_eq!(ler(0x34), Err(Motivo::SemCarga));
        assert_eq!(ler(0x00), Err(Motivo::SemCarga));
        assert_eq!(ler(0x06), Err(Motivo::ForaDaFaixa));
    }

    #[test]
    fn os_botoes_do_flydigi_nao_passam_por_resposta() {
        let botoes = [0x5a, 0xa5, 0xef, 0, 0, 0, 0, 0, 0, 0, 0, 0x04];
        assert_eq!(interpretar(&botoes, 0x2401), Err(Motivo::OutroFormato));
        let tomada = [0x5a, 0xa5, 0x1c, 0, 0, 0, 0, 0, 0, 0, 0, 0x04];
        assert_eq!(interpretar(&tomada, 0x2401), Err(Motivo::OutroFormato));
        assert_eq!(interpretar(&[], 0x2401), Err(Motivo::OutroFormato));
        assert_eq!(interpretar(&[0x5a, 0xa5, 0x01], 0x2401), Err(Motivo::Curto));
    }

    #[test]
    fn receptor_do_flydigi_sem_controle_e_controle_desligado() {
        let mut vazio = vec![0; 32];
        vazio[..3].copy_from_slice(&[0x5a, 0xa5, 0x01]);
        assert_eq!(interpretar(&vazio, 0x2401), Err(Motivo::ControleDesligado));
    }
}
