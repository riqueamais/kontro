#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pedido {
    bytes: &'static [u8],
}

const fn pedido(bytes: &'static [u8]) -> Pedido {
    Pedido { bytes }
}

pub const FLYDIGI_INFO: Pedido = pedido(&[0x00, 0x5a, 0xa5, 0x01, 0x02, 0x03]);
pub const FLYDIGI_INFO_DO_SDL: Pedido = pedido(&[0x00, 0x5a, 0xa5, 0x01, 0x02, 0x00]);
pub const FLYDIGI_INFO_NUMERADO: Pedido = pedido(&[0x03, 0x5a, 0xa5, 0x01, 0x02, 0x03]);
pub const FLYDIGI_INFO_NUMERADO_DO_SDL: Pedido = pedido(&[0x03, 0x5a, 0xa5, 0x01, 0x02, 0x00]);
pub const GAMESIR_NOVA: Pedido = pedido(&[0x00, 0x01, 0x01]);
pub const GAMESIR_SUPER_NOVA: Pedido = pedido(&[0x07, 0x03, 0x0a, 0x01]);
pub const GAMESIR_ESTADO: Pedido = pedido(&[0x0f, 0xf2, 0x00]);
pub const GAMESIR_ESTADO_DO_G7_PRO: Pedido = pedido(&[0x0f, 0x0b, 0x00]);
pub const OITO_BITDO_MODELO: Pedido = pedido(&[0x81, 0x04, 0x00, 0x01]);
pub const OITO_BITDO_CARGA: Pedido = pedido(&[0x81, 0x04, 0x21, 0x01, 0x00, 0x00, 0x06]);

impl Pedido {
    pub fn relatorio(self, tamanho: usize) -> Option<Vec<u8>> {
        if self.bytes.len() > tamanho {
            return None;
        }
        let mut relatorio = vec![0; tamanho];
        relatorio[..self.bytes.len()].copy_from_slice(self.bytes);
        Some(relatorio)
    }
}

impl std::fmt::Debug for Pedido {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, byte) in self.bytes.iter().enumerate() {
            let espaco = if i == 0 { "" } else { " " };
            write!(f, "{espaco}{byte:02x}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub const TODOS: [Pedido; 10] = [
    FLYDIGI_INFO,
    FLYDIGI_INFO_DO_SDL,
    FLYDIGI_INFO_NUMERADO,
    FLYDIGI_INFO_NUMERADO_DO_SDL,
    GAMESIR_NOVA,
    GAMESIR_SUPER_NOVA,
    GAMESIR_ESTADO,
    GAMESIR_ESTADO_DO_G7_PRO,
    OITO_BITDO_MODELO,
    OITO_BITDO_CARGA,
];

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_existem_os_pedidos_de_leitura_das_referencias() {
        let escritos: Vec<String> = TODOS.iter().map(|p| format!("{p:?}")).collect();
        assert_eq!(
            escritos,
            [
                "00 5a a5 01 02 03",
                "00 5a a5 01 02 00",
                "03 5a a5 01 02 03",
                "03 5a a5 01 02 00",
                "00 01 01",
                "07 03 0a 01",
                "0f f2 00",
                "0f 0b 00",
                "81 04 00 01",
                "81 04 21 01 00 00 06",
            ]
        );
    }

    #[test]
    fn nenhum_pedido_toma_o_controle_nem_vibra_nem_muda_o_modo() {
        const SO_CONSULTA_NO_FLYDIGI: u8 = 0x01;
        for pedido in TODOS.iter().filter(|p| p.bytes[1..].starts_with(&[0x5a, 0xa5])) {
            assert_eq!(pedido.bytes[3], SO_CONSULTA_NO_FLYDIGI, "{pedido:?}");
        }
        for pedido in TODOS {
            assert!(!pedido.bytes[1..].starts_with(&[0x5a, 0xa5, 0x10]), "{pedido:?}");
            assert!(!pedido.bytes[1..].starts_with(&[0x5a, 0xa5, 0x11]), "{pedido:?}");
            assert!(!pedido.bytes[1..].starts_with(&[0x5a, 0xa5, 0x12]), "{pedido:?}");
            assert!(!pedido.bytes[1..].starts_with(&[0x5a, 0xa5, 0x1c]), "{pedido:?}");
        }
    }

    #[test]
    fn o_pedido_sai_do_tamanho_que_o_aparelho_declara() {
        let relatorio = GAMESIR_SUPER_NOVA.relatorio(32).unwrap();
        assert_eq!((relatorio.len(), &relatorio[..5]), (32, &[0x07, 0x03, 0x0a, 0x01, 0][..]));
        assert_eq!(GAMESIR_NOVA.relatorio(65).unwrap().len(), 65);
        assert_eq!(GAMESIR_ESTADO.relatorio(2), None, "pedido cortado seria outro pedido");
        assert_eq!(GAMESIR_ESTADO.relatorio(0), None);
    }
}
