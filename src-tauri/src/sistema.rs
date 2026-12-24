use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::registro;

const PERSONALIZACAO: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const VERSAO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

const PRIMEIRO_BUILD_COM_MATERIAL: u32 = 22000;

pub fn tem_material() -> bool {
    build() >= PRIMEIRO_BUILD_COM_MATERIAL
}

pub fn material_disponivel() -> bool {
    tem_material() && transparencia_ligada()
}

pub fn windows_no_claro() -> bool {
    registro::numero(HKEY_CURRENT_USER, PERSONALIZACAO, "AppsUseLightTheme")
        .map(|v| v != 0)
        .unwrap_or(false)
}

pub fn barra_clara() -> bool {
    registro::numero(HKEY_CURRENT_USER, PERSONALIZACAO, "SystemUsesLightTheme")
        .map(|v| v != 0)
        .unwrap_or(false)
}

pub fn transparencia_ligada() -> bool {
    registro::numero(HKEY_CURRENT_USER, PERSONALIZACAO, "EnableTransparency")
        .map(|v| v != 0)
        .unwrap_or(true)
}

pub fn abrir_no_navegador(link: &str) -> bool {
    const MAIOR_CODIGO_DE_ERRO: isize = 32;
    let resposta = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(link),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    resposta.0 as isize > MAIOR_CODIGO_DE_ERRO
}

fn build() -> u32 {
    registro::texto(HKEY_LOCAL_MACHINE, VERSAO, "CurrentBuildNumber")
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}
