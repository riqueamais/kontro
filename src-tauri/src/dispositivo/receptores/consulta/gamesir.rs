use std::time::Duration;

use super::super::{Carga, Energia, Motivo};
use super::pedidos::{
    Pedido, GAMESIR_ESTADO, GAMESIR_ESTADO_DO_G7_PRO, GAMESIR_NOVA, GAMESIR_SUPER_NOVA,
};
use super::{trocar, Conversa, Modelo, Sessao, Troca};
use crate::modelo::Leitura;

const GAMESIR: u16 = 0x3537;

const NOVA_2_NO_CABO: u16 = 0x100f;
const CYCLONE_2_NO_CABO: [u16; 2] = [0x101d, 0x1053];
const RECEPTOR_SEM_CONTROLE: u16 = 0x0575;
const G7_PRO_EM_MODO_PC: u16 = 0x6701;
const G7_PRO_NO_RECEPTOR: [u16; 15] = [
    0x10b9,
    0x10ce,
    0x10c6,
    0x10fe,
    0x10c8,
    0x10ca,
    0x10cc,
    0x1033,
    0x1035,
    0x1037,
    0x0914,
    0x092a,
    0x0928,
    0x10fc,
    G7_PRO_EM_MODO_PC,
];

pub static NOVA_2: Modelo = Modelo {
    nome: "GameSir Nova 2",
    vid: GAMESIR,
    pids: &[0x1098, NOVA_2_NO_CABO],
    pagina: 0xff7a,
    uso: None,
    preferido: None,
    conversar: |sessao, pid| {
        trocar(sessao, um_so(&[GAMESIR_NOVA]), |bytes| da_nova_2(bytes, pid == NOVA_2_NO_CABO))
    },
};

pub static SUPER_NOVA: Modelo = Modelo {
    nome: "GameSir Super Nova",
    vid: GAMESIR,
    pids: &[0x103e],
    pagina: 0xffa0,
    uso: Some(0x01),
    preferido: None,
    conversar: |sessao, _| trocar(sessao, um_so(&[GAMESIR_SUPER_NOVA]), da_super_nova),
};

pub static CYCLONE_2: Modelo = Modelo {
    nome: "GameSir Cyclone 2",
    vid: GAMESIR,
    pids: &[0x101d, 0x102a, 0x1053, 0x100b, RECEPTOR_SEM_CONTROLE],
    pagina: 0xfff0,
    uso: None,
    preferido: Some(0x40),
    conversar: com_o_cyclone_2,
};

pub static G7_PRO: Modelo = Modelo {
    nome: "GameSir G7 Pro",
    vid: GAMESIR,
    pids: &[
        0x10b7,
        0x10b9,
        0x10cd,
        0x10ce,
        0x10c5,
        0x10c6,
        0x10fd,
        0x10fe,
        0x10c7,
        0x10c8,
        0x10c9,
        0x10ca,
        0x10cb,
        0x10cc,
        0x1032,
        0x1033,
        0x1034,
        0x1035,
        0x1036,
        0x1037,
        0x0913,
        0x0914,
        0x0929,
        0x092a,
        0x0927,
        0x0928,
        0x10fb,
        0x10fc,
        0x10b8,
        G7_PRO_EM_MODO_PC,
    ],
    pagina: 0xfff0,
    uso: None,
    preferido: Some(0x40),
    conversar: com_o_g7_pro,
};

const NOVA_CARGA: usize = 18;
const NOVA_ENDERECO: usize = 6;
const NOVA_BOTOES: u8 = 0xf4;

const SUPER_NOVA_RESPOSTA: u8 = 0x06;
const SUPER_NOVA_ECO: [u8; 2] = [0x0a, 0x01];
const SUPER_NOVA_CARGA: usize = 13;

const CARREGANDO_SEM_NUMERO: u8 = 0xff;

const ESTADO: u8 = 0x12;
const ESTADO_ENERGIA: usize = 35;
const ESTADO_CARGA: usize = 36;
const ESTADO_ALAVANCAS: std::ops::Range<usize> = 1..5;

fn um_so(pedidos: &'static [Pedido]) -> Troca {
    Troca {
        pedidos,
        prazo: Duration::from_millis(1_500),
        repete_a_cada: Duration::from_millis(700),
    }
}

