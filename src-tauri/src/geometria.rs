pub const CAIXA: f32 = 512.0;

pub const PAD: &str = "M168 158H344C392 158 424 186 436 232L462 330C476 382 452 418 414 418C386 418 \
366 400 352 372L330 328C322 312 308 304 292 304H220C204 304 190 312 182 328L160 372C146 400 126 418 \
98 418C60 418 36 382 50 330L76 232C88 186 120 158 168 158Z";

pub const STICK_RAIO: f32 = 48.3;
pub const STICK_ESQ: (f32, f32) = (129.3, 228.0);
pub const STICK_DIR: (f32, f32) = (382.7, 228.0);

pub const PAD_CENTRO_Y: f32 = 288.0;

pub const FUNDO: &str = "#0F1318";

pub const APP_ANEL_RAIO: f32 = 202.0;
pub const APP_ANEL_LARGURA: f32 = 30.0;
pub const APP_PAD_ESCALA: f32 = 0.6;
pub const APP_PAD_CENTRO_Y: f32 = 274.0;

pub const APP_STICK_RAIO: f32 = 29.0;
pub const APP_STICK_ESQ: (f32, f32) = (180.0, 238.0);
pub const APP_STICK_DIR: (f32, f32) = (332.0, 238.0);

pub const APP_ANEL_VARREDURA: f32 = 259.2;

pub const ANEL_RAIO: f32 = 194.0;
pub const ANEL_LARGURA: f32 = 56.0;
pub const PAD_ESCALA_BANDEJA: f32 = 0.5;
pub const PAD_CENTRO_Y_BANDEJA: f32 = 268.0;

pub const VERDE: &str = "#5FE083";
pub const TEAL: &str = "#35D7A8";
pub const AMBAR: &str = "#F2C14E";
pub const VERMELHO: &str = "#F2564E";
pub const CINZA: &str = "#8D979F";
pub const BRANCO: &str = "#FFFFFF";
pub const GLIFO_CLARO: &str = "#F4F7F9";
pub const GLIFO_ESCURO: &str = "#1B1F24";

pub const GRADIENTE: (f32, f32, f32, f32) = (120.0, 80.0, 400.0, 440.0);

pub const BORDA_LARGURA: f32 = 8.0;
pub const BORDA_OPACIDADE: f32 = 0.10;
pub const APP_TRILHO_OPACIDADE: f32 = 0.13;
pub const TRILHO_OPACIDADE: f32 = 0.22;
pub const GLIFO_APAGADO: f32 = 0.45;
pub const CABO_OPACIDADE: f32 = 0.9;

pub const GLIFO_CAIXA: &str = "50 158 412 260";

pub const RISCO: &str = "M120 392 L392 120";

pub const SELO_CENTRO: (f32, f32) = (402.0, 402.0);
pub const SELO_RAIO: f32 = 96.0;
pub const SETA_DO_INSTALADOR: &str = "M402 350 L402 446 M361 406 L402 448 L443 406";
pub const SETA_LARGURA: f32 = 30.0;
pub const INK: &str = "#0B0E11";
pub const RISCO_LARGURA: f32 = 46.0;

pub fn cor_do_nivel(percent: i32, critico: i32, aviso: i32) -> &'static str {
    if percent <= critico {
        VERMELHO
    } else if percent <= aviso {
        AMBAR
    } else {
        VERDE
    }
}

pub fn pad_com_sticks_vazados() -> String {
    format!("{PAD} {} {}", circulo(STICK_ESQ), circulo(STICK_DIR))
}

fn circulo((cx, cy): (f32, f32)) -> String {
    let r = STICK_RAIO;
    format!("M{} {} a{r} {r} 0 1 0 {} 0 a{r} {r} 0 1 0 -{} 0 Z", cx - r, cy, r * 2.0, r * 2.0)
}

pub fn arco(varredura: f32) -> String {
    arco_em(varredura, ANEL_RAIO)
}

pub fn arco_em(varredura: f32, r: f32) -> String {
    let centro = CAIXA / 2.0;
    let varredura = varredura.clamp(0.0, 359.9);

    let ponto = |graus: f32| {
        let rad = graus.to_radians();
        (centro + r * rad.cos(), centro + r * rad.sin())
    };

    let (x0, y0) = ponto(-90.0);
    let (x1, y1) = ponto(-90.0 + varredura);
    let maior = if varredura > 180.0 { 1 } else { 0 };
    format!("M{x0} {y0} A{r} {r} 0 {maior} 1 {x1} {y1}")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_carga_igual_ao_limiar_ja_tem_a_cor_da_faixa() {
        assert_eq!(cor_do_nivel(21, 10, 20), VERDE);
        assert_eq!(cor_do_nivel(20, 10, 20), AMBAR);
        assert_eq!(cor_do_nivel(11, 10, 20), AMBAR);
        assert_eq!(cor_do_nivel(10, 10, 20), VERMELHO);
    }
}
