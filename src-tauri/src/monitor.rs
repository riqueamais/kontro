use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::conhecidos::Conhecidos;
use crate::dispositivo::descoberta::{self, Controle};
use crate::dispositivo::gatt::{self, AvisoGatt, VinculoGatt};
use crate::dispositivo::receptores::consulta::{self, Alvo, Consultor};
use crate::dispositivo::receptores::{self, Carga, Energia, Identidade, Leitor, Motivo};
use crate::dispositivo::vigia::{self, Vigia};
use crate::dispositivo::xinput::{self, Alimentacao};
use crate::dispositivo::{gaming, hid, pnp};
use crate::historico::{Amostra, History};
use crate::jogo;
use crate::modelo::{Bruto, EstadoDoControle, Leitura, Precisao, Via};
use crate::tela::Tela;
use crate::tempo;

const INTERVALO_SEM_BLUETOOTH_MS: i64 = 20_000;

const VALIDADE_DO_LEITOR_MS: i64 = INTERVALO_SEM_BLUETOOTH_MS * 3 + 5_000;

const VID_DA_MICROSOFT: u16 = 0x045e;

pub(crate) const ESPERA_DE_CONFIRMACAO_MS: i64 = 12_000;

const INTERVALO_DE_DESCOBERTA_MS: i64 = 15_000;

const DESCANSO_DA_DESCOBERTA_MS: i64 = 600;

const VALIDADE_DOS_PAREADOS_MS: i64 = 60_000;

const INTERVALO_DE_GRAVACAO_MS: i64 = 30_000;
const ESPERA_ENTRE_VINCULOS_MS: i64 = 5_000;

const SILENCIO_SEM_NOTIFICACAO_MS: i64 = 5 * 60_000;

const SILENCIO_COM_NOTIFICACAO_MS: i64 = 30 * 60_000;

const FOLGA_DA_LIGACAO_MS: i64 = 60_000;

const PARADA_QUE_E_SUSPENSAO_MS: i64 = 60_000;

const RECUO_QUE_E_ACERTO_DE_RELOGIO_MS: i64 = 5_000;

