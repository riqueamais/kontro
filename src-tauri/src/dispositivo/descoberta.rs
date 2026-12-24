use windows::core::{Result, HSTRING};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::HumanInterfaceDevice::HidDevice;
use windows_collections::IIterable;

use super::receptores::Identidade;
use super::{hid, pnp, xinput};

pub(crate) const GUID_XUSB: &str = "{EC87F1E3-C13B-4100-B5F7-8B84D54260CB}";

const SERVICO_HID_CLASSICO: &str = "{00001124-";
const SERVICO_HID_LE: &str = "{00001812-";
const MARCA_DO_XINPUT: &str = "ig_";

#[derive(Debug, Clone, Default)]
pub struct Controle {
    pub endereco: u64,
    pub nome: String,
    pub id_hid: String,
    pub id_instancia: String,
    pub container: String,
    pub slot_xinput: i32,
}

impl Controle {
    pub fn chave(&self) -> String {
        if self.endereco != 0 {
            return format!("{:012x}", self.endereco);
        }
        if self.slot_xinput >= 0 {
            return format!("xinput:{}", self.slot_xinput);
        }
        format!("hid:{}", chave_do_hid(&self.id_hid))
    }

    pub fn por_bluetooth(&self) -> bool {
        self.endereco != 0
            || contem(&self.id_hid, SERVICO_HID_CLASSICO)
            || contem(&self.id_hid, SERVICO_HID_LE)
    }

    pub fn por_usb(&self) -> bool {
        !self.por_bluetooth()
            && (contem(&self.id_hid, "vid_") || contem(&self.id_instancia, "vid_"))
    }

    pub fn identidade(&self) -> Option<Identidade> {
        Identidade::de(&self.id_hid).or_else(|| Identidade::de(&self.id_instancia))
    }

    pub fn vid(&self) -> Option<u16> {
        self.identidade().map(|quem| quem.vid)
    }

    pub fn fora_do_xinput(&self) -> bool {
        self.endereco == 0 && self.por_bluetooth() && !contem(&self.id_hid, MARCA_DO_XINPUT)
    }

    pub fn mesmo_aparelho(&self, outro: &Controle) -> bool {
        if self.endereco != 0 && self.endereco == outro.endereco {
            return true;
        }
        if !self.container.is_empty() && !outro.container.is_empty() {
            if self.container.eq_ignore_ascii_case(&outro.container) {
                return true;
            }
            if self.so_tem_o_slot() {
                return false;
            }
        }
        self.chave() == outro.chave()
    }

    pub fn so_tem_o_slot(&self) -> bool {
        self.endereco == 0 && self.slot_xinput >= 0
    }

    pub fn endereco_bonito(&self) -> Option<String> {
        if self.endereco == 0 {
            return None;
        }
        let b = self.endereco;
        Some(
            (0..6)
                .map(|i| format!("{:02X}", (b >> ((5 - i) * 8)) & 0xFF))
                .collect::<Vec<_>>()
                .join(":"),
        )
    }
}

fn contem(texto: &str, trecho: &str) -> bool {
    texto.to_ascii_lowercase().contains(trecho)
}

fn chave_do_hid(id: &str) -> String {
    if id.is_empty() {
        return "desconhecido".to_string();
    }
    let limpo: String =
        id.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    if limpo.len() <= 40 {
        limpo
    } else {
        limpo[limpo.len() - 40..].to_string()
    }
}

pub fn extrair_endereco(id: &str) -> u64 {
    let bytes: Vec<char> = id.chars().collect();
    let delimitador = |c: char| c == '&' || c == '_';

    for inicio in 0..bytes.len() {
        if !delimitador(bytes[inicio]) {
            continue;
        }
        let fim = inicio + 13;
        if fim >= bytes.len() || !delimitador(bytes[fim]) {
            continue;
        }
        let trecho: String = bytes[inicio + 1..fim].iter().collect();
        if !trecho.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        if let Ok(v) = u64::from_str_radix(&trecho, 16) {
            if v != 0 {
                return v;
            }
        }
    }
    0
}

pub fn descobrir() -> Vec<Controle> {
    descobrir_com(&super::gatt::pareados())
}

