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

pub enum Espera {
    Chegou(Vec<u8>),
    Nada,
    Falhou,
}

pub struct Escuta {
    aparelho: Owned<HANDLE>,
    pronto: Owned<HANDLE>,
    espaco: Vec<u8>,
}

impl Escuta {
    pub fn abrir(id_hid: &str) -> Option<Self> {
        Self::abrir_com(id_hid, GENERIC_READ.0)
    }

    pub fn abrir_com(id_hid: &str, acesso: u32) -> Option<Self> {
        if id_hid.is_empty() {
            return None;
        }
        unsafe {
            let aparelho = Owned::new(
                CreateFileW(
                    &HSTRING::from(id_hid),
                    acesso,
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

    pub fn aparelho(&self) -> HANDLE {
        *self.aparelho
    }

    pub fn proximo(&mut self, prazo: Duration) -> Option<Vec<u8>> {
        match self.esperar(prazo) {
            Espera::Chegou(bytes) => sem_id_vazio(&bytes),
            Espera::Nada | Espera::Falhou => None,
        }
    }

    pub fn esperar(&mut self, prazo: Duration) -> Espera {
        let Some(espera) = u32::try_from(prazo.as_millis()).ok().filter(|ms| *ms > 0) else {
            return Espera::Nada;
        };
        self.espaco.fill(0);
        let mut pedido = OVERLAPPED { hEvent: *self.pronto, ..Default::default() };
        let mut lidos = 0;
        let mut desistiu = false;
        unsafe {
            if ResetEvent(*self.pronto).is_err() {
                return Espera::Falhou;
            }
            let comecou = ReadFile(*self.aparelho, Some(&mut self.espaco), None, Some(&mut pedido));
            if comecou.is_err_and(|erro| erro.code() != ERROR_IO_PENDING.to_hresult()) {
                return Espera::Falhou;
            }
            if WaitForSingleObject(*self.pronto, espera) != WAIT_OBJECT_0 {
                desistiu = true;
                let _ = CancelIoEx(*self.aparelho, Some(&pedido));
            }
            if GetOverlappedResult(*self.aparelho, &pedido, &mut lidos, true).is_err() {
                return if desistiu { Espera::Nada } else { Espera::Falhou };
            }
        }
        match self.espaco.get(..lidos as usize) {
            Some(bytes) if !bytes.is_empty() => Espera::Chegou(bytes.to_vec()),
            _ => Espera::Nada,
        }
    }
}

unsafe fn tamanho_do_relatorio(aparelho: HANDLE) -> Option<usize> {
    let tamanho = usize::from(medidas(aparelho)?.InputReportByteLength);
    (tamanho > 0).then_some(tamanho)
}

pub unsafe fn medidas(aparelho: HANDLE) -> Option<HIDP_CAPS> {
    let mut descricao = PHIDP_PREPARSED_DATA::default();
    if !HidD_GetPreparsedData(aparelho, &mut descricao) {
        return None;
    }
    let mut medidas = HIDP_CAPS::default();
    let resposta = HidP_GetCaps(descricao, &mut medidas);
    HidD_FreePreparsedData(descricao);
    (resposta == HIDP_STATUS_SUCCESS).then_some(medidas)
}

pub fn sem_id_vazio(bytes: &[u8]) -> Option<Vec<u8>> {
    let uteis = bytes.strip_prefix(&[0]).unwrap_or(bytes);
    (!uteis.is_empty()).then(|| uteis.to_vec())
}

#[cfg(test)]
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

#[cfg(test)]
impl Escuta {
    pub fn de_cano(nome: &str) -> Self {
        const DOIS_SENTIDOS_SOBREPOSTO: u32 = 0x4000_0003;
        const EM_MENSAGENS: u32 = 0x6;
        let texto = HSTRING::from(nome);
        unsafe {
            let cano = CreateNamedPipeW(
                PCWSTR(texto.as_ptr()),
                DOIS_SENTIDOS_SOBREPOSTO,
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
        }
    }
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
    fn leitura_sem_resposta_termina_no_prazo_e_nao_deixa_pedido_solto() {
        use std::io::Write;
        let nome = format!(r"\\.\pipe\kontro-escuta-{}", std::process::id());
        let mut escuta = Escuta::de_cano(&nome);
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
