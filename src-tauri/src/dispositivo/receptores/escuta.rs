use std::time::Duration;

use windows::core::{Owned, HSTRING, PCWSTR};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps, HIDP_CAPS, HIDP_STATUS_SUCCESS,
    PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{ERROR_IO_PENDING, GENERIC_READ, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

pub struct Escuta {
    aparelho: Owned<HANDLE>,
    pronto: Owned<HANDLE>,
    espaco: Vec<u8>,
}

impl Escuta {
    pub fn abrir(id_hid: &str) -> Option<Self> {
        if id_hid.is_empty() {
            return None;
        }
        unsafe {
            let aparelho = Owned::new(
                CreateFileW(
                    &HSTRING::from(id_hid),
                    GENERIC_READ.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    None,
                )
                .ok()?,
            );
            let pronto = Owned::new(CreateEventW(None, true, false, PCWSTR::null()).ok()?);
            let espaco = vec![0; tamanho_do_relatorio(*aparelho)?];
            Some(Escuta { aparelho, pronto, espaco })
        }
    }

    pub fn proximo(&mut self, prazo: Duration) -> Option<Vec<u8>> {
        let espera = u32::try_from(prazo.as_millis()).ok().filter(|ms| *ms > 0)?;
        self.espaco.fill(0);
        let mut pedido = OVERLAPPED { hEvent: *self.pronto, ..Default::default() };
        let mut lidos = 0;
        unsafe {
            ResetEvent(*self.pronto).ok()?;
            let comecou = ReadFile(*self.aparelho, Some(&mut self.espaco), None, Some(&mut pedido));
            if comecou.is_err_and(|erro| erro.code() != ERROR_IO_PENDING.to_hresult()) {
                return None;
            }
            if WaitForSingleObject(*self.pronto, espera) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(*self.aparelho, Some(&pedido));
            }
            GetOverlappedResult(*self.aparelho, &pedido, &mut lidos, true).ok()?;
        }
        sem_id_vazio(self.espaco.get(..lidos as usize)?)
    }
}

unsafe fn tamanho_do_relatorio(aparelho: HANDLE) -> Option<usize> {
    let mut descricao = PHIDP_PREPARSED_DATA::default();
    if !HidD_GetPreparsedData(aparelho, &mut descricao) {
        return None;
    }
    let mut medidas = HIDP_CAPS::default();
    let resposta = HidP_GetCaps(descricao, &mut medidas);
    HidD_FreePreparsedData(descricao);
    let tamanho = usize::from(medidas.InputReportByteLength);
    (resposta == HIDP_STATUS_SUCCESS && tamanho > 0).then_some(tamanho)
}

fn sem_id_vazio(bytes: &[u8]) -> Option<Vec<u8>> {
    let uteis = bytes.strip_prefix(&[0]).unwrap_or(bytes);
    (!uteis.is_empty()).then(|| uteis.to_vec())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_zero_que_o_windows_poe_na_frente_sai() {
        assert_eq!(sem_id_vazio(&[0, 4, 5]), Some(vec![4, 5]));
        assert_eq!(sem_id_vazio(&[4, 0, 5]), Some(vec![4, 0, 5]));
        assert_eq!(sem_id_vazio(&[0]), None);
        assert_eq!(sem_id_vazio(&[]), None);
    }

    #[test]
    fn interface_que_nao_existe_nao_abre() {
        assert!(Escuta::abrir("").is_none());
        assert!(Escuta::abrir(r"\\?\HID#VID_0000&PID_0000#nada#{0}").is_none());
    }
}