#[derive(Debug, Clone)]
pub struct Panorama {
    pub principal: EstadoDoControle,
    pub todos: Vec<EstadoDoControle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Salto {
    Nenhum,
    Frente { parou_em: i64 },
    Tras,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ligacao {
    via: Via,
    incerta: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origem {
    Escuta,
    Consulta,
}

impl Origem {
    fn validade(self) -> i64 {
        match self {
            Origem::Escuta => VALIDADE_DO_LEITOR_MS,
            Origem::Consulta => consulta::VALIDADE_MS,
        }
    }

    fn atual_por(self) -> i64 {
        match self {
            Origem::Escuta => INTERVALO_SEM_BLUETOOTH_MS * 2,
            Origem::Consulta => consulta::ATUAL_POR_MS,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Resposta {
    carga: Carga,
    em: i64,
    origem: Origem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CargaAchada {
    leitura: Leitura,
    em: i64,
    incerta: bool,
}

#[derive(Debug, Default, Clone)]
struct Registro {
    percentual: Option<i32>,
    nivel: Option<i32>,
    precisao: Precisao,
    em: Option<i64>,
    tentativa: Option<i64>,
    provisorio: bool,
    incerto: bool,
    via: Via,
    via_desde: i64,
    resposta: Option<Resposta>,
    receptor_vazio_em: Option<i64>,
}

impl Registro {
    fn vez_de_ler(&self, agora: i64) -> bool {
        self.tentativa.map_or(true, |t| agora - t >= INTERVALO_SEM_BLUETOOTH_MS)
    }

    fn guardar_resposta(&mut self, carga: Carga, agora: i64, origem: Origem) {
        let energia = carga.energia.depois_de(self.energia(agora));
        self.resposta = Some(Resposta { carga: Carga { energia, ..carga }, em: agora, origem });
    }

    fn receber_consulta(&mut self, resultado: Result<Carga, Motivo>, agora: i64) {
        match resultado {
            Ok(carga) => {
                self.guardar_resposta(carga, agora, Origem::Consulta);
                self.receptor_vazio_em = None;
                self.tentativa = None;
            }
            Err(Motivo::ControleDesligado) => {
                self.resposta = None;
                self.receptor_vazio_em = Some(agora);
            }
            Err(_) => {}
        }
    }

    fn largar_resposta(&mut self) {
        self.resposta = None;
        self.receptor_vazio_em = None;
    }

    fn receptor_vazio(&self, agora: i64) -> bool {
        self.receptor_vazio_em
            .is_some_and(|em| (0..Origem::Consulta.validade()).contains(&(agora - em)))
    }

    fn resposta_valida(&self, agora: i64) -> Option<Resposta> {
        self.resposta.filter(|r| (0..r.origem.validade()).contains(&(agora - r.em)))
    }

    fn energia(&self, agora: i64) -> Option<Energia> {
        self.resposta_valida(agora).map(|r| r.carga.energia)
    }

    fn consulta_em_dia(&self, agora: i64) -> bool {
        self.resposta_valida(agora).is_some_and(|r| r.origem == Origem::Consulta)
    }

    fn respondeu_sem_numero(&self, agora: i64) -> bool {
        self.precisao == Precisao::Exata
            && self.resposta_valida(agora).is_some_and(|r| !r.carga.leitura.tem())
    }

    fn carga_ouvida_agora(&self, agora: i64) -> Option<Leitura> {
        self.resposta.filter(|r| r.em == agora).map(|r| r.carga.leitura)
    }
}

pub struct Monitor {
    conhecidos: Conhecidos,
    historico: History,
    leituras: HashMap<String, Registro>,
    consultor: Consultor,

    vinculo: Option<VinculoGatt>,
    envio: Sender<AvisoGatt>,
    recebimento: Receiver<AvisoGatt>,

    _vigia: Vigia,
    avisos_do_vigia: Receiver<()>,

    ultima_descoberta: i64,
    mexeram: bool,
    presentes: Vec<Controle>,
    pareados: Vec<(u64, String)>,
    pareados_em: i64,

    em_observacao: Option<(String, i32, i64, Via)>,
    conectado_desde: Option<i64>,
    ultima_noticia: i64,
    tentativas_de_vinculo: HashMap<u64, i64>,

    ultimo_ciclo: Option<i64>,
    retomou: bool,
    ultima_gravacao: i64,

    fixado: String,
    trocas_de_chave: Vec<(String, String)>,

    ultimos: Vec<EstadoDoControle>,

    nomes: HashMap<PathBuf, String>,
    tela: Tela,
}

impl Monitor {
    pub fn novo() -> Self {
        let conhecidos = Conhecidos::carregar();
        let historico = History::carregar();
        let (envio, recebimento) = mpsc::channel();
        let (aviso, avisos_do_vigia) = mpsc::channel();
        let agora = tempo::agora();

        let mut leituras = HashMap::new();
        for salvo in conhecidos.itens() {
            let chave = salvo.como_controle().chave();
            if let Some(ultimo) = historico.ultimo(&chave) {
                leituras.insert(chave, leitura_guardada(ultimo, agora));
            }
        }

        Monitor {
            conhecidos,
            historico,
            leituras,
            consultor: Consultor::novo(),
            vinculo: None,
            envio,
            recebimento,
            _vigia: vigia::observar(aviso),
            avisos_do_vigia,
            ultima_descoberta: 0,
            mexeram: false,
            presentes: Vec::new(),
            pareados: Vec::new(),
            pareados_em: 0,
            em_observacao: None,
            conectado_desde: None,
            ultima_noticia: 0,
            tentativas_de_vinculo: HashMap::new(),
            ultimo_ciclo: None,
            retomou: false,
            ultima_gravacao: agora,
            fixado: String::new(),
            trocas_de_chave: Vec::new(),
            ultimos: Vec::new(),
            nomes: HashMap::new(),
            tela: Tela::Livre,
        }
    }

    pub fn tela_cheia(&self) -> bool {
        self.tela.conta_como_jogo()
    }

    fn jogo_em_foco(&mut self) -> Option<jogo::Jogo> {
        let caminho = jogo::executavel_em_foco()?;
        if jogo::ignorado(&caminho) {
            return None;
        }
        let nome =
            self.nomes.entry(caminho.clone()).or_insert_with(|| jogo::batizar(&caminho)).clone();
        Some(jogo::Jogo { caminho, nome })
    }

    pub fn ciclo(&mut self) -> Option<Panorama> {
        let agora = tempo::agora();
        self.tela = Tela::atual();

        self.acertar_o_relogio(agora);
        self.talvez_descobrir(agora);

        while let Ok(aviso) = self.recebimento.try_recv() {
            let AvisoGatt::Carga { endereco, percentual } = aviso;
            let chave = format!("{endereco:012x}");
            self.ultima_noticia = agora;
            self.gravar(&chave, percentual, agora, false, Via::Bluetooth);
        }

        let controles: Vec<Controle> =
            self.conhecidos.itens().iter().map(|c| c.como_controle()).collect();

        for controle in &controles {
            self.ouvir(controle, agora);
        }
        for (chave, resultado) in self.consultor.recolher(agora) {
            if let Some(registro) = self.leituras.get_mut(&chave) {
                registro.receber_consulta(resultado, agora);
            }
        }
        let ligacoes: Vec<Ligacao> = controles.iter().map(|c| self.ligacao_do(c, agora)).collect();
        let modos: Vec<Via> = ligacoes.iter().map(|l| l.via).collect();

        if !self.retomou {
            self.retomou = true;
            for (controle, ligacao) in controles.iter().zip(&ligacoes) {
                let chave = controle.chave();
                let antes = self.historico.ultimo(&chave).and_then(|a| a.via);
                let consultado = quem_consultar(&self.presentes, controle).is_some();
                let via = via_para_retomar(*ligacao, consultado, antes);
                self.historico.retomar(&chave, agora, via);
            }
        }
        for (controle, modo) in controles.iter().zip(&modos) {
            self.marcar_via(&controle.chave(), *modo, agora);
        }

        let no_radio: Vec<&Controle> = controles
            .iter()
            .zip(&modos)
            .filter(|(c, modo)| **modo == Via::Bluetooth && c.endereco != 0)
            .map(|(c, _)| c)
            .collect();
        self.cuidar_do_vinculo(&no_radio, agora);

        let mut estados = Vec::with_capacity(controles.len().max(1));
        for (controle, ligacao) in controles.iter().zip(ligacoes) {
            let modo = ligacao.via;
            if modo != Via::Desligado {
                if !self.tem_o_vinculo(controle) {
                    self.ler_sem_bluetooth(controle, modo, agora);
                }
                self.historico.anotar_visto(&controle.chave(), agora);
            }
            estados.push(self.montar_um(controle, ligacao, agora));
        }

        if self.tela_cheia() && estados.iter().any(|e| e.via != Via::Desligado) {
            if let Some(jogo) = self.jogo_em_foco() {
                self.historico.anotar_jogo(agora, &jogo);
                self.historico.anotar_tela(self.tela.bruto());
            }
        }

        if estados.is_empty() {
            estados.push(self.montar_vazio());
        }

        self.talvez_salvar(agora);

        let principal = escolher_principal(&estados, &self.fixado)
            .cloned()
            .unwrap_or_else(|| self.montar_vazio());
        let panorama = Panorama { principal, todos: estados };

        let mudou = self.ultimos.len() != panorama.todos.len()
            || panorama.todos.iter().zip(&self.ultimos).any(|(a, b)| !a.igual_a(b));

        self.ultimos = panorama.todos.clone();
        self.ultimo_ciclo = Some(tempo::agora());
        mudou.then_some(panorama)
    }

    pub fn fixar(&mut self, chave: &str) {
        if self.fixado != chave {
            self.fixado = chave.to_string();
            self.ultimos.clear();
        }
    }

    pub fn tomar_trocas_de_chave(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.trocas_de_chave)
    }

    fn acertar_o_relogio(&mut self, agora: i64) {
        match salto(self.ultimo_ciclo, agora) {
            Salto::Nenhum => return,
            Salto::Frente { parou_em } => {
                while self.recebimento.try_recv().is_ok() {}
                for (chave, registro) in &mut self.leituras {
                    if registro.via == Via::Desligado {
                        continue;
                    }
                    self.historico.encerrar(chave, parou_em);
                    registro.via = Via::Desligado;
                    registro.via_desde = parou_em;
                    registro.resposta = None;
                }
                self.soltar_vinculo();
            }
            Salto::Tras => {
                for registro in self.leituras.values_mut() {
                    registro.em = registro.em.map(|em| em.min(agora));
                    registro.via_desde = registro.via_desde.min(agora);
                    registro.resposta =
                        registro.resposta.map(|r| Resposta { em: r.em.min(agora), ..r });
                }
                self.conectado_desde = self.conectado_desde.map(|desde| desde.min(agora));
                self.ultima_noticia = self.ultima_noticia.min(agora);
                if let Some((_, _, quando, _)) = &mut self.em_observacao {
                    *quando = agora.min(*quando);
                }
            }
        }

        self.ultima_descoberta = 0;
        self.pareados_em = 0;
        self.ultima_gravacao = 0;
        self.tentativas_de_vinculo.clear();
        self.consultor.recomecar();
        for registro in self.leituras.values_mut() {
            registro.tentativa = None;
            registro.receptor_vazio_em = None;
        }
    }

    fn ouvir(&mut self, controle: &Controle, agora: i64) {
        let chave = controle.chave();
        if self.tem_o_vinculo(controle) {
            self.consultor.largar(&chave);
            return;
        }
        if quem_escutar(&self.presentes, controle).is_some() {
            self.consultor.largar(&chave);
            self.escutar(controle, agora);
            return;
        }
        let registro = self.leituras.entry(chave.clone()).or_default();
        let Some(alvo) = quem_consultar(&self.presentes, controle) else {
            self.consultor.largar(&chave);
            registro.largar_resposta();
            return;
        };
        if self.consultor.acompanhar(&chave, alvo, agora) {
            registro.largar_resposta();
        }
    }

    fn escutar(&mut self, controle: &Controle, agora: i64) {
        let chave = controle.chave();
        let Some((leitor, pid, presente)) = quem_escutar(&self.presentes, controle) else {
            return;
        };
        let registro = self.leituras.entry(chave).or_default();
        if !registro.vez_de_ler(agora) {
            return;
        }
        let exame = receptores::escutar(leitor, pid, &presente.id_hid, presente.por_bluetooth());
        if let Ok(carga) = exame.resultado {
            registro.guardar_resposta(carga, agora, Origem::Escuta);
        }
    }

    fn ligacao_do(&self, controle: &Controle, agora: i64) -> Ligacao {
        let registro = self.leituras.get(&controle.chave());
        let energia = registro.and_then(|r| r.energia(agora));
        let receptor_vazio = registro.is_some_and(|r| r.receptor_vazio(agora));
        let mut incerta = false;
        let presenca = presenca_de(&self.presentes, controle);
        let endereco = controle.endereco;
        let via = modo_de(
            presenca,
            || endereco != 0 && gatt::conectado(endereco),
            |presente| {
                let alimentacao = match u32::try_from(presente.slot_xinput) {
                    Ok(slot) => xinput::alimentacao_do_slot(slot),
                    Err(_) => xinput::alimentacao(),
                };
                let sozinho = self.so_um_sem_bluetooth();
                let da_microsoft = presente.vid() == Some(VID_DA_MICROSOFT);
                let ligacao = ligacao_sem_bluetooth(
                    receptor_vazio,
                    energia,
                    via_sem_bluetooth(alimentacao, sozinho, presente.por_usb()),
                    da_microsoft && alimentacao.algum_no_cabo,
                );
                incerta = ligacao.incerta;
                ligacao.via
            },
        );
        Ligacao { via, incerta }
    }

    fn so_um_sem_bluetooth(&self) -> bool {
        um_aparelho_so(self.presentes.iter().filter(|p| !p.por_bluetooth())).is_some()
    }

    fn tem_o_vinculo(&self, controle: &Controle) -> bool {
        controle.endereco != 0
            && self.vinculo.as_ref().is_some_and(|v| v.endereco() == controle.endereco)
    }

    fn cuidar_do_vinculo(&mut self, no_radio: &[&Controle], agora: i64) {
        if !no_radio.iter().any(|c| self.tem_o_vinculo(c)) {
            self.soltar_vinculo();
            for controle in no_radio {
                if self.abrir_vinculo(controle, agora) {
                    break;
                }
            }
        }

        let calado = self
            .vinculo
            .as_ref()
            .is_some_and(|v| silencio_pede_releitura(v.notifica(), agora - self.ultima_noticia));
        if calado {
            self.reler_vinculo(agora);
        }
        self.confirmar_em_observacao(agora);
    }

    fn talvez_descobrir(&mut self, agora: i64) {
        self.mexeram |= self.avisos_do_vigia.try_iter().count() > 0;
        let desde = agora - self.ultima_descoberta;

        if desde > INTERVALO_DE_DESCOBERTA_MS || (self.mexeram && desde > DESCANSO_DA_DESCOBERTA_MS)
        {
            self.descobrir(agora);
        }
    }

    fn descobrir(&mut self, agora: i64) {
        self.ultima_descoberta = agora;
        self.mexeram = false;

        let renovou = agora - self.pareados_em > VALIDADE_DOS_PAREADOS_MS;
        if renovou {
            self.renovar_pareados(agora);
        }

        let mut achados = descoberta::descobrir_com(&self.pareados);

        if !renovou && achados.iter().any(|c| c.endereco != 0 && !self.tem_nome(c.endereco)) {
            self.renovar_pareados(agora);
            achados = descoberta::descobrir_com(&self.pareados);
        }

        if !achados.is_empty() {
            let trocas = self.conhecidos.fundir(&achados);
            self.seguir_trocas(trocas);
        }
        self.presentes = achados;
    }

    fn seguir_trocas(&mut self, trocas: Vec<(String, String)>) {
        if trocas.is_empty() {
            return;
        }
        self.historico.trocar_chaves(&trocas);
        trocar_chaves_das_leituras(&mut self.leituras, &trocas);
        self.consultor.trocar_chaves(&trocas);
        self.trocas_de_chave.extend(trocas);
    }

    fn renovar_pareados(&mut self, agora: i64) {
        self.pareados_em = agora;
        self.pareados = gatt::pareados();
    }

    fn tem_nome(&self, endereco: u64) -> bool {
        self.pareados.iter().any(|(e, _)| *e == endereco)
    }

    fn abrir_vinculo(&mut self, controle: &Controle, agora: i64) -> bool {
        let tentou_ha_pouco = self
            .tentativas_de_vinculo
            .get(&controle.endereco)
            .is_some_and(|quando| agora - quando < ESPERA_ENTRE_VINCULOS_MS);
        if tentou_ha_pouco {
            return false;
        }
        self.tentativas_de_vinculo.insert(controle.endereco, agora);

        let Ok((vinculo, inicial)) = gatt::abrir(controle.endereco, self.envio.clone()) else {
            return false;
        };
        self.vinculo = Some(vinculo);
        self.conectado_desde = Some(agora);
        self.ultima_noticia = agora;

        if let Some(pct) = inicial {
            self.gravar(&controle.chave(), pct, agora, true, Via::Bluetooth);
        }
        true
    }

    fn reler_vinculo(&mut self, agora: i64) {
        let Some(vinculo) = &self.vinculo else { return };
        let chave = format!("{:012x}", vinculo.endereco());
        match gatt::reler(vinculo) {
            Some(pct) => {
                self.ultima_noticia = agora;
                self.gravar(&chave, pct, agora, false, Via::Bluetooth);
            }
            None => self.soltar_vinculo(),
        }
    }

    fn soltar_vinculo(&mut self) {
        self.vinculo = None;
        self.conectado_desde = None;
        self.em_observacao = None;
    }

    fn gravar(&mut self, chave: &str, percentual: i32, agora: i64, provisorio: bool, via: Via) {
        if !(0..=100).contains(&percentual) {
            return;
        }
        let registro = self.leituras.entry(chave.to_string()).or_default();

        if provisorio {
            self.em_observacao = Some((chave.to_string(), percentual, agora, via));

            if registro.precisao == Precisao::Exata && registro.percentual.is_some() {
                return;
            }
            registro.percentual = Some(percentual);
            registro.nivel = None;
            registro.precisao = Precisao::Exata;
            registro.em = Some(agora);
            registro.provisorio = true;
            registro.incerto = false;
            return;
        }

        self.em_observacao = None;
        registro.percentual = Some(percentual);
        registro.nivel = None;
        registro.precisao = Precisao::Exata;
        registro.em = Some(agora);
        registro.provisorio = false;
        registro.incerto = false;
        self.historico.adicionar(chave, percentual, agora, via);
    }

    fn confirmar_em_observacao(&mut self, agora: i64) {
        let Some((chave, percentual, quando, via)) = self.em_observacao.clone() else { return };
        if agora - quando < ESPERA_DE_CONFIRMACAO_MS {
            return;
        }
        self.gravar(&chave, percentual, agora, false, via);
    }

    fn ler_sem_bluetooth(&mut self, controle: &Controle, modo: Via, agora: i64) {
        let chave = controle.chave();
        {
            let registro = self.leituras.entry(chave.clone()).or_default();
            if !registro.vez_de_ler(agora) {
                return;
            }
            registro.tentativa = Some(agora);
        }

        let anterior = self.leituras.get(&chave).cloned().unwrap_or_default();

        let perguntado = self.perguntado(controle);
        let Some(achada) = achar_carga(&anterior, perguntado, agora, || {
            self.procurar_carga(controle, &anterior, modo, agora)
        }) else {
            return;
        };
        let CargaAchada { leitura, em, incerta } = achada;

        let registro = self.leituras.entry(chave.clone()).or_default();
        if leitura.precisao == Precisao::Aproximada
            && registro.precisao == Precisao::Exata
            && (controle.endereco != 0 || registro.energia(agora).is_some())
        {
            return;
        }

        registro.em = Some(em);
        registro.precisao = leitura.precisao;
        registro.provisorio = false;
        registro.incerto = incerta;

        if leitura.precisao == Precisao::Exata {
            registro.percentual = Some(leitura.valor);
            registro.nivel = None;
            if !incerta {
                self.historico.adicionar(&chave, leitura.valor, em, modo);
            }
        } else {
            registro.nivel = Some(leitura.valor);
            registro.percentual = None;
        }
    }

    fn perguntado(&self, controle: &Controle) -> bool {
        quem_escutar(&self.presentes, controle).is_none()
            && pode_responder(
                quem_consultar(&self.presentes, controle).as_ref(),
                self.consultor.falha(&controle.chave()),
            )
    }

    fn procurar_carga(
        &self,
        controle: &Controle,
        anterior: &Registro,
        modo: Via,
        agora: i64,
    ) -> Option<CargaAchada> {
        let de_agora = |leitura| Some(CargaAchada { leitura, em: agora, incerta: false });
        let guardada = |carga: pnp::CargaGuardada| {
            let valor = aceitar_guardada(&carga, anterior)?;
            Some(CargaAchada {
                leitura: Leitura::exata(valor),
                em: carga.medido_em.map_or(agora, |m| m.min(agora)),
                incerta: carga.medido_em.is_none(),
            })
        };

        let leitura = hid::ler(&controle.id_hid);
        if leitura.tem() {
            return de_agora(leitura);
        }
        if let Some(leitura) = anterior.carga_ouvida_agora(agora).filter(Leitura::tem) {
            return de_agora(leitura);
        }

        let desta_ligacao = anterior.via_desde - FOLGA_DA_LIGACAO_MS;
        let piso = Some(anterior.em.map_or(desta_ligacao, |em| em.max(desta_ligacao)));
        let nos = pnp::nos_com_bateria();
        if let Some(achada) =
            pnp::por_instancia(&nos, &controle.id_instancia, piso).and_then(guardada)
        {
            return Some(achada);
        }
        let do_slot = u32::try_from(controle.slot_xinput).ok().and_then(xinput::carga_do_slot);
        let do_xinput = do_slot.or_else(|| {
            pode_ser_o_unico_slot(&self.presentes, controle, modo)
                .then(xinput::carga_do_unico_slot)
                .flatten()
        });
        if let Some(nivel) = do_xinput {
            return de_agora(Leitura::degrau(nivel));
        }
        pnp::por_container(&nos, &controle.container, piso).and_then(guardada)
    }

    fn marcar_via(&mut self, chave: &str, modo: Via, agora: i64) {
        let registro = self.leituras.entry(chave.to_string()).or_default();
        if registro.via_desde == 0 {
            registro.via_desde = agora;
        }
        if registro.via == modo {
            return;
        }
        let terminou = encerra_a_sessao(registro.via, modo);
        let ultimo = registro.percentual.filter(|_| registro.precisao == Precisao::Exata);
        registro.via = modo;
        registro.via_desde = agora;

        if let (true, Some(percentual)) = (terminou, ultimo) {
            self.historico.marcar_desligado(chave, percentual, agora);
        }
    }

    fn talvez_salvar(&mut self, agora: i64) {
        if !self.historico.precisa_salvar() {
            return;
        }
        if agora - self.ultima_gravacao < INTERVALO_DE_GRAVACAO_MS {
            return;
        }
        self.ultima_gravacao = agora;
        self.historico.salvar();
    }

    fn montar_vazio(&self) -> EstadoDoControle {
        EstadoDoControle::montar(Bruto {
            leitura_antiga: true,
            nome: "Nenhum controle pareado".to_string(),
            chave: "wired".to_string(),
            ..Default::default()
        })
    }

    fn montar_um(&self, controle: &Controle, ligacao: Ligacao, agora: i64) -> EstadoDoControle {
        let modo = ligacao.via;
        let chave = controle.chave();
        let registro = self.leituras.get(&chave).cloned().unwrap_or_default();

        let desta_ligacao = if self.tem_o_vinculo(controle) {
            self.conectado_desde.unwrap_or(agora)
        } else {
            registro.via_desde - FOLGA_DA_LIGACAO_MS
        };
        let no_radio = modo == Via::Bluetooth && controle.endereco != 0;
        let ao_vivo = ao_vivo(&registro, no_radio.then_some(desta_ligacao), agora);

        let identidade = presenca_de(&self.presentes, controle).and_then(Controle::identidade);
        let falha = self.consultor.falha(&chave);

        EstadoDoControle::montar(Bruto {
            via: modo,
            cabo_incerto: ligacao.incerta,
            tem_leitor: self.perguntado(controle)
                || quem_escutar(&self.presentes, controle).is_some(),
            guia: identidade.and_then(|quem| receptores::guias::para(quem, modo, falha)),
            percentual: registro.percentual,
            precisao: registro.precisao,
            nivel: registro.nivel,
            lido_em: registro.em,
            carregando: modo == Via::Cabo
                && match registro.energia(agora) {
                    Some(energia) => energia == Energia::Carregando,
                    None => self.so_um_sem_bluetooth() && gaming::carregando(),
                },
            leitura_antiga: !ao_vivo,
            nome: controle.nome.clone(),
            endereco: controle.endereco_bonito(),
            chave: chave.clone(),
            quantos_conhecidos: self.conhecidos.quantidade(),
            autonomia: self.autonomia(&chave, &registro, modo),
            autonomia_minutos: self.autonomia_minutos(&chave, &registro, modo),
            consumo_por_hora: match modo {
                Via::Desligado | Via::Cabo => None,
                _ => self.historico.consumo_por_hora(&chave),
            },
            procurando: false,
        })
    }

    fn autonomia_minutos(&self, chave: &str, registro: &Registro, modo: Via) -> Option<i64> {
        if modo == Via::Desligado || modo == Via::Cabo {
            return None;
        }
        let percentual = registro.percentual.filter(|_| registro.precisao == Precisao::Exata)?;
        self.historico.autonomia_em_minutos(chave, percentual)
    }

    fn autonomia(&self, chave: &str, registro: &Registro, modo: Via) -> Option<String> {
        if modo == Via::Desligado || modo == Via::Cabo {
            return None;
        }
        let percentual = registro.percentual.filter(|_| registro.precisao == Precisao::Exata)?;

        if let Some(minutos) = self.historico.autonomia_em_minutos(chave, percentual) {
            return Some(crate::modelo::descrever_autonomia(minutos));
        }
        if let Some(taxa) = self.historico.consumo_por_hora(chave) {
            return Some(format!("consumo de {taxa:.1} %/h").replace('.', ","));
        }
        Some("medindo o consumo".to_string())
    }

    pub fn ler_agora(&mut self) {
        let agora = tempo::agora();

        self.pareados_em = 0;
        self.descobrir(agora);

        for registro in self.leituras.values_mut() {
            registro.tentativa = None;
        }
        self.consultor.antecipar();

        self.reler_vinculo(agora);
        self.tentativas_de_vinculo.clear();

        self.ultimos.clear();
    }

    pub fn renomear(&mut self, chave: &str, nome: &str) {
        if self.conhecidos.renomear(chave, nome) {
            self.ultimos.clear();
        }
    }

    pub fn esquecer(&mut self, chave: &str) {
        if !self.conhecidos.esquecer(chave) {
            return;
        }
        self.historico.esquecer(chave);
        self.leituras.remove(chave);
        self.consultor.largar(chave);
        self.presentes.retain(|p| p.chave() != chave);

        if self.vinculo.as_ref().map(|v| format!("{:012x}", v.endereco()))
            == Some(chave.to_string())
        {
            self.soltar_vinculo();
        }
        self.ultimos.clear();
    }

    pub fn historico(&self) -> &History {
        &self.historico
    }

    pub fn salvar(&mut self) {
        self.historico.salvar();
        self.conhecidos.salvar();
    }
}

fn leitura_guardada(ultimo: Amostra, agora: i64) -> Registro {
    Registro {
        percentual: Some(ultimo.p),
        precisao: Precisao::Exata,
        em: Some(ultimo.t).filter(|t| *t <= agora),
        via_desde: agora,
        ..Default::default()
    }
}

fn salto(ultimo_ciclo: Option<i64>, agora: i64) -> Salto {
    let Some(ultimo) = ultimo_ciclo else { return Salto::Nenhum };
    if agora - ultimo > PARADA_QUE_E_SUSPENSAO_MS {
        Salto::Frente { parou_em: ultimo }
    } else if ultimo - agora > RECUO_QUE_E_ACERTO_DE_RELOGIO_MS {
        Salto::Tras
    } else {
        Salto::Nenhum
    }
}

fn modo_de(
    presenca: Option<&Controle>,
    responde_no_gatt: impl FnOnce() -> bool,
    fora_do_radio: impl FnOnce(&Controle) -> Via,
) -> Via {
    let Some(presenca) = presenca else { return Via::Desligado };
    if presenca.por_bluetooth() || responde_no_gatt() {
        return Via::Bluetooth;
    }
    fora_do_radio(presenca)
}

fn via_sem_bluetooth(alimentacao: Alimentacao, sozinho: bool, por_usb: bool) -> Via {
    let no_cabo = match (alimentacao.algum_no_cabo, alimentacao.algum_na_bateria) {
        (true, true) => sozinho,
        (true, false) => true,
        (false, true) => false,
        (false, false) => por_usb,
    };
    if no_cabo {
        Via::Cabo
    } else {
        Via::SemFio
    }
}

fn ligacao_sem_bluetooth(
    receptor_vazio: bool,
    energia: Option<Energia>,
    palpite: Via,
    confirmado: bool,
) -> Ligacao {
    if receptor_vazio {
        return Ligacao { via: Via::Desligado, incerta: false };
    }
    match energia {
        Some(Energia::NaBateria) => Ligacao { via: Via::SemFio, incerta: false },
        Some(Energia::Carregando | Energia::NoCabo) => Ligacao { via: Via::Cabo, incerta: false },
        Some(Energia::Indefinida) | None => {
            Ligacao { via: palpite, incerta: palpite == Via::Cabo && !confirmado }
        }
    }
}

fn quem_escutar<'a>(
    presentes: &'a [Controle],
    controle: &Controle,
) -> Option<(&'static Leitor, u16, &'a Controle)> {
    presentes.iter().filter(|p| p.mesmo_aparelho(controle) && !p.id_hid.is_empty()).find_map(|p| {
        let quem = Identidade::de(&p.id_hid)?;
        Some((quem.leitor()?, quem.pid, p))
    })
}

fn quem_consultar(presentes: &[Controle], controle: &Controle) -> Option<Alvo> {
    let serve = |p: &&Controle| !p.por_bluetooth() && p.identidade().is_some();
    let (presente, quem) = presentes
        .iter()
        .filter(|p| p.mesmo_aparelho(controle))
        .filter(serve)
        .filter_map(|p| Some((p, p.identidade()?)))
        .find(|(_, quem)| quem.modelo_que_responde().is_some())?;
    let iguais = presentes.iter().filter(serve).filter(|p| p.identidade() == Some(quem));
    Some(Alvo::novo(quem, &presente.container, um_aparelho_so(iguais).is_some()))
}

fn pode_responder(alvo: Option<&Alvo>, falha: Option<Motivo>) -> bool {
    alvo.is_some() && falha != Some(Motivo::OutroModelo)
}

fn achar_carga(
    anterior: &Registro,
    perguntado: bool,
    agora: i64,
    procurar: impl FnOnce() -> Option<CargaAchada>,
) -> Option<CargaAchada> {
    if perguntado || anterior.consulta_em_dia(agora) {
        let leitura = anterior.carga_ouvida_agora(agora).filter(Leitura::tem)?;
        return Some(CargaAchada { leitura, em: agora, incerta: false });
    }
    procurar()
}

fn via_para_retomar(ligacao: Ligacao, consultado: bool, antes: Option<Via>) -> Via {
    match antes {
        Some(antes) if ligacao.incerta && consultado => antes,
        _ => ligacao.via,
    }
}

fn pode_ser_o_unico_slot(presentes: &[Controle], controle: &Controle, modo: Via) -> bool {
    let com_slot = presentes.iter().filter(|p| !p.fora_do_xinput());
    modo != Via::Cabo && um_aparelho_so(com_slot).is_some_and(|p| p.mesmo_aparelho(controle))
}

fn um_aparelho_so<'a>(mut presentes: impl Iterator<Item = &'a Controle>) -> Option<&'a Controle> {
    let primeiro = presentes.next()?;
    presentes.all(|p| p.mesmo_aparelho(primeiro)).then_some(primeiro)
}

fn encerra_a_sessao(antes: Via, depois: Via) -> bool {
    match depois {
        Via::Desligado => antes != Via::Desligado,
        Via::Cabo => matches!(antes, Via::Bluetooth | Via::SemFio),
        _ => false,
    }
}

fn silencio_pede_releitura(notifica: bool, silencio: i64) -> bool {
    silencio >= if notifica { SILENCIO_COM_NOTIFICACAO_MS } else { SILENCIO_SEM_NOTIFICACAO_MS }
}

fn ao_vivo(registro: &Registro, ligado_no_radio_desde: Option<i64>, agora: i64) -> bool {
    let Some(em) = registro.em else { return false };
    if registro.provisorio || registro.incerto || registro.respondeu_sem_numero(agora) {
        return false;
    }
    match ligado_no_radio_desde {
        Some(desde) => em >= desde,
        None => agora - em < registro.resposta.map_or(Origem::Escuta, |r| r.origem).atual_por(),
    }
}

fn trocar_chaves_das_leituras(
    leituras: &mut HashMap<String, Registro>,
    trocas: &[(String, String)],
) {
    let tiradas: Vec<_> =
        trocas.iter().map(|(de, para)| (para.clone(), leituras.remove(de))).collect();
    for (para, registro) in tiradas {
        if let Some(registro) = registro {
            leituras.insert(para, registro);
        }
    }
}

fn presenca_de<'a>(presentes: &'a [Controle], controle: &Controle) -> Option<&'a Controle> {
    presentes.iter().find(|p| p.mesmo_aparelho(controle))
}

fn aceitar_guardada(carga: &pnp::CargaGuardada, atual: &Registro) -> Option<i32> {
    if carga.medido_em.is_some() {
        return Some(carga.percentual);
    }
    let temos = atual.percentual.is_some() && atual.precisao == Precisao::Exata;
    (!temos || atual.incerto).then_some(carga.percentual)
}

fn escolher_principal<'a>(
    estados: &'a [EstadoDoControle],
    fixado: &str,
) -> Option<&'a EstadoDoControle> {
    let ligados: Vec<&EstadoDoControle> =
        estados.iter().filter(|e| e.via != Via::Desligado).collect();

    if let Some(escolhido) = ligados.iter().find(|e| e.chave == fixado) {
        return Some(*escolhido);
    }

    let candidatos = if ligados.is_empty() { estados.iter().collect() } else { ligados };

    candidatos.into_iter().min_by_key(|e| {
        let sem_carga = e.preenchimento.is_none();
        (sem_carga || e.leitura_antiga, sem_carga, e.preenchimento.unwrap_or(0))
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn presente(id_hid: &str, container: &str, endereco: u64) -> Controle {
        Controle {
            endereco,
            id_hid: id_hid.into(),
            container: container.into(),
            slot_xinput: -1,
            ..Default::default()
        }
    }

    fn salvo(endereco: u64, container: &str) -> Controle {
        Controle { endereco, container: container.into(), ..Default::default() }
    }

    fn com_hora(percentual: i32) -> Registro {
        Registro {
            percentual: Some(percentual),
            precisao: Precisao::Exata,
            em: Some(1),
            ..Default::default()
        }
    }

    fn estado(chave: &str, preenchimento: Option<i32>, modo: Via) -> EstadoDoControle {
        EstadoDoControle::montar(Bruto {
            via: modo,
            percentual: preenchimento,
            precisao: if preenchimento.is_some() { Precisao::Exata } else { Precisao::Nenhuma },
            nome: chave.into(),
            chave: chave.into(),
            quantos_conhecidos: 1,
            ..Default::default()
        })
    }

    const NO_FIO: &str = "HID#VID_054C&PID_0CE6&MI_03#8";
    const OUTRO_NO_FIO: &str = "HID#VID_054C&PID_0CE6&MI_03#9";
    const XBOX_NO_AR_SEM_ENDERECO: &str =
        "HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002045e_PID&02fd&IG_00#9&1&0&0000#{4d1e55b2}";
    const NO_AR_SEM_ENDERECO: &str =
        "HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0ce6#8&1&0&0000#{4d1e55b2}";

    const SO_CABO: Alimentacao = Alimentacao { algum_no_cabo: true, algum_na_bateria: false };
    const SO_BATERIA: Alimentacao = Alimentacao { algum_no_cabo: false, algum_na_bateria: true };
    const OS_DOIS: Alimentacao = Alimentacao { algum_no_cabo: true, algum_na_bateria: true };
    const NAO_SABE: Alimentacao = Alimentacao { algum_no_cabo: false, algum_na_bateria: false };

    #[test]
    fn desligar_o_controle_nao_e_ligar_no_cabo() {
        assert_eq!(modo_de(None, || false, |_| Via::Cabo), Via::Desligado);
    }

    #[test]
    fn quem_chegou_por_bluetooth_nunca_esta_no_cabo() {
        let p = presente("", "c1", 0x408e2c82242f);
        assert_eq!(modo_de(Some(&p), || false, |_| Via::Cabo), Via::Bluetooth);
    }

    #[test]
    fn a_interface_de_bluetooth_dispensa_perguntar_ao_radio() {
        let p = presente("", "c1", 0x408e2c82242f);
        let modo = modo_de(Some(&p), || panic!("perguntou ao radio sem precisar"), |_| Via::Cabo);
        assert_eq!(modo, Via::Bluetooth);
    }

    #[test]
    fn dualsense_sem_fio_nao_esta_no_cabo() {
        let p = presente(NO_AR_SEM_ENDERECO, "c1", 0);
        assert_eq!(modo_de(Some(&p), || false, |_| Via::Cabo), Via::Bluetooth);
    }

    #[test]
    fn controle_desligado_dispensa_perguntar_ao_radio() {
        let radio = || panic!("perguntou ao radio por um controle que saiu");
        assert_eq!(modo_de(None, radio, |_| Via::Cabo), Via::Desligado);
    }

    #[test]
    fn sem_endereco_na_interface_o_radio_ainda_responde() {
        let p = presente(NO_FIO, "c1", 0);
        assert_eq!(modo_de(Some(&p), || true, |_| Via::Cabo), Via::Bluetooth);
    }

    #[test]
    fn sem_endereco_e_sem_radio_a_palavra_e_do_xinput() {
        for por_usb in [true, false] {
            assert_eq!(via_sem_bluetooth(SO_CABO, true, por_usb), Via::Cabo);
            assert_eq!(via_sem_bluetooth(SO_BATERIA, true, por_usb), Via::SemFio);
        }
    }

    #[test]
    fn sem_resposta_do_xinput_so_o_usb_prova_o_cabo() {
        assert_eq!(via_sem_bluetooth(NAO_SABE, true, true), Via::Cabo);
        assert_eq!(via_sem_bluetooth(NAO_SABE, true, false), Via::SemFio);
    }

    #[test]
    fn sem_quem_confirme_o_cabo_e_so_um_palpite() {
        let palpite = |confirmado| ligacao_sem_bluetooth(false, None, Via::Cabo, confirmado);
        assert_eq!(palpite(false), Ligacao { via: Via::Cabo, incerta: true });
        assert_eq!(palpite(true), Ligacao { via: Via::Cabo, incerta: false });
        assert_eq!(
            ligacao_sem_bluetooth(false, None, Via::SemFio, false),
            Ligacao { via: Via::SemFio, incerta: false }
        );
    }

    #[test]
    fn o_leitor_manda_mais_que_o_xinput_e_o_usb() {
        for palpite in [Via::Cabo, Via::SemFio] {
            let com = |energia| ligacao_sem_bluetooth(false, Some(energia), palpite, false);
            assert_eq!(com(Energia::NaBateria), Ligacao { via: Via::SemFio, incerta: false });
            assert_eq!(com(Energia::Carregando), Ligacao { via: Via::Cabo, incerta: false });
            assert_eq!(com(Energia::NoCabo), Ligacao { via: Via::Cabo, incerta: false });
        }
        let cheio = ligacao_sem_bluetooth(false, Some(Energia::Indefinida), Via::Cabo, false);
        assert_eq!(cheio, Ligacao { via: Via::Cabo, incerta: true });
    }

    fn ouvida(percentual: i32, energia: Energia) -> Carga {
        Carga { leitura: Leitura::exata(percentual), energia }
    }

    #[test]
    fn a_ultima_resposta_do_leitor_segura_a_via_entre_as_leituras() {
        let inicio = 1_000_000;
        let mut registro = Registro::default();
        registro.guardar_resposta(ouvida(60, Energia::NaBateria), inicio, Origem::Escuta);

        let duas_falhas = inicio + INTERVALO_SEM_BLUETOOTH_MS * 3;
        assert_eq!(registro.energia(inicio + 2_000), Some(Energia::NaBateria));
        assert_eq!(registro.energia(duas_falhas), Some(Energia::NaBateria));
        assert_eq!(registro.energia(inicio + VALIDADE_DO_LEITOR_MS), None);
        assert_eq!(registro.energia(inicio - 1), None);
        assert_eq!(registro.carga_ouvida_agora(inicio), Some(Leitura::exata(60)));
        assert_eq!(registro.carga_ouvida_agora(inicio + 2_000), None);
    }

    #[test]
    fn a_carga_cheia_nao_faz_a_via_piscar() {
        let mut registro = Registro::default();
        registro.guardar_resposta(ouvida(99, Energia::Carregando), 1_000, Origem::Escuta);
        registro.guardar_resposta(ouvida(100, Energia::Indefinida), 21_000, Origem::Escuta);
        assert_eq!(registro.energia(21_000), Some(Energia::NoCabo));
        registro.guardar_resposta(ouvida(99, Energia::NaBateria), 41_000, Origem::Escuta);
        assert_eq!(registro.energia(41_000), Some(Energia::NaBateria));
    }

    #[test]
    fn a_escuta_respeita_o_intervalo_de_quem_nao_tem_bluetooth() {
        let leu = Registro { tentativa: Some(100_000), ..Default::default() };
        assert!(Registro::default().vez_de_ler(1));
        assert!(!leu.vez_de_ler(100_000 + INTERVALO_SEM_BLUETOOTH_MS - 1));
        assert!(leu.vez_de_ler(100_000 + INTERVALO_SEM_BLUETOOTH_MS));
    }

    #[test]
    fn so_escuta_interface_presente_com_leitor_conhecido() {
        let salvo = salvo(0, "c1");
        let sem_leitor = presente("HID#VID_2DC8&PID_3106&IG_00#7", "c1", 0);
        let com_leitor = presente("HID#VID_2DC8&PID_6012&MI_00#7", "c1", 0);
        let de_outro = presente(NO_FIO, "c2", 0);
        assert!(quem_escutar(&[sem_leitor.clone(), de_outro], &salvo).is_none());
        let presentes = [sem_leitor, com_leitor];
        let (leitor, pid, _) = quem_escutar(&presentes, &salvo).unwrap();
        assert_eq!((leitor.nome, pid), ("8BitDo", 0x6012));
        assert!(quem_escutar(&[], &salvo).is_none());
    }

    fn consultado(vid_pid: &str, container: &str, slot_xinput: i32) -> Controle {
        Controle {
            id_instancia: format!(r"USB\{vid_pid}&MI_00\7&1"),
            container: container.into(),
            slot_xinput,
            ..Default::default()
        }
    }

    #[test]
    fn o_controle_que_so_aparece_no_xinput_tambem_e_perguntado() {
        let nova = consultado("VID_3537&PID_1098", "c1", 0);
        let quem = Identidade { vid: 0x3537, pid: 0x1098 };
        assert_eq!(
            quem_consultar(std::slice::from_ref(&nova), &salvo(0, "c1")),
            Some(Alvo::novo(quem, "c1", true))
        );
        assert_eq!(quem_consultar(&[], &nova), None);

        let xbox = consultado("VID_045E&PID_028E", "c2", 1);
        assert_eq!(quem_consultar(std::slice::from_ref(&xbox), &xbox), None);
        let no_ar = presente(
            "HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&00023537_PID&1098#8&1#",
            "c3",
            0,
        );
        assert_eq!(quem_consultar(std::slice::from_ref(&no_ar), &no_ar), None);
    }

    #[test]
    fn dois_controles_iguais_nao_contam_como_um() {
        let um = consultado("VID_3537&PID_1098", "", 0);
        let outro = consultado("VID_3537&PID_1098", "", 1);
        let quem = Identidade { vid: 0x3537, pid: 0x1098 };
        let presentes = [um.clone(), outro];
        assert_eq!(quem_consultar(&presentes, &um), Some(Alvo::novo(quem, "", false)));
        assert_eq!(quem_consultar(&presentes[..1], &um), Some(Alvo::novo(quem, "", true)));
    }

    #[test]
    fn entre_uma_consulta_e_outra_a_via_e_a_carga_nao_piscam() {
        let inicio = 1_000_000;
        let mut registro = Registro { tentativa: Some(inicio - 1), ..Default::default() };
        registro.receber_consulta(Ok(ouvida(60, Energia::NaBateria)), inicio);
        assert!(registro.vez_de_ler(inicio), "a resposta entra neste ciclo");
        assert_eq!(registro.carga_ouvida_agora(inicio), Some(Leitura::exata(60)));

        let lido = Registro { em: Some(inicio), ..registro.clone() };
        for segundos in [2, 45, 65, 125] {
            let agora = inicio + segundos * 1_000;
            assert_eq!(registro.energia(agora), Some(Energia::NaBateria), "{segundos} s");
            assert!(ao_vivo(&lido, None, agora), "{segundos} s");
        }
        registro.receber_consulta(Err(Motivo::SemRelatorio), inicio + 60_000);
        registro.receber_consulta(Err(Motivo::NaoEscreveu), inicio + 120_000);
        assert_eq!(registro.energia(inicio + 245_000), Some(Energia::NaBateria));
        assert!(!ao_vivo(&lido, None, inicio + 140_000));
        assert_eq!(registro.energia(inicio + 300_000), None);
    }

    #[test]
    fn enquanto_a_consulta_vale_nenhuma_outra_fonte_troca_a_carga() {
        let mut perguntado = Registro::default();
        assert!(!perguntado.consulta_em_dia(1_000));
        perguntado.receber_consulta(Ok(ouvida(88, Energia::NaBateria)), 1_000);
        assert!(perguntado.consulta_em_dia(1_000 + 240_000));
        assert!(!perguntado.consulta_em_dia(1_000 + consulta::VALIDADE_MS));

        let mut escutado = Registro::default();
        escutado.guardar_resposta(ouvida(88, Energia::NaBateria), 1_000, Origem::Escuta);
        assert!(!escutado.consulta_em_dia(1_000), "quem e escutado segue como antes");
    }

    #[test]
    fn a_carga_de_quem_e_perguntado_so_vem_da_resposta_dele() {
        let nao_procura = || panic!("aceitou a carga que o Windows chuta");
        let cheia = CargaAchada { leitura: Leitura::degrau(3), em: 1_000, incerta: false };

        let antes_da_primeira = Registro { em: Some(1), ..com_hora(15) };
        assert_eq!(achar_carga(&antes_da_primeira, true, 1_000, nao_procura), None);

        let mut respondeu = Registro::default();
        respondeu.receber_consulta(Ok(ouvida(88, Energia::NaBateria)), 1_000);
        let certa = CargaAchada { leitura: Leitura::exata(88), em: 1_000, incerta: false };
        assert_eq!(achar_carga(&respondeu, true, 1_000, nao_procura), Some(certa));
        assert_eq!(achar_carga(&respondeu, true, 21_000, nao_procura), None);
        assert_eq!(achar_carga(&respondeu, false, 21_000, nao_procura), None);
        let vencida = 1_000 + consulta::VALIDADE_MS;
        assert_eq!(achar_carga(&respondeu, true, vencida, nao_procura), None);

        let mut sem_numero = com_hora(15);
        let carregando = Carga { leitura: Leitura::VAZIA, energia: Energia::Carregando };
        sem_numero.receber_consulta(Ok(carregando), 1_000);
        assert_eq!(achar_carga(&sem_numero, true, 1_000, nao_procura), None);

        assert_eq!(achar_carga(&com_hora(15), false, 1_000, || Some(cheia)), Some(cheia));
    }

    #[test]
    fn controle_de_outro_modelo_nao_fica_esperando_resposta() {
        let alvo = Alvo::novo(Identidade { vid: 0x3537, pid: 0x0575 }, "c1", true);
        assert!(pode_responder(Some(&alvo), None));
        assert!(pode_responder(Some(&alvo), Some(Motivo::NaoEscreveu)));
        assert!(!pode_responder(Some(&alvo), Some(Motivo::OutroModelo)));
        assert!(!pode_responder(None, None));
    }

    #[test]
    fn receptor_vazio_manda_mais_que_o_palpite_do_windows() {
        let desligado = Ligacao { via: Via::Desligado, incerta: false };
        for palpite in [Via::Cabo, Via::SemFio] {
            assert_eq!(ligacao_sem_bluetooth(true, None, palpite, false), desligado);
        }
    }

    #[test]
    fn carregando_sem_numero_guarda_a_ultima_carga_como_antiga() {
        let mut registro = Registro { em: Some(10_000), ..com_hora(60) };
        registro.receber_consulta(Ok(ouvida(60, Energia::NaBateria)), 10_000);
        assert!(ao_vivo(&registro, None, 60_000));

        let sem_numero = Carga { leitura: Leitura::VAZIA, energia: Energia::Carregando };
        registro.receber_consulta(Ok(sem_numero), 70_000);
        assert_eq!(registro.energia(70_000), Some(Energia::Carregando));
        assert!(!registro.carga_ouvida_agora(70_000).unwrap().tem());
        assert!(!ao_vivo(&registro, None, 70_000));
        assert_eq!(registro.percentual, Some(60));

        registro.receber_consulta(Ok(ouvida(80, Energia::NaBateria)), 130_000);
        assert!(ao_vivo(&Registro { em: Some(130_000), ..registro }, None, 131_000));
    }

    #[test]
    fn receptor_sem_controle_e_controle_desligado_e_nao_carga_zero() {
        let mut registro = com_hora(60);
        registro.receber_consulta(Ok(ouvida(60, Energia::NaBateria)), 10_000);
        registro.receber_consulta(Err(Motivo::ControleDesligado), 70_000);
        assert!(registro.receptor_vazio(70_000) && registro.receptor_vazio(130_000));
        assert_eq!(registro.energia(70_000), None);
        assert_eq!(registro.percentual, Some(60));

        registro.receber_consulta(Err(Motivo::SemRelatorio), 130_000);
        assert!(registro.receptor_vazio(130_000), "uma falha nao liga o controle");
        assert!(!registro.receptor_vazio(70_000 + consulta::VALIDADE_MS));
        registro.receber_consulta(Ok(ouvida(50, Energia::NaBateria)), 190_000);
        assert!(!registro.receptor_vazio(190_000));
    }

    #[test]
    fn reabrir_o_app_antes_da_primeira_resposta_nao_parte_a_sessao() {
        let palpite = Ligacao { via: Via::Cabo, incerta: true };
        let certa = Ligacao { via: Via::Cabo, incerta: false };
        assert_eq!(via_para_retomar(palpite, true, Some(Via::SemFio)), Via::SemFio);
        assert_eq!(via_para_retomar(palpite, false, Some(Via::SemFio)), Via::Cabo);
        assert_eq!(via_para_retomar(certa, true, Some(Via::SemFio)), Via::Cabo);
        assert_eq!(via_para_retomar(palpite, true, None), Via::Cabo);
    }

    #[test]
    fn com_dois_controles_e_resposta_mista_ninguem_e_posto_no_cabo() {
        assert_eq!(via_sem_bluetooth(OS_DOIS, false, true), Via::SemFio);
        assert_eq!(via_sem_bluetooth(OS_DOIS, true, true), Via::Cabo);
    }

    #[test]
    fn a_carga_do_slot_so_vale_quando_nao_ha_de_quem_mais_ela_ser() {
        let um = presente(NO_FIO, "c1", 0);
        let outro = presente(OUTRO_NO_FIO, "c2", 0);
        let outra_interface_do_primeiro = presente(OUTRO_NO_FIO, "c1", 0);
        let xbox_classico = presente(XBOX_NO_AR_SEM_ENDERECO, "c5", 0);
        let dualsense = presente(NO_AR_SEM_ENDERECO, "c3", 0);
        let xbox = presente("", "c4", 0x408e2c82242f);

        let pode = |presentes: &[&Controle], quem: &Controle, modo| {
            let presentes: Vec<Controle> = presentes.iter().map(|c| (*c).clone()).collect();
            pode_ser_o_unico_slot(&presentes, quem, modo)
        };
        assert!(pode(&[&um], &um, Via::SemFio));
        assert!(pode(&[&um, &dualsense], &um, Via::SemFio), "o XInput nao ve o DualSense");
        assert!(!pode(&[&um, &dualsense], &dualsense, Via::Bluetooth));
        assert!(!pode(&[&um, &outro], &um, Via::SemFio), "a carga pode ser do outro");
        assert!(!pode(&[&um, &xbox], &um, Via::SemFio), "o slot pode ser do Xbox");
        assert!(!pode(&[&um], &um, Via::Cabo));
        assert!(pode(&[&um, &outra_interface_do_primeiro], &um, Via::SemFio), "e um aparelho so");
        assert!(pode(&[&xbox_classico], &xbox_classico, Via::Bluetooth), "o XInput ve este");
        assert!(!pode(&[&um, &xbox_classico], &um, Via::SemFio));
    }

    #[test]
    fn um_salto_a_frente_conta_de_onde_o_app_parou() {
        const HORA: i64 = 3_600_000;
        assert_eq!(salto(None, HORA), Salto::Nenhum);
        assert_eq!(salto(Some(HORA), HORA + 2_000), Salto::Nenhum);
        assert_eq!(salto(Some(HORA), HORA + 60_000), Salto::Nenhum);
        assert_eq!(salto(Some(HORA), 6 * HORA), Salto::Frente { parou_em: HORA });
    }

    #[test]
    fn relogio_que_volta_vence_os_prazos() {
        const HORA: i64 = 3_600_000;
        assert_eq!(salto(Some(9 * HORA), 6 * HORA), Salto::Tras);
        assert_eq!(salto(Some(HORA), HORA - 500), Salto::Nenhum, "ajuste fino nao e salto");
    }

    #[test]
    fn ir_para_o_cabo_ou_desligar_encerra_a_sessao() {
        assert!(encerra_a_sessao(Via::Bluetooth, Via::Desligado));
        assert!(encerra_a_sessao(Via::Cabo, Via::Desligado));
        assert!(encerra_a_sessao(Via::Bluetooth, Via::Cabo));
        assert!(encerra_a_sessao(Via::SemFio, Via::Cabo));
        assert!(!encerra_a_sessao(Via::Desligado, Via::Cabo));
        assert!(!encerra_a_sessao(Via::Desligado, Via::Bluetooth));
        assert!(!encerra_a_sessao(Via::Cabo, Via::Bluetooth));
    }

    #[test]
    fn vinculo_sem_notificacao_e_relido_antes() {
        const MINUTO: i64 = 60_000;
        assert!(!silencio_pede_releitura(false, 4 * MINUTO));
        assert!(silencio_pede_releitura(false, 5 * MINUTO));
        assert!(!silencio_pede_releitura(true, 29 * MINUTO));
        assert!(silencio_pede_releitura(true, 30 * MINUTO));
    }

    #[test]
    fn a_leitura_so_e_ao_vivo_se_for_desta_ligacao() {
        let agora = 10_000_000;
        let lida_em = |em| Registro { em: Some(em), ..com_hora(50) };
        assert!(ao_vivo(&lida_em(agora - 900_000), Some(agora - 1_000_000), agora));
        assert!(!ao_vivo(&lida_em(agora - 900_000), Some(agora - 800_000), agora));
        assert!(ao_vivo(&lida_em(agora - 30_000), None, agora));
        assert!(!ao_vivo(&lida_em(agora - 60_000), None, agora));
        assert!(!ao_vivo(&Registro { provisorio: true, ..lida_em(agora) }, None, agora));
        assert!(!ao_vivo(&Registro::default(), None, agora));
    }

    #[test]
    fn leitura_com_hora_que_ainda_nao_chegou_nao_passa_por_atual() {
        let agora = 10_000_000;
        let guardada_em =
            |t| leitura_guardada(Amostra { t, p: 40, via: Some(Via::SemFio), jogo: None }, agora);
        assert!(ao_vivo(&guardada_em(agora - 1_000), None, agora));

        let futura = guardada_em(agora + 3 * 3_600_000);
        assert!(!ao_vivo(&futura, None, agora));
        assert!(!ao_vivo(&futura, Some(agora), agora));
        assert_eq!(futura.percentual, Some(40));
    }

    #[test]
    fn as_leituras_seguem_a_troca_de_chave() {
        let mut leituras = HashMap::from([
            ("xinput:0".to_string(), com_hora(80)),
            ("xinput:1".to_string(), com_hora(30)),
        ]);
        trocar_chaves_das_leituras(
            &mut leituras,
            &[("xinput:0".into(), "xinput:1".into()), ("xinput:1".into(), "xinput:0".into())],
        );
        assert_eq!(leituras["xinput:0"].percentual, Some(30));
        assert_eq!(leituras["xinput:1"].percentual, Some(80));
    }

    #[test]
    fn o_controle_plugado_continua_sendo_o_mesmo() {
        let presentes = vec![presente(NO_FIO, "c1", 0)];
        assert!(presenca_de(&presentes, &salvo(0x408e2c82242f, "c1")).is_some());
    }

    #[test]
    fn container_diferente_nao_empresta_presenca() {
        let presentes = vec![presente(NO_FIO, "c1", 0)];
        assert!(presenca_de(&presentes, &salvo(0x408e2c82242f, "c2")).is_none());
    }

    #[test]
    fn numero_sem_data_nao_derruba_leitura_com_hora() {
        let guardado = pnp::CargaGuardada { percentual: 64, medido_em: None };
        assert_eq!(aceitar_guardada(&guardado, &com_hora(84)), None);
    }

    #[test]
    fn numero_sem_data_preenche_o_vazio() {
        let guardado = pnp::CargaGuardada { percentual: 64, medido_em: None };
        assert_eq!(aceitar_guardada(&guardado, &Registro::default()), Some(64));
    }

    #[test]
    fn a_fonte_sem_data_continua_acompanhada() {
        let anterior = Registro { incerto: true, ..com_hora(64) };
        let guardado = pnp::CargaGuardada { percentual: 60, medido_em: None };
        assert_eq!(aceitar_guardada(&guardado, &anterior), Some(60));
    }

    #[test]
    fn numero_com_data_entra_sempre() {
        let guardado = pnp::CargaGuardada { percentual: 64, medido_em: Some(2) };
        assert_eq!(aceitar_guardada(&guardado, &com_hora(84)), Some(64));
    }

    #[test]
    fn o_icone_mostra_quem_esta_pior() {
        let lista =
            [estado("cheio", Some(90), Via::Bluetooth), estado("vazio", Some(12), Via::SemFio)];
        assert_eq!(escolher_principal(&lista, "").unwrap().chave, "vazio");
    }

    #[test]
    fn controle_desligado_nao_rouba_o_icone_de_quem_esta_ligado() {
        let lista = [
            estado("desligado", Some(3), Via::Desligado),
            estado("ligado", Some(80), Via::Bluetooth),
        ];
        assert_eq!(escolher_principal(&lista, "").unwrap().chave, "ligado");
    }

    #[test]
    fn leitura_antiga_ou_cabo_sem_leitura_ficam_por_ultimo() {
        let no_cabo_com_8_de_ontem =
            EstadoDoControle { leitura_antiga: true, ..estado("ontem", Some(8), Via::Cabo) };
        let lista = [
            estado("cabo", None, Via::Cabo),
            no_cabo_com_8_de_ontem,
            estado("jogando", Some(15), Via::Bluetooth),
        ];
        assert_eq!(escolher_principal(&lista, "").unwrap().chave, "jogando");
        assert_eq!(escolher_principal(&lista[..2], "").unwrap().chave, "ontem");
    }

    #[test]
    fn o_controle_fixado_manda_enquanto_estiver_ligado() {
        let lista =
            [estado("pior", Some(12), Via::Bluetooth), estado("fixado", Some(90), Via::SemFio)];
        assert_eq!(escolher_principal(&lista, "fixado").unwrap().chave, "fixado");

        let desligou =
            [estado("pior", Some(12), Via::Bluetooth), estado("fixado", Some(90), Via::Desligado)];
        assert_eq!(escolher_principal(&desligou, "fixado").unwrap().chave, "pior");
    }
}
