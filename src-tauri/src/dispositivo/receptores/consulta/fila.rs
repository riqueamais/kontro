use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use super::super::{Carga, Motivo};
use super::{consultar, Alvo, Relato};
use crate::tempo;

const SEGUNDO_MS: i64 = 1_000;

const INTERVALO_MS: i64 = 60 * SEGUNDO_MS;

const RECUOS_MS: [i64; 3] = [INTERVALO_MS, 120 * SEGUNDO_MS, 300 * SEGUNDO_MS];

const DESCANSO_A_PEDIDO_MS: i64 = 10 * SEGUNDO_MS;

const IDADE_MAXIMA_DA_RESPOSTA_MS: i64 = 30 * SEGUNDO_MS;

const FOLGA_MS: i64 = 15 * SEGUNDO_MS;

pub const VALIDADE_MS: i64 = INTERVALO_MS + RECUOS_MS[0] + RECUOS_MS[1] + FOLGA_MS;

pub const ATUAL_POR_MS: i64 = INTERVALO_MS + RECUOS_MS[0] + FOLGA_MS;

static ULTIMAS: Mutex<Vec<(String, Relato)>> = Mutex::new(Vec::new());

pub fn ultimas() -> Vec<(String, Relato)> {
    ULTIMAS.lock().map(|lista| lista.clone()).unwrap_or_default()
}

type Consulta = dyn Fn(&Alvo, &dyn Fn() -> bool) -> Relato + Send + Sync;

struct Tarefa {
    geracao: u64,
    alvo: Alvo,
    vale: Arc<AtomicBool>,
}

struct Entrega {
    geracao: u64,
    em: i64,
    relato: Relato,
}

struct Andamento {
    geracao: u64,
    vale: Arc<AtomicBool>,
}

impl Drop for Andamento {
    fn drop(&mut self) {
        self.vale.store(false, Ordering::Relaxed);
    }
}

struct Vez {
    alvo: Alvo,
    andamento: Option<Andamento>,
    pedida_em: i64,
    proxima: i64,
    falhas: usize,
    ultimo: Option<Relato>,
}

pub struct Consultor {
    consulta: Arc<Consulta>,
    tarefas: Option<Sender<Tarefa>>,
    entregas: Receiver<Entrega>,
    devolucao: Sender<Entrega>,
    geracao: u64,
    agenda: HashMap<String, Vez>,
}

impl Consultor {
    pub fn novo() -> Self {
        Self::com(Arc::new(consultar))
    }

    fn com(consulta: Arc<Consulta>) -> Self {
        let (devolucao, entregas) = mpsc::channel();
        Consultor {
            consulta,
            tarefas: None,
            entregas,
            devolucao,
            geracao: 0,
            agenda: HashMap::new(),
        }
    }

    pub fn acompanhar(&mut self, chave: &str, alvo: Alvo, agora: i64) -> bool {
        let trocou = self.agenda.get(chave).is_some_and(|vez| !vez.alvo.mesmo_aparelho(&alvo));
        if trocou {
            self.largar(chave);
        }
        let vez = self.agenda.entry(chave.to_string()).or_insert_with(|| Vez {
            alvo: alvo.clone(),
            andamento: None,
            pedida_em: 0,
            proxima: agora,
            falhas: 0,
            ultimo: None,
        });
        vez.alvo = alvo;
        if vez.andamento.is_some() || agora < vez.proxima {
            return trocou;
        }

        self.geracao += 1;
        let vale = Arc::new(AtomicBool::new(true));
        let tarefa =
            Tarefa { geracao: self.geracao, alvo: vez.alvo.clone(), vale: Arc::clone(&vale) };
        vez.andamento = Some(Andamento { geracao: self.geracao, vale });
        vez.pedida_em = agora;
        if !self.enviar(tarefa) {
            if let Some(vez) = self.agenda.get_mut(chave) {
                vez.andamento = None;
                vez.proxima = agora + RECUOS_MS[RECUOS_MS.len() - 1];
            }
        }
        trocou
    }

    fn enviar(&mut self, tarefa: Tarefa) -> bool {
        if self.tarefas.is_none() {
            self.tarefas = abrir_fila(Arc::clone(&self.consulta), self.devolucao.clone());
        }
        let Some(fila) = &self.tarefas else { return false };
        if fila.send(tarefa).is_err() {
            self.tarefas = None;
            return false;
        }
        true
    }