fn com_o_cyclone_2(sessao: &mut Sessao, pid: u16) -> Conversa {
    if pid == RECEPTOR_SEM_CONTROLE {
        let nome = sessao.canal.nome_do_aparelho().to_ascii_lowercase();
        if !nome.contains("cyclone") {
            return Conversa::sem_pedido(Motivo::OutroModelo);
        }
    }
    let no_cabo = CYCLONE_2_NO_CABO.contains(&pid);
    trocar(sessao, um_so(&[GAMESIR_ESTADO]), |bytes| do_estado(bytes, |b| b == 1, no_cabo))
}

fn com_o_g7_pro(sessao: &mut Sessao, pid: u16) -> Conversa {
    let no_cabo = !G7_PRO_NO_RECEPTOR.contains(&pid);
    let interpretar = |bytes: &[u8]| do_estado(bytes, |b| b & 1 == 1, no_cabo);
    if pid == G7_PRO_EM_MODO_PC {
        let primeira = trocar(sessao, um_so(&[GAMESIR_ESTADO_DO_G7_PRO]), interpretar);
        if primeira.encerra() {
            return primeira;
        }
    }
    trocar(sessao, um_so(&[GAMESIR_ESTADO]), interpretar)
}

fn so_com_o_nivel(bruto: u8, no_cabo: bool) -> Result<Carga, Motivo> {
    match bruto {
        0 => Err(Motivo::SemCarga),
        CARREGANDO_SEM_NUMERO => {
            Ok(Carga { leitura: Leitura::VAZIA, energia: Energia::Carregando })
        }
        nivel => {
            let nivel = i32::from(nivel).min(100);
            Ok(Carga::exata(nivel, na_bateria(nivel, no_cabo)))
        }
    }
}

fn na_bateria(nivel: i32, no_cabo: bool) -> Energia {
    if nivel == 100 || no_cabo {
        Energia::Indefinida
    } else {
        Energia::NaBateria
    }
}

fn da_nova_2(r: &[u8], no_cabo: bool) -> Result<Carga, Motivo> {
    if r.first() == Some(&NOVA_BOTOES) {
        return Err(Motivo::OutroFormato);
    }
    let bruto = *r.get(NOVA_CARGA).ok_or(Motivo::Curto)?;
    if !no_cabo && r.iter().all(|b| *b == 0) {
        return Err(Motivo::ControleDesligado);
    }
    if r[..NOVA_ENDERECO].iter().all(|b| *b == 0) {
        return Err(Motivo::OutroFormato);
    }
    so_com_o_nivel(bruto, no_cabo)
}

fn da_super_nova(r: &[u8]) -> Result<Carga, Motivo> {
    if r.first() != Some(&SUPER_NOVA_RESPOSTA) || r.get(2..4) != Some(&SUPER_NOVA_ECO[..]) {
        return Err(Motivo::OutroFormato);
    }
    so_com_o_nivel(*r.get(SUPER_NOVA_CARGA).ok_or(Motivo::Curto)?, false)
}

fn do_estado(r: &[u8], carregando: fn(u8) -> bool, no_cabo: bool) -> Result<Carga, Motivo> {
    if r.first() != Some(&ESTADO) {
        return Err(Motivo::OutroFormato);
    }
    let bruto = *r.get(ESTADO_CARGA).ok_or(Motivo::Curto)?;
    match i32::from(bruto) {
        0 if r[ESTADO_ALAVANCAS].iter().all(|b| *b == 0) => {
            Err(if no_cabo { Motivo::OutroFormato } else { Motivo::ControleDesligado })
        }
        0 => Err(Motivo::SemCarga),
        nivel @ 1..=100 => {
            let energia = match (carregando(r[ESTADO_ENERGIA]), nivel) {
                (true, 100) => Energia::NoCabo,
                (true, _) => Energia::Carregando,
                (false, _) => na_bateria(nivel, no_cabo),
            };
            Ok(Carga::exata(nivel, energia))
        }
        _ => Err(Motivo::ForaDaFaixa),
    }
}

#[cfg(test)]
mod testes {
    use super::super::testes::{CanalDeMentira, Resposta};
    use super::*;

    const SEM_NUMERO: Result<Carga, Motivo> =
        Ok(Carga { leitura: Leitura::VAZIA, energia: Energia::Carregando });

    fn nova(carga: u8) -> Vec<u8> {
        let mut r = vec![0; 64];
        r[..6].copy_from_slice(&[0x5c, 0xf4, 0x96, 0x50, 0x03, 0x25]);
        r[18] = carga;
        r
    }