pub fn descobrir_com(pareados: &[(u64, String)]) -> Vec<Controle> {
    let achados = gamepads_hid();

    let mut resultado: Vec<Controle> = Vec::new();
    let mut containers_hid: Vec<String> = Vec::new();

    for g in achados {
        let nome = pareados
            .iter()
            .find(|(endereco, _)| *endereco == g.endereco && g.endereco != 0)
            .map(|(_, nome)| nome.clone())
            .unwrap_or_else(|| {
                if g.nome.trim().is_empty() {
                    "Controle".to_string()
                } else {
                    g.nome.clone()
                }
            });

        containers_hid.push(g.container.clone());
        resultado.push(Controle {
            endereco: g.endereco,
            nome,
            id_hid: g.id_hid,
            id_instancia: g.id_instancia,
            container: g.container,
            slot_xinput: -1,
        });
    }

    acrescentar_somente_xinput(&mut resultado, &containers_hid);
    resultado
}

struct GamepadHid {
    id_hid: String,
    id_instancia: String,
    container: String,
    nome: String,
    endereco: u64,
}

fn gamepads_hid() -> Vec<GamepadHid> {
    let usos = [hid::USO_GAMEPAD, hid::USO_JOYSTICK, hid::USO_MULTI_EIXO];
    let mut lista = Vec::new();
    let mut vistos: Vec<String> = Vec::new();

    for uso in usos {
        let Ok(encontrados) = por_uso(uso) else { continue };
        for g in encontrados {
            if vistos.iter().any(|v| v.eq_ignore_ascii_case(&g.id_hid)) {
                continue;
            }
            vistos.push(g.id_hid.clone());
            lista.push(g);
        }
    }
    lista
}

fn por_uso(uso: u16) -> Result<Vec<GamepadHid>> {
    let seletor = HidDevice::GetDeviceSelector(hid::PAGINA_DESKTOP_GENERICO, uso)?;
    let chaves = [pnp::CHAVE_INSTANCIA, pnp::CHAVE_CONTAINER];
    let props: Vec<HSTRING> = chaves.iter().map(|c| HSTRING::from(*c)).collect();
    let achados = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(
        &seletor,
        &IIterable::<HSTRING>::from(props),
    )?
    .join()?;

    let mut saida = Vec::new();
    for info in achados {
        let id = info.Id()?.to_string();
        let propriedades = info.Properties()?;

        saida.push(GamepadHid {
            endereco: extrair_endereco(&id),
            id_instancia: pnp::texto(&propriedades, pnp::CHAVE_INSTANCIA),
            container: pnp::texto(&propriedades, pnp::CHAVE_CONTAINER),
            nome: info.Name()?.to_string(),
            id_hid: id,
        });
    }
    Ok(saida)
}

fn acrescentar_somente_xinput(encontrados: &mut Vec<Controle>, containers_hid: &[String]) {
    let slots = xinput::slots_conectados();
    if slots.is_empty() {
        return;
    }

    let xusb = dispositivos_xusb();

    let somente: Vec<(String, String, String)> = if xusb.is_empty() {
        if !encontrados.is_empty() {
            return;
        }
        slots.iter().map(|_| (String::new(), String::new(), String::new())).collect()
    } else {
        xusb.into_iter()
            .filter(|(container, _, _)| {
                container.is_empty()
                    || !containers_hid.iter().any(|c| c.eq_ignore_ascii_case(container))
            })
            .collect()
    };

    if somente.is_empty() || somente.len() > slots.len() {
        return;
    }

    let meus = &slots[slots.len() - somente.len()..];
    let mut reserva = nomes_disponiveis(encontrados);

    for (i, (container, nome_xusb, instancia)) in somente.into_iter().enumerate() {
        let slot = meus[i];
        encontrados.push(Controle {
            endereco: 0,
            nome: escolher_nome(&nome_xusb, &mut reserva, slot),
            id_hid: String::new(),
            id_instancia: instancia,
            container,
            slot_xinput: slot as i32,
        });
    }
}

fn dispositivos_xusb() -> Vec<(String, String, String)> {
    (|| -> Result<Vec<(String, String, String)>> {
        let seletor = HSTRING::from(format!(
            "System.Devices.InterfaceClassGuid:=\"{GUID_XUSB}\" AND \
             System.Devices.InterfaceEnabled:=System.StructuredQueryType.Boolean#True"
        ));
        let chaves = [pnp::CHAVE_CONTAINER, pnp::CHAVE_INSTANCIA];
        let props: Vec<HSTRING> = chaves.iter().map(|c| HSTRING::from(*c)).collect();
        let achados = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(
            &seletor,
            &IIterable::<HSTRING>::from(props),
        )?
        .join()?;

        let mut saida = Vec::new();
        for info in achados {
            let propriedades = info.Properties()?;
            saida.push((
                pnp::texto(&propriedades, pnp::CHAVE_CONTAINER),
                info.Name()?.to_string(),
                pnp::texto(&propriedades, pnp::CHAVE_INSTANCIA),
            ));
        }
        Ok(saida)
    })()
    .unwrap_or_default()
}