    pub fn recolher(&mut self, agora: i64) -> Vec<(String, Result<Carga, Motivo>)> {
        let mut prontas = Vec::new();
        while let Ok(entrega) = self.entregas.try_recv() {
            let dona = self.agenda.iter_mut().find(|(_, vez)| {
                vez.andamento.as_ref().is_some_and(|a| a.geracao == entrega.geracao)
            });
            let Some((chave, vez)) = dona else { continue };
            vez.andamento = None;
            if (agora - entrega.em).abs() > IDADE_MAXIMA_DA_RESPOSTA_MS {
                vez.proxima = agora;
                continue;
            }
            let resultado = entrega.relato.conversa.exame.resultado;
            vez.falhas = if respondeu(&resultado) { 0 } else { vez.falhas + 1 };
            vez.proxima = vez.pedida_em + espera_depois_de(vez.falhas);
            vez.ultimo = Some(entrega.relato);
            prontas.push((chave.clone(), resultado));
        }
        if !prontas.is_empty() {
            self.publicar();
        }
        prontas
    }

    pub fn falha(&self, chave: &str) -> Option<Motivo> {
        let relato = self.agenda.get(chave)?.ultimo.as_ref()?;
        relato.conversa.exame.resultado.err()
    }

    pub fn largar(&mut self, chave: &str) {
        if self.agenda.remove(chave).is_some() {
            self.publicar();
        }
    }

    pub fn recomecar(&mut self) {
        self.agenda.clear();
        self.publicar();
    }

    pub fn antecipar(&mut self) {
        for vez in self.agenda.values_mut() {
            vez.proxima = vez.proxima.min(vez.pedida_em + DESCANSO_A_PEDIDO_MS);
        }
    }

    pub fn trocar_chaves(&mut self, trocas: &[(String, String)]) {
        let tiradas: Vec<_> =
            trocas.iter().map(|(de, para)| (para.clone(), self.agenda.remove(de))).collect();
        for (para, vez) in tiradas {
            if let Some(vez) = vez {
                self.agenda.insert(para, vez);
            }
        }
        self.publicar();
    }

    fn publicar(&self) {
        let Ok(mut lista) = ULTIMAS.lock() else { return };
        *lista = self
            .agenda
            .iter()
            .filter_map(|(chave, vez)| Some((chave.clone(), vez.ultimo.clone()?)))
            .collect();
        lista.sort_by(|a, b| a.0.cmp(&b.0));
    }
}

fn respondeu(resultado: &Result<Carga, Motivo>) -> bool {
    matches!(resultado, Ok(_) | Err(Motivo::ControleDesligado))
}

fn espera_depois_de(falhas: usize) -> i64 {
    match falhas.checked_sub(1) {
        None => INTERVALO_MS,
        Some(i) => RECUOS_MS[i.min(RECUOS_MS.len() - 1)],
    }
}

fn abrir_fila(consulta: Arc<Consulta>, devolucao: Sender<Entrega>) -> Option<Sender<Tarefa>> {
    let (envio, tarefas) = mpsc::channel::<Tarefa>();
    std::thread::Builder::new()
        .name("kontro-consulta".into())
        .spawn(move || {
            crate::dispositivo::iniciar_apartamento();
            for tarefa in tarefas {
                let vale = || tarefa.vale.load(Ordering::Relaxed);
                if !vale() {
                    continue;
                }
                let relato = consulta(&tarefa.alvo, &vale);
                let entrega = Entrega { geracao: tarefa.geracao, em: tempo::agora(), relato };
                if vale() && devolucao.send(entrega).is_err() {
                    return;
                }
            }
        })
        .ok()?;
    Some(envio)
}

#[cfg(test)]
mod testes {
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    use super::super::super::{Energia, Identidade};
    use super::super::Conversa;
    use super::*;

    const QUEM: Identidade = Identidade { vid: 0x3537, pid: 0x1098 };

    fn alvo(container: &str) -> Alvo {
        Alvo::novo(QUEM, container, true)
    }

    fn relato(resultado: Result<Carga, Motivo>) -> Relato {
        let conversa = Conversa::<Carga>::sem_pedido(Motivo::SemRelatorio).com(resultado);
        Relato { quem: QUEM, modelo: "teste", canais: 1, conversa }
    }

    fn com_carga(percentual: i32) -> Result<Carga, Motivo> {
        Ok(Carga::exata(percentual, Energia::NaBateria))
    }

    fn que_diz(resultado: Result<Carga, Motivo>) -> (Consultor, Arc<AtomicUsize>) {
        let vezes = Arc::new(AtomicUsize::new(0));
        let conta = Arc::clone(&vezes);
        let consultor = Consultor::com(Arc::new(move |_: &Alvo, _: &dyn Fn() -> bool| {
            conta.fetch_add(1, Ordering::SeqCst);
            relato(resultado)
        }));
        (consultor, vezes)
    }