    #[test]
    fn a_nova_2_informa_a_carga_no_byte_dezoito() {
        let ler = |carga| da_nova_2(&nova(carga), false);
        assert_eq!(ler(73), Ok(Carga::exata(73, Energia::NaBateria)));
        assert_eq!(ler(0x49), Ok(Carga::exata(73, Energia::NaBateria)));
        assert_eq!(ler(100), Ok(Carga::exata(100, Energia::Indefinida)));
        assert_eq!(ler(104), Ok(Carga::exata(100, Energia::Indefinida)), "o app deles limita");
        assert_eq!(ler(0xff), SEM_NUMERO, "carregando sem numero nao vira 100");
        assert_eq!(ler(0), Err(Motivo::SemCarga));
    }

    #[test]
    fn a_nova_2_no_cabo_nao_e_dada_como_sem_fio() {
        assert_eq!(da_nova_2(&nova(60), true), Ok(Carga::exata(60, Energia::Indefinida)));
        assert_eq!(da_nova_2(&nova(0xff), true), SEM_NUMERO);
        assert_eq!(da_nova_2(&[0; 64], true), Err(Motivo::OutroFormato), "nao ha receptor vazio");
    }

    #[test]
    fn os_botoes_da_nova_2_nao_passam_por_resposta() {
        let mut botoes = vec![0; 64];
        botoes[0] = 0xf4;
        botoes[18] = 50;
        assert_eq!(da_nova_2(&botoes, false), Err(Motivo::OutroFormato));
        let mut sem_endereco = vec![0; 64];
        sem_endereco[18] = 50;
        assert_eq!(da_nova_2(&sem_endereco, false), Err(Motivo::OutroFormato));
        assert_eq!(da_nova_2(&[0; 64], false), Err(Motivo::ControleDesligado));
        assert_eq!(da_nova_2(&nova(50)[..18], false), Err(Motivo::Curto));
    }

    #[test]
    fn a_super_nova_so_vale_com_o_eco_do_pedido() {
        let mut r = vec![0; 64];
        r[..4].copy_from_slice(&[0x06, 0x0e, 0x0a, 0x01]);
        let mut ler = |carga| {
            r[13] = carga;
            da_super_nova(&r)
        };
        assert_eq!(ler(95), Ok(Carga::exata(95, Energia::NaBateria)));
        assert_eq!(ler(0xff), SEM_NUMERO);
        assert_eq!(ler(0), Err(Motivo::SemCarga));

        let mut botoes = vec![0; 64];
        botoes[0] = 0x06;
        botoes[7..9].fill(0x80);
        botoes[13] = 40;
        assert_eq!(da_super_nova(&botoes), Err(Motivo::OutroFormato));
        assert_eq!(da_super_nova(&[0x06, 0x0e, 0x0a, 0x01]), Err(Motivo::Curto));
    }

    fn estado(energia: u8, carga: u8) -> Vec<u8> {
        let mut r = vec![0; 64];
        r[0] = 0x12;
        r[1..5].fill(0x80);
        r[35] = energia;
        r[36] = carga;
        r
    }

    fn vazio() -> Vec<u8> {
        let mut r = vec![0; 64];
        r[0] = 0x12;
        r[63] = 0xcc;
        r
    }

    fn com_canal(modelo: &Modelo, pid: u16, canal: &mut CanalDeMentira) -> Conversa {
        (modelo.conversar)(&mut Sessao { canal, vale: &|| true }, pid)
    }

    #[test]
    fn o_cyclone_2_e_o_g7_pro_dizem_carga_e_energia_no_mesmo_relatorio() {
        let cyclone = |energia, carga| {
            let mut canal = CanalDeMentira::que_responde(estado(energia, carga));
            com_canal(&CYCLONE_2, 0x102a, &mut canal).exame.resultado
        };
        assert_eq!(cyclone(0, 30), Ok(Carga::exata(30, Energia::NaBateria)));
        assert_eq!(cyclone(1, 30), Ok(Carga::exata(30, Energia::Carregando)));
        assert_eq!(cyclone(3, 30), Ok(Carga::exata(30, Energia::NaBateria)), "so o 1 e carga");
        assert_eq!(cyclone(0, 0), Err(Motivo::SemCarga));
        assert_eq!(cyclone(0, 101), Err(Motivo::ForaDaFaixa));

        let g7 = |energia, carga| {
            let mut canal = CanalDeMentira::que_responde(estado(energia, carga));
            com_canal(&G7_PRO, 0x10c6, &mut canal).exame.resultado
        };
        assert_eq!(g7(0x03, 66), Ok(Carga::exata(66, Energia::Carregando)), "vale o bit 0");
        assert_eq!(g7(0x02, 66), Ok(Carga::exata(66, Energia::NaBateria)));
    }

