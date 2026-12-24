use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, XInputGetCapabilities, BATTERY_DEVTYPE_GAMEPAD,
    XINPUT_BATTERY_INFORMATION, XINPUT_CAPABILITIES, XINPUT_FLAG,
};

pub const TIPO_DESCONECTADO: u8 = 0;
pub const TIPO_COM_FIO: u8 = 1;
pub const TIPO_ALCALINA: u8 = 2;
pub const TIPO_RECARREGAVEL: u8 = 3;

const SUCESSO: u32 = 0;

fn conectado(slot: u32) -> bool {
    let mut caps = XINPUT_CAPABILITIES::default();
    unsafe { XInputGetCapabilities(slot, XINPUT_FLAG(0), &mut caps) == SUCESSO }
}

fn bateria(slot: u32) -> Option<(u8, u8)> {
    if !conectado(slot) {
        return None;
    }
    let mut info = XINPUT_BATTERY_INFORMATION::default();
    let ok = unsafe { XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
    if ok != SUCESSO {
        return None;
    }
    Some((info.BatteryType.0, info.BatteryLevel.0))
}

pub fn slots_conectados() -> Vec<u32> {
    (0u32..4).filter(|s| conectado(*s)).collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Alimentacao {
    pub algum_no_cabo: bool,
    pub algum_na_bateria: bool,
}

pub fn alimentacao_do_slot(slot: u32) -> Alimentacao {
    let tipo = bateria(slot).map(|(tipo, _)| tipo);
    Alimentacao {
        algum_no_cabo: tipo == Some(TIPO_COM_FIO),
        algum_na_bateria: matches!(tipo, Some(TIPO_ALCALINA | TIPO_RECARREGAVEL)),
    }
}

pub fn alimentacao() -> Alimentacao {
    (0u32..4).map(alimentacao_do_slot).fold(Alimentacao::default(), |soma, um| Alimentacao {
        algum_no_cabo: soma.algum_no_cabo || um.algum_no_cabo,
        algum_na_bateria: soma.algum_na_bateria || um.algum_na_bateria,
    })
}

pub fn carga_do_slot(slot: u32) -> Option<i32> {
    match bateria(slot) {
        Some((TIPO_DESCONECTADO | TIPO_COM_FIO, _)) | None => None,
        Some((_, nivel)) => Some(nivel as i32),
    }
}

pub fn carga_do_unico_slot() -> Option<i32> {
    match slots_conectados()[..] {
        [slot] => carga_do_slot(slot),
        _ => None,
    }
}

pub fn descrever() -> Vec<String> {
    let tipos = ["desconectado", "com fio", "alcalina", "recarregavel"];
    let niveis = ["vazia", "baixa", "media", "cheia"];

    (0u32..4)
        .filter_map(|slot| {
            let (tipo, nivel) = bateria(slot)?;
            let t = tipos.get(tipo as usize).copied().unwrap_or("desconhecido");
            let n = niveis.get(nivel as usize).copied().unwrap_or("desconhecido");
            Some(format!("slot {slot}: {t} / {n}   (tipo={tipo} nivel={nivel} de 3)"))
        })
        .collect()
}
