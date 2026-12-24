use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use windows::core::{IInspectable, HSTRING};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Devices::HumanInterfaceDevice::HidDevice;
use windows::Foundation::TypedEventHandler;

use super::{descoberta, hid};

static DEPOIS_DA_ENUMERACAO: AtomicUsize = AtomicUsize::new(0);

pub fn avisos_depois_da_enumeracao() -> usize {
    DEPOIS_DA_ENUMERACAO.load(Ordering::Relaxed)
}

#[derive(Clone)]
struct Aviso {
    canal: Sender<()>,
    enumerou: Arc<AtomicBool>,
}

impl Aviso {
    fn dar(&self) {
        if self.enumerou.load(Ordering::Relaxed) {
            DEPOIS_DA_ENUMERACAO.fetch_add(1, Ordering::Relaxed);
        }
        let _ = self.canal.send(());
    }
}

pub struct Vigia {
    observadores: Vec<DeviceWatcher>,
}

impl Vigia {
    pub fn quantos(&self) -> usize {
        self.observadores.len()
    }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        for observador in &self.observadores {
            let _ = observador.Stop();
        }
    }
}

pub fn observar(canal: Sender<()>) -> Vigia {
    let mut observadores = Vec::new();

    for seletor in seletores() {
        let Ok(observador) = DeviceInformation::CreateWatcherAqsFilter(&seletor) else {
            continue;
        };

        let aviso = Aviso { canal: canal.clone(), enumerou: Arc::new(AtomicBool::new(false)) };

        let entrou = aviso.clone();
        let _ = observador.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
            move |_, _| {
                entrou.dar();
                Ok(())
            },
        ));

        let saiu = aviso.clone();
        let _ = observador.Removed(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, _| {
                saiu.dar();
                Ok(())
            }),
        );

        let mudou = aviso.clone();
        let _ = observador.Updated(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, _| {
                mudou.dar();
                Ok(())
            }),
        );

        let _ = observador.EnumerationCompleted(
            &TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
                aviso.enumerou.store(true, Ordering::Relaxed);
                Ok(())
            }),
        );

        if observador.Start().is_ok() {
            observadores.push(observador);
        }
    }

    Vigia { observadores }
}

fn seletores() -> Vec<HSTRING> {
    let mut lista = Vec::new();

    for uso in [hid::USO_GAMEPAD, hid::USO_JOYSTICK, hid::USO_MULTI_EIXO] {
        if let Ok(seletor) = HidDevice::GetDeviceSelector(hid::PAGINA_DESKTOP_GENERICO, uso) {
            lista.push(seletor);
        }
    }

    lista.push(HSTRING::from(format!(
        "System.Devices.InterfaceClassGuid:=\"{}\" AND \
         System.Devices.InterfaceEnabled:=System.StructuredQueryType.Boolean#True",
        descoberta::GUID_XUSB
    )));

    lista
}