    #[test]
    fn o_cyclone_2_no_cabo_nao_e_dado_como_sem_fio() {
        let mut canal = CanalDeMentira::que_responde(estado(0, 80));
        let lida = com_canal(&CYCLONE_2, 0x101d, &mut canal).exame.resultado;
        assert_eq!(lida, Ok(Carga::exata(80, Energia::Indefinida)));
    }

    #[test]
    fn so_o_g7_pro_num_id_de_receptor_e_dado_como_sem_fio_ou_desligado() {
        let com = |pid, bytes| {
            let mut canal = CanalDeMentira::que_responde(bytes);
            com_canal(&G7_PRO, pid, &mut canal).exame.resultado
        };
        for pid in [0x10b7, 0x10c5, 0x1036, 0x0913, 0x10fb, 0x10b8] {
            assert_eq!(com(pid, estado(0, 96)), Ok(Carga::exata(96, Energia::Indefinida)));
            assert_eq!(com(pid, estado(1, 96)), Ok(Carga::exata(96, Energia::Carregando)));
            assert_eq!(com(pid, vazio()), Err(Motivo::OutroFormato), "{pid:04x}");
        }
        for pid in G7_PRO_NO_RECEPTOR {
            assert!(G7_PRO.pids.contains(&pid), "{pid:04x}");
            assert_eq!(com(pid, estado(0, 96)), Ok(Carga::exata(96, Energia::NaBateria)));
            assert_eq!(com(pid, vazio()), Err(Motivo::ControleDesligado), "{pid:04x}");
        }
    }

    #[test]
    fn receptor_que_so_manda_quadro_zerado_esta_sem_controle() {
        let mut canal = CanalDeMentira::que_responde(vazio());
        let lida = com_canal(&CYCLONE_2, 0x102a, &mut canal).exame.resultado;
        assert_eq!(lida, Err(Motivo::ControleDesligado));

        let acordando = vec![Resposta::Chega(vazio()), Resposta::Chega(estado(1, 57))];
        let mut canal = CanalDeMentira { respostas: acordando.into(), ..Default::default() };
        let lida = com_canal(&CYCLONE_2, 0x102a, &mut canal).exame.resultado;
        assert_eq!(lida, Ok(Carga::exata(57, Energia::Carregando)));
    }

    #[test]
    fn o_receptor_0575_so_e_perguntado_quando_se_chama_cyclone() {
        let com_nome = |nome: &str| {
            let mut canal = CanalDeMentira::que_responde(estado(0, 30));
            canal.nome = nome.into();
            let conversa = com_canal(&CYCLONE_2, 0x0575, &mut canal);
            (conversa.exame.resultado, canal.escritos.len())
        };
        assert_eq!(com_nome("GameSir Receiver"), (Err(Motivo::OutroModelo), 0));
        assert_eq!(com_nome(""), (Err(Motivo::OutroModelo), 0));
        let lida = Ok(Carga::exata(30, Energia::NaBateria));
        assert_eq!(com_nome("GameSir-Cyclone 2"), (lida, 1));
    }

    #[test]
    fn o_receptor_do_g7_pro_ouve_primeiro_o_pedido_dele() {
        let mut canal = CanalDeMentira {
            ao_pedir: Some((GAMESIR_ESTADO, estado(0, 88))),
            ..Default::default()
        };
        let conversa = com_canal(&G7_PRO, 0x6701, &mut canal);
        assert_eq!(conversa.exame.resultado, Ok(Carga::exata(88, Energia::NaBateria)));
        assert_eq!(canal.escritos.first(), Some(&GAMESIR_ESTADO_DO_G7_PRO));
        assert_eq!(canal.escritos.last(), Some(&GAMESIR_ESTADO));

        let mut canal = CanalDeMentira::que_responde(estado(0, 88));
        com_canal(&G7_PRO, 0x10c6, &mut canal);
        assert_eq!(canal.escritos, [GAMESIR_ESTADO]);
    }
}
