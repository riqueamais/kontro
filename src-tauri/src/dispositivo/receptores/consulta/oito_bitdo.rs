use std::time::Duration;

use super::super::{Carga, Energia, Motivo};
use super::pedidos::{Pedido, OITO_BITDO_CARGA, OITO_BITDO_MODELO};
use super::{trocar, Conversa, Modelo, Sessao, Troca};

pub static ULTIMATE_2_EM_MODO_X: Modelo = Modelo {
    nome: "8BitDo Ultimate 2 em modo X",
    vid: 0x2dc8,
    pids: &[0x310b],
    pagina: 0xff7a,
    uso: Some(0x01),
    preferido: None,
    conversar,
};

const ULTIMATE_2_NO_RECEPTOR: u16 = 0x6013;

const RESPOSTA: [u8; 2] = [0x02, 0x04];
const ASSUNTO: usize = 4;
const ASSUNTO_DA_CARGA: u8 = 0x21;
const CONFIRMA: usize = 5;
const MODELO: usize = 22;
const CARGA: usize = 18;

fn em_seguida(pedidos: &'static [Pedido]) -> Troca {
    Troca {
        pedidos,
        prazo: Duration::from_millis(1_500),
        repete_a_cada: Duration::from_millis(500),
    }
}

fn conversar(sessao: &mut Sessao, _: u16) -> Conversa {
    let modelo = trocar(sessao, em_seguida(&[OITO_BITDO_MODELO]), modelo_atras_do_receptor);
    match modelo.exame.resultado {
        Ok(ULTIMATE_2_NO_RECEPTOR) => trocar(sessao, em_seguida(&[OITO_BITDO_CARGA]), interpretar),
        Ok(_) => modelo.com(Err(Motivo::OutroModelo)),
        Err(motivo) => modelo.com(Err(motivo)),
    }
}

fn modelo_atras_do_receptor(r: &[u8]) -> Result<u16, Motivo> {
    let assunto = r.get(ASSUNTO).copied();
    if !r.starts_with(&RESPOSTA)
        || assunto == Some(ASSUNTO_DA_CARGA)
        || r.get(CONFIRMA) != Some(&0x01)
    {
        return Err(Motivo::OutroFormato);
    }
    match r.get(MODELO..MODELO + 2) {
        Some([baixo, alto]) => Ok(u16::from_le_bytes([*baixo, *alto])),
        _ => Err(Motivo::Curto),
    }
}

fn interpretar(r: &[u8]) -> Result<Carga, Motivo> {
    if !r.starts_with(&RESPOSTA) || r.get(ASSUNTO..=CONFIRMA) != Some(&[ASSUNTO_DA_CARGA, 0x01]) {
        return Err(Motivo::OutroFormato);
    }
    let bruto = *r.get(CARGA).ok_or(Motivo::Curto)?;
    match (bruto & 0x80 != 0, i32::from(bruto & 0x7f)) {
        (_, 0) => Err(Motivo::SemCarga),
        (true, 100) => Ok(Carga::exata(100, Energia::NoCabo)),
        (false, 100) => Ok(Carga::exata(100, Energia::Indefinida)),
        (true, nivel @ 1..=99) => Ok(Carga::exata(nivel, Energia::Carregando)),
        (false, nivel @ 1..=99) => Ok(Carga::exata(nivel, Energia::NaBateria)),
        _ => Err(Motivo::ForaDaFaixa),
    }
}

#[cfg(test)]
mod testes {
    use super::super::testes::{CanalDeMentira, Resposta};
    use super::*;

    fn modelo(baixo: u8, alto: u8) -> Vec<u8> {
        let mut r = vec![0; 24];
        r[..2].copy_from_slice(&[0x02, 0x04]);
        r[5] = 0x01;
        r[22] = baixo;
        r[23] = alto;
        r
    }

    fn carga(bruto: u8) -> Vec<u8> {
        let mut r = vec![0; 24];
        r[..6].copy_from_slice(&[0x02, 0x04, 0x04, 0x00, 0x21, 0x01]);
        r[18] = bruto;
        r
    }

    #[test]
    fn a_8bitdo_diz_quem_esta_atras_do_receptor() {
        assert_eq!(modelo_atras_do_receptor(&modelo(0x13, 0x60)), Ok(0x6013));
        assert_eq!(modelo_atras_do_receptor(&modelo(0x09, 0x60)), Ok(0x6009));
        assert_eq!(modelo_atras_do_receptor(&carga(64)), Err(Motivo::OutroFormato));
        assert_eq!(modelo_atras_do_receptor(&modelo(0x13, 0x60)[..23]), Err(Motivo::Curto));
    }

    #[test]
    fn a_carga_da_8bitdo_separa_o_carregando_do_nivel() {
        assert_eq!(interpretar(&carga(0x80 | 64)), Ok(Carga::exata(64, Energia::Carregando)));
        assert_eq!(interpretar(&carga(64)), Ok(Carga::exata(64, Energia::NaBateria)));
        assert_eq!(interpretar(&carga(0x80 | 100)), Ok(Carga::exata(100, Energia::NoCabo)));
        assert_eq!(interpretar(&carga(100)), Ok(Carga::exata(100, Energia::Indefinida)));
        assert_eq!(interpretar(&carga(101)), Err(Motivo::ForaDaFaixa));
        assert_eq!(interpretar(&carga(0x80)), Err(Motivo::SemCarga));
        let eco = [0x81, 0x04, 0x21, 0x01, 0, 0, 0x06];
        assert_eq!(interpretar(&eco), Err(Motivo::OutroFormato));
        assert_eq!(interpretar(&modelo(0x13, 0x60)), Err(Motivo::OutroFormato));
    }

    fn conversa_com(respostas: Vec<Vec<u8>>) -> (Conversa, Vec<Pedido>) {
        let respostas = respostas.into_iter().map(Resposta::Chega).collect();
        let mut canal = CanalDeMentira { respostas, ..Default::default() };
        let conversa = conversar(&mut Sessao { canal: &mut canal, vale: &|| true }, 0x310b);
        (conversa, canal.escritos)
    }

    #[test]
    fn a_carga_so_e_pedida_a_um_ultimate_2_no_receptor() {
        let (conversa, escritos) = conversa_com(vec![modelo(0x13, 0x60), carga(64)]);
        assert_eq!(conversa.exame.resultado, Ok(Carga::exata(64, Energia::NaBateria)));
        assert_eq!(escritos, [OITO_BITDO_MODELO, OITO_BITDO_CARGA]);

        for outro in [modelo(0x09, 0x60), modelo(0x12, 0x60)] {
            let (conversa, escritos) = conversa_com(vec![outro, carga(64)]);
            assert_eq!(conversa.exame.resultado, Err(Motivo::OutroModelo));
            assert_eq!(escritos, [OITO_BITDO_MODELO]);
        }
        let (calado, escritos) = conversa_com(vec![]);
        assert_eq!(calado.exame.resultado, Err(Motivo::SemRelatorio));
        assert!(!escritos.contains(&OITO_BITDO_CARGA));
    }
}
