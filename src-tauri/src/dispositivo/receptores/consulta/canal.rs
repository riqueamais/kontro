use std::time::{Duration, Instant};

use windows::core::{Owned, Result, HSTRING, PCWSTR};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Win32::Devices::HumanInterfaceDevice::HidD_GetProductString;
use windows::Win32::Foundation::{
    ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::WriteFile;
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_collections::IIterable;

use super::super::escuta::{medidas, Escuta, Espera};
use super::super::{Identidade, Motivo};
use super::pedidos::Pedido;
use crate::dispositivo::pnp;

const GUID_HID: &str = "{4D1E55B2-F16F-11CF-88CB-001111000030}";
const CHAVE_USO: &str = "System.DeviceInterface.Hid.UsageId";

const PRAZO_DA_ESCRITA_MS: u32 = 500;

const LETRAS_DO_NOME: usize = 126;

pub trait Canal {
    fn agora(&self) -> Duration;
    fn escrever(&mut self, pedido: Pedido) -> std::result::Result<(), Motivo>;
    fn proximo(&mut self, prazo: Duration) -> Espera;
    fn nome_do_aparelho(&self) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    pub caminho: String,
    pub container: String,
    pub uso: Option<u16>,
}

pub fn enumerar(quem: Identidade, pagina: u16) -> Result<Vec<Interface>> {
    let filtro = HSTRING::from(format!(
        "System.Devices.InterfaceClassGuid:=\"{GUID_HID}\" AND \
         System.DeviceInterface.Hid.VendorId:={} AND \
         System.DeviceInterface.Hid.ProductId:={} AND \
         System.DeviceInterface.Hid.UsagePage:={pagina} AND \
         System.Devices.InterfaceEnabled:=System.StructuredQueryType.Boolean#True",
        quem.vid, quem.pid
    ));
    let props: Vec<HSTRING> =
        [CHAVE_USO, pnp::CHAVE_CONTAINER].iter().map(|c| HSTRING::from(*c)).collect();
    let achados = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(
        &filtro,
        &IIterable::<HSTRING>::from(props),
    )?
    .join()?;

    let mut saida = Vec::new();
    for info in achados {
        let propriedades = info.Properties()?;
        saida.push(Interface {
            caminho: info.Id()?.to_string(),
            container: pnp::texto(&propriedades, pnp::CHAVE_CONTAINER),
            uso: pnp::inteiro(&propriedades, CHAVE_USO).and_then(|uso| u16::try_from(uso).ok()),
        });
    }
    Ok(saida)
}

pub struct CanalDoFabricante {
    escuta: Escuta,
    escrito: Owned<HANDLE>,
    tamanho_da_saida: usize,
    aberto_em: Instant,
}

impl CanalDoFabricante {
    pub fn abrir(caminho: &str) -> Option<Self> {
        let escuta = Escuta::abrir_com(caminho, GENERIC_READ.0 | GENERIC_WRITE.0)?;
        let medidas = unsafe { medidas(escuta.aparelho())? };
        Self::com(escuta, usize::from(medidas.OutputReportByteLength))
    }

    fn com(escuta: Escuta, tamanho_da_saida: usize) -> Option<Self> {
        let escrito = unsafe { Owned::new(CreateEventW(None, true, false, PCWSTR::null()).ok()?) };
        Some(CanalDoFabricante { escuta, escrito, tamanho_da_saida, aberto_em: Instant::now() })
    }

    fn enviar(&mut self, relatorio: &[u8]) -> bool {
        let aparelho = self.escuta.aparelho();
        let mut pedido = OVERLAPPED { hEvent: *self.escrito, ..Default::default() };
        let mut escritos = 0;
        unsafe {
            if ResetEvent(*self.escrito).is_err() {
                return false;
            }
            let comecou = WriteFile(aparelho, Some(relatorio), None, Some(&mut pedido));
            if comecou.is_err_and(|erro| erro.code() != ERROR_IO_PENDING.to_hresult()) {
                return false;
            }
            if WaitForSingleObject(*self.escrito, PRAZO_DA_ESCRITA_MS) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(aparelho, Some(&pedido));
            }
            GetOverlappedResult(aparelho, &pedido, &mut escritos, true).is_ok()
                && escritos as usize == relatorio.len()
        }
    }
}