fn nomes_disponiveis(ja_encontrados: &[Controle]) -> Vec<String> {
    let usados: Vec<String> = ja_encontrados.iter().map(|c| c.nome.to_lowercase()).collect();
    pnp::nos_com_bateria()
        .into_iter()
        .map(|no| no.nome)
        .filter(|nome| !nome.trim().is_empty() && !usados.contains(&nome.to_lowercase()))
        .collect()
}

fn escolher_nome(do_xusb: &str, reserva: &mut Vec<String>, slot: u32) -> String {
    if !reserva.is_empty() {
        return reserva.remove(0);
    }
    if !do_xusb.trim().is_empty() {
        return do_xusb.to_string();
    }
    format!("Controle {}", slot + 1)
}

#[cfg(test)]
mod testes {
    use super::*;

    const DUALSENSE_POR_BLUETOOTH: &str = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0ce6#8&2b1c0d3e&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const DUALSENSE_NO_CABO: &str =
        r"\\?\HID#VID_054C&PID_0CE6&MI_03#8&1f2e3d4c&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const XBOX_POR_BLUETOOTH: &str = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}&Dev&VID_045e&PID_0b13&REV_0517&408e2c82242f&IG_00#9&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

    const XBOX_POR_BLUETOOTH_CLASSICO: &str = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002045e_PID&02fd&IG_00#9&2b1c0d3e&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

    fn com_hid(id: &str) -> Controle {
        Controle {
            endereco: extrair_endereco(id),
            id_hid: id.into(),
            slot_xinput: -1,
            ..Default::default()
        }
    }

    #[test]
    fn dualsense_por_bluetooth_classico_nao_tem_endereco_mas_esta_no_radio() {
        let controle = com_hid(DUALSENSE_POR_BLUETOOTH);
        assert_eq!(controle.endereco, 0);
        assert!(controle.por_bluetooth());
        assert!(controle.fora_do_xinput());
        assert!(!controle.por_usb());
    }

    #[test]
    fn o_mesmo_controle_no_fio_se_declara_por_usb() {
        let controle = com_hid(DUALSENSE_NO_CABO);
        assert!(controle.por_usb());
        assert!(!controle.por_bluetooth());
    }

    #[test]
    fn xbox_por_bluetooth_traz_o_endereco() {
        let controle = com_hid(XBOX_POR_BLUETOOTH);
        assert_eq!(controle.endereco, 0x408e2c82242f);
        assert!(controle.por_bluetooth());
        assert!(!controle.fora_do_xinput());
        assert!(!controle.por_usb());
    }

    #[test]
    fn xbox_por_bluetooth_classico_continua_visivel_ao_xinput() {
        let controle = com_hid(XBOX_POR_BLUETOOTH_CLASSICO);
        assert_eq!(controle.endereco, 0);
        assert!(controle.por_bluetooth());
        assert!(!controle.fora_do_xinput());
    }

    #[test]
    fn a_mesma_interface_hid_e_o_mesmo_controle_ainda_que_o_container_mude() {
        let com_container = |container: &str| Controle {
            container: container.into(),
            ..com_hid(DUALSENSE_NO_CABO)
        };
        assert!(com_container("a").mesmo_aparelho(&com_container("b")));
    }

    #[test]
    fn com_container_dos_dois_lados_o_slot_nao_decide() {
        let no_slot = |container: &str, slot_xinput| Controle {
            container: container.into(),
            slot_xinput,
            ..Default::default()
        };
        assert!(!no_slot("a", 0).mesmo_aparelho(&no_slot("b", 0)));
        assert!(no_slot("a", 0).mesmo_aparelho(&no_slot("A", 1)));
        assert!(no_slot("a", 0).mesmo_aparelho(&no_slot("", 0)));
        assert!(!no_slot("", 0).mesmo_aparelho(&no_slot("", 1)));
    }
}