    fn esperar(
        consultor: &mut Consultor,
        agora: i64,
        por: Duration,
    ) -> Vec<(String, Result<Carga, Motivo>)> {
        let limite = Instant::now() + por;
        loop {
            let prontas = consultor.recolher(agora);
            if !prontas.is_empty() || Instant::now() > limite {
                return prontas;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    const BASTANTE: Duration = Duration::from_secs(5);
    const POUCO: Duration = Duration::from_millis(150);

    #[test]
    fn a_consulta_nao_segura_o_ciclo_e_so_ha_uma_por_vez() {
        let (solta, trava) = mpsc::channel::<()>();
        let trava = Mutex::new(trava);
        let mut consultor = Consultor::com(Arc::new(move |_: &Alvo, _: &dyn Fn() -> bool| {
            let _ = trava.lock().unwrap().recv();
            relato(com_carga(60))
        }));
        let agora = tempo::agora();

        let comeco = Instant::now();
        for passo in 0..50 {
            consultor.acompanhar("a", alvo("1"), agora + passo * INTERVALO_MS);
            assert!(consultor.recolher(agora).is_empty());
        }
        assert!(comeco.elapsed() < Duration::from_secs(1), "{:?}", comeco.elapsed());
        assert_eq!(consultor.geracao, 1, "a segunda so sai depois da primeira");

        solta.send(()).unwrap();
        assert_eq!(esperar(&mut consultor, agora, BASTANTE), [("a".to_string(), com_carga(60))]);
    }

    #[test]
    fn quem_responde_e_perguntado_de_minuto_em_minuto() {
        let (mut consultor, vezes) = que_diz(com_carga(60));
        let agora = tempo::agora();
        consultor.acompanhar("a", alvo("1"), agora);
        assert_eq!(esperar(&mut consultor, agora, BASTANTE).len(), 1);

        consultor.acompanhar("a", alvo("1"), agora + INTERVALO_MS - 1);
        assert!(esperar(&mut consultor, agora, POUCO).is_empty());
        assert_eq!(vezes.load(Ordering::SeqCst), 1);
        consultor.acompanhar("a", alvo("1"), agora + INTERVALO_MS);
        assert_eq!(esperar(&mut consultor, agora, BASTANTE).len(), 1);
    }

    #[test]
    fn quem_nao_entende_o_pedido_e_perguntado_cada_vez_menos() {
        let minutos: Vec<i64> = (0..6).map(|f| espera_depois_de(f) / 60_000).collect();
        assert_eq!(minutos, [1, 1, 2, 5, 5, 5]);

        let (mut consultor, _) = que_diz(Err(Motivo::SemRelatorio));
        let agora = tempo::agora();
        consultor.acompanhar("a", alvo("1"), agora);
        esperar(&mut consultor, agora, BASTANTE);
        assert_eq!(consultor.falha("a"), Some(Motivo::SemRelatorio));
        assert_eq!(consultor.agenda["a"].proxima, agora + 60_000);
        consultor.acompanhar("a", alvo("1"), agora + 60_000);
        esperar(&mut consultor, agora, BASTANTE);
        assert_eq!(consultor.agenda["a"].proxima, agora + 60_000 + 120_000);
    }

    #[test]
    fn receptor_que_diz_que_esta_vazio_respondeu() {
        assert!(respondeu(&Err(Motivo::ControleDesligado)));
        assert!(respondeu(&com_carga(10)));
        assert!(!respondeu(&Err(Motivo::NaoEscreveu)));
        assert!(!respondeu(&Err(Motivo::OutroModelo)));
    }

    #[test]
    fn a_resposta_vale_ate_a_terceira_tentativa_responder() {
        let terceira = INTERVALO_MS + espera_depois_de(1) + espera_depois_de(2);
        assert!(VALIDADE_MS > terceira + 10_000, "a via oscilaria entre as tentativas");
        assert!(ATUAL_POR_MS > INTERVALO_MS + espera_depois_de(1) + 10_000);
    }

    #[test]
    fn a_resposta_atrasada_de_um_controle_esquecido_nao_e_de_ninguem() {
        let (solta, trava) = mpsc::channel::<()>();
        let trava = Mutex::new(trava);
        let mut consultor = Consultor::com(Arc::new(move |alvo: &Alvo, _: &dyn Fn() -> bool| {
            let _ = trava.lock().unwrap().recv();
            relato(com_carga(if *alvo == Alvo::novo(QUEM, "1", true) { 10 } else { 90 }))
        }));
        let agora = tempo::agora();
        consultor.acompanhar("a", alvo("1"), agora);
        consultor.largar("a");
        solta.send(()).unwrap();
        assert!(esperar(&mut consultor, agora, POUCO).is_empty());

        consultor.acompanhar("a", alvo("1"), agora);
        assert!(consultor.acompanhar("a", alvo("2"), agora), "outro controle na mesma chave");
        solta.send(()).unwrap();
        solta.send(()).unwrap();
        assert_eq!(esperar(&mut consultor, agora, BASTANTE), [("a".to_string(), com_carga(90))]);
        assert!(esperar(&mut consultor, agora, POUCO).is_empty());
    }

    #[test]
    fn plugar_outro_receptor_igual_nao_joga_fora_a_resposta_do_primeiro() {
        let (mut consultor, vezes) = que_diz(com_carga(60));
        let agora = tempo::agora();
        consultor.acompanhar("a", alvo("1"), agora);
        assert!(!consultor.acompanhar("a", Alvo::novo(QUEM, "1", false), agora));
        assert_eq!(esperar(&mut consultor, agora, BASTANTE), [("a".to_string(), com_carga(60))]);
        assert_eq!(vezes.load(Ordering::SeqCst), 1);
        assert_eq!(consultor.agenda["a"].alvo, Alvo::novo(QUEM, "1", false));
        assert!(!consultor.acompanhar("a", alvo("1"), agora));

        consultor.acompanhar("b", alvo(""), agora);
        let sem_dono = Alvo::novo(QUEM, "", false);
        assert!(consultor.acompanhar("b", sem_dono, agora), "sem container pode ser do outro");
    }

    #[test]
    fn uma_entrega_ja_no_canal_tambem_se_perde_quando_o_controle_e_esquecido() {
        let (mut consultor, _) = que_diz(com_carga(60));
        let agora = tempo::agora();
        for largar in
            [(|c: &mut Consultor| c.largar("a")) as fn(&mut Consultor), |c: &mut Consultor| {
                c.recomecar()
            }]
        {
            consultor.acompanhar("a", alvo("1"), agora);
            let geracao = consultor.geracao;
            let entrega = Entrega { geracao, em: agora, relato: relato(com_carga(33)) };
            consultor.devolucao.send(entrega).unwrap();
            largar(&mut consultor);
            assert!(esperar(&mut consultor, agora, POUCO).is_empty());
        }
    }

    #[test]
    fn a_resposta_segue_o_controle_que_mudou_de_chave() {
        let (mut consultor, _) = que_diz(com_carga(60));
        let agora = tempo::agora();
        consultor.acompanhar("xinput:0", alvo("1"), agora);
        consultor.trocar_chaves(&[("xinput:0".into(), "xinput:1".into())]);
        assert_eq!(
            esperar(&mut consultor, agora, BASTANTE),
            [("xinput:1".to_string(), com_carga(60))]
        );
    }

    #[test]
    fn resposta_de_antes_de_suspender_e_velha_demais() {
        let (mut consultor, _) = que_diz(com_carga(60));
        let agora = tempo::agora();
        consultor.acompanhar("a", alvo("1"), agora);
        let depois = agora + IDADE_MAXIMA_DA_RESPOSTA_MS + 10_000;
        assert!(esperar(&mut consultor, depois, POUCO).is_empty());
        assert_eq!(consultor.agenda["a"].proxima, depois, "e perguntado de novo na hora");
        assert_eq!(consultor.falha("a"), None);
    }

    #[test]
    fn sair_do_app_avisa_a_consulta_e_nao_espera_por_ela() {
        let (diz, ouve) = mpsc::channel::<()>();
        let (comecou, comeco) = mpsc::channel::<()>();
        let (diz, comecou) = (Mutex::new(diz), Mutex::new(comecou));
        let mut consultor = Consultor::com(Arc::new(move |_: &Alvo, vale: &dyn Fn() -> bool| {
            comecou.lock().unwrap().send(()).unwrap();
            while vale() {
                std::thread::sleep(Duration::from_millis(2));
            }
            diz.lock().unwrap().send(()).unwrap();
            relato(Err(Motivo::Cancelada))
        }));
        consultor.acompanhar("a", alvo("1"), tempo::agora());
        comeco.recv_timeout(BASTANTE).unwrap();
        let antes = Instant::now();
        drop(consultor);
        assert!(antes.elapsed() < Duration::from_millis(500));
        ouve.recv_timeout(BASTANTE).expect("a consulta precisa saber que ninguem espera por ela");
    }

    #[test]
    fn ler_agora_antecipa_sem_virar_metralhadora() {
        let (mut consultor, _) = que_diz(com_carga(60));
        let agora = tempo::agora();
        consultor.acompanhar("a", alvo("1"), agora);
        esperar(&mut consultor, agora, BASTANTE);
        consultor.antecipar();
        assert_eq!(consultor.agenda["a"].proxima, agora + DESCANSO_A_PEDIDO_MS);
    }
}