impl Canal for CanalDoFabricante {
    fn agora(&self) -> Duration {
        self.aberto_em.elapsed()
    }

    fn escrever(&mut self, pedido: Pedido) -> std::result::Result<(), Motivo> {
        let relatorio = pedido.relatorio(self.tamanho_da_saida).ok_or(Motivo::NaoEscreveu)?;
        if self.enviar(&relatorio) {
            Ok(())
        } else {
            Err(Motivo::NaoEscreveu)
        }
    }

    fn proximo(&mut self, prazo: Duration) -> Espera {
        self.escuta.esperar(prazo)
    }

    fn nome_do_aparelho(&self) -> String {
        let mut letras = [0u16; LETRAS_DO_NOME];
        let tamanho = std::mem::size_of_val(&letras) as u32;
        let respondeu = unsafe {
            HidD_GetProductString(self.escuta.aparelho(), letras.as_mut_ptr().cast(), tamanho)
        };
        if !respondeu {
            return String::new();
        }
        let fim = letras.iter().position(|letra| *letra == 0).unwrap_or(letras.len());
        String::from_utf16_lossy(&letras[..fim])
    }
}

#[cfg(test)]
mod testes {
    use super::super::pedidos::GAMESIR_ESTADO;
    use super::*;

    #[test]
    fn a_busca_por_um_receptor_que_nao_existe_volta_vazia_e_sem_erro() {
        crate::dispositivo::iniciar_apartamento();
        let ninguem = Identidade { vid: 0xfffe, pid: 0xfffe };
        assert_eq!(enumerar(ninguem, 0xfff0).unwrap(), []);
    }

    #[test]
    fn canal_que_nao_existe_nao_abre() {
        assert!(CanalDoFabricante::abrir("").is_none());
        assert!(CanalDoFabricante::abrir(r"\\?\HID#VID_0000&PID_0000#nada#{0}").is_none());
    }

    fn cano(nome: &str, saida: usize) -> (CanalDoFabricante, std::fs::File) {
        let nome = format!(r"\\.\pipe\kontro-{nome}-{}", std::process::id());
        let escuta = Escuta::de_cano(&nome);
        let outro_lado = std::fs::OpenOptions::new().read(true).write(true).open(&nome).unwrap();
        (CanalDoFabricante::com(escuta, saida).unwrap(), outro_lado)
    }

    #[test]
    fn o_pedido_chega_inteiro_e_a_resposta_volta() {
        use std::io::{Read, Write};
        let (mut canal, mut receptor) = cano("consulta", 64);
        canal.escrever(GAMESIR_ESTADO).unwrap();
        let mut chegou = [0xaa; 100];
        assert_eq!(receptor.read(&mut chegou).unwrap(), 64);
        assert_eq!(&chegou[..4], &[0x0f, 0xf2, 0x00, 0x00]);
        assert!(chegou[..64][3..].iter().all(|b| *b == 0));

        receptor.write_all(&[0x12, 1, 2]).unwrap();
        let resposta = canal.proximo(Duration::from_millis(500));
        assert!(matches!(resposta, Espera::Chegou(bytes) if bytes == [0x12, 1, 2]));
    }

    #[test]
    fn escrita_que_ninguem_recebe_termina_no_prazo() {
        let (mut canal, receptor) = cano("consulta-cheia", 4096);
        let comeco = Instant::now();
        let mut recusas = 0;
        while recusas == 0 && comeco.elapsed() < Duration::from_secs(5) {
            recusas += usize::from(canal.escrever(GAMESIR_ESTADO).is_err());
        }
        assert_eq!(recusas, 1, "o cano encheu e a escrita precisa desistir");
        assert!(comeco.elapsed() < Duration::from_millis(1_500), "{:?}", comeco.elapsed());
        drop(receptor);
        assert_eq!(canal.escrever(GAMESIR_ESTADO), Err(Motivo::NaoEscreveu));
        assert!(matches!(canal.proximo(Duration::from_millis(500)), Espera::Falhou));
    }

    #[test]
    fn canal_sem_relatorio_de_saida_nao_recebe_pedido() {
        let (mut canal, _receptor) = cano("consulta-muda", 0);
        assert_eq!(canal.escrever(GAMESIR_ESTADO), Err(Motivo::NaoEscreveu));
    }
}
