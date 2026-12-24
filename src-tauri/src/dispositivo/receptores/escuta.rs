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

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateNamedPipeW(
            nome: PCWSTR,
            acesso: u32,
            modo: u32,
            instancias: u32,
            saida: u32,
            entrada: u32,
            prazo: u32,
            seguranca: *const u8,
        ) -> HANDLE;
    }

    #[test]
    fn leitura_sem_resposta_termina_no_prazo_e_nao_deixa_pedido_solto() {
        use std::io::Write;
        const SO_LEITURA_SOBREPOSTA: u32 = 0x4000_0001;
        const EM_MENSAGENS: u32 = 0x6;
        let nome = format!(r"\\.\pipe\kontro-escuta-{}", std::process::id());
        let mut escuta = unsafe {
            let texto = HSTRING::from(nome.as_str());
            let cano = CreateNamedPipeW(
                PCWSTR(texto.as_ptr()),
                SO_LEITURA_SOBREPOSTA,
                EM_MENSAGENS,
                1,
                64,
                64,
                0,
                std::ptr::null(),
            );
            Escuta {
                aparelho: Owned::new(cano),
                pronto: Owned::new(CreateEventW(None, true, false, PCWSTR::null()).unwrap()),
                espaco: vec![0; 64],
            }
        };
        let mut controle = std::fs::OpenOptions::new().write(true).open(&nome).unwrap();

        let comeco = std::time::Instant::now();
        assert_eq!(escuta.proximo(Duration::from_millis(80)), None);
        let demorou = comeco.elapsed();
        assert!((70..1_000).contains(&demorou.as_millis()), "{demorou:?}");

        controle.write_all(&[4, 7]).unwrap();
        assert_eq!(escuta.proximo(Duration::from_millis(500)), Some(vec![4, 7]));
        assert_eq!(escuta.proximo(Duration::ZERO), None);
        drop(controle);
        assert_eq!(escuta.proximo(Duration::from_millis(500)), None);
    }

    #[test]
    fn interface_que_nao_existe_nao_abre() {
        assert!(Escuta::abrir("").is_none());
        assert!(Escuta::abrir(r"\\?\HID#VID_0000&PID_0000#nada#{0}").is_none());
    }
}
