use serde::{Deserialize, Serialize};

use crate::caminhos::{self, Carga};
use crate::dispositivo::descoberta::Controle;
use crate::tempo;

const ARQUIVO: &str = "controllers.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ControleSalvo {
    pub address: u64,
    pub name: String,
    pub last_seen: String,
    pub hid_id: String,
    pub instance_id: String,
    pub container_id: String,
    #[serde(rename = "XInputSlot")]
    pub xinput_slot: i32,
    pub apelido: String,
}

impl Default for ControleSalvo {
    fn default() -> Self {
        ControleSalvo {
            address: 0,
            name: String::new(),
            last_seen: String::new(),
            hid_id: String::new(),
            instance_id: String::new(),
            container_id: String::new(),
            xinput_slot: -1,
            apelido: String::new(),
        }
    }
}

impl ControleSalvo {
    fn chave(&self) -> String {
        self.como_controle().chave()
    }

    pub fn como_controle(&self) -> Controle {
        Controle {
            endereco: self.address,
            nome: if self.apelido.trim().is_empty() {
                self.name.clone()
            } else {
                self.apelido.clone()
            },
            id_hid: self.hid_id.clone(),
            id_instancia: self.instance_id.clone(),
            container: self.container_id.clone(),
            slot_xinput: self.xinput_slot,
        }
    }

    pub fn visto_em(&self) -> i64 {
        tempo::de_texto(&self.last_seen).unwrap_or(0)
    }
}

fn melhor_nome(atual: &str, novo: &str, endereco_atual: u64, endereco_novo: u64) -> bool {
    if novo.trim().is_empty() || atual == novo {
        return false;
    }
    if atual.trim().is_empty() {
        return true;
    }
    if endereco_novo != 0 {
        return true;
    }
    endereco_atual == 0
}

#[derive(Debug, Default)]
pub struct Conhecidos {
    itens: Vec<ControleSalvo>,
    pendente: bool,
}

#[derive(Debug, Default, PartialEq)]
struct Fusao {
    mudou: bool,
    trocas: Vec<(String, String)>,
}

impl Conhecidos {
    pub fn carregar() -> Self {
        let mut conhecidos = match Self::do_disco() {
            Some(itens) => Conhecidos { itens, pendente: false },
            None => Conhecidos { itens: Vec::new(), pendente: true },
        };
        if conhecidos.limpar() {
            conhecidos.salvar();
        }
        conhecidos
    }

    fn do_disco() -> Option<Vec<ControleSalvo>> {
        match caminhos::carregar(ARQUIVO, |t| serde_json::from_str(t).ok()) {
            Carga::Pronta(itens) => Some(itens),
            Carga::Ausente | Carga::Ilegivel => Some(Vec::new()),
            Carga::Indisponivel => None,
        }
    }

    fn absorver(&mut self, outros: Vec<ControleSalvo>) {
        for outro in outros {
            let novo = outro.como_controle();
            if !self.itens.iter().any(|i| i.como_controle().mesmo_aparelho(&novo)) {
                self.itens.push(outro);
            }
        }
    }

    fn limpar(&mut self) -> bool {
        let antes = self.itens.len();

        let mut mudou = false;
        for item in &mut self.itens {
            if item.apelido == item.name {
                item.apelido.clear();
                mudou = true;
            }
        }

        self.itens.sort_by(|a, b| b.visto_em().cmp(&a.visto_em()));
        let mut vistos: Vec<String> = Vec::new();
        self.itens.retain(|i| {
            if i.container_id.is_empty() {
                return true;
            }
            let chave = i.container_id.to_lowercase();
            if vistos.contains(&chave) {
                return false;
            }
            vistos.push(chave);
            true
        });

        mudou || self.itens.len() != antes
    }

    pub fn itens(&self) -> &[ControleSalvo] {
        &self.itens
    }

    pub fn quantidade(&self) -> usize {
        self.itens.len()
    }

    pub fn fundir(&mut self, descobertos: &[Controle]) -> Vec<(String, String)> {
        let Fusao { mudou, trocas } = self.juntar(descobertos, &tempo::para_texto(tempo::agora()));
        if mudou {
            self.salvar();
        }
        trocas
    }

    fn juntar(&mut self, descobertos: &[Controle], agora: &str) -> Fusao {
        let chaves_de_antes: Vec<String> = self.itens.iter().map(|i| i.chave()).collect();
        let mut presentes = Vec::new();
        let mut mudou = false;

        for d in descobertos {
            let achado = self.itens.iter().position(|i| i.como_controle().mesmo_aparelho(d));

            match achado {
                Some(i) => {
                    let existente = &mut self.itens[i];
                    if melhor_nome(&existente.name, &d.nome, existente.address, d.endereco) {
                        existente.name = d.nome.clone();
                        mudou = true;
                    }
                    if d.endereco != 0 {
                        existente.address = d.endereco;
                    }
                    existente.hid_id = d.id_hid.clone();
                    existente.instance_id = d.id_instancia.clone();
                    existente.container_id = d.container.clone();
                    existente.xinput_slot = d.slot_xinput;
                    existente.last_seen = agora.to_string();
                    presentes.push(i);
                }
                None => {
                    presentes.push(self.itens.len());
                    self.itens.push(ControleSalvo {
                        address: d.endereco,
                        name: d.nome.clone(),
                        last_seen: agora.to_string(),
                        hid_id: d.id_hid.clone(),
                        instance_id: d.id_instancia.clone(),
                        container_id: d.container.clone(),
                        xinput_slot: d.slot_xinput,
                        apelido: String::new(),
                    });
                    mudou = true;
                }
            }
        }

        self.desalojar_ausentes(&presentes);

        let trocas: Vec<(String, String)> = chaves_de_antes
            .into_iter()
            .zip(&self.itens)
            .map(|(antes, item)| (antes, item.chave()))
            .filter(|(antes, depois)| antes != depois)
            .collect();
        Fusao { mudou: mudou || !trocas.is_empty(), trocas }
    }

    fn desalojar_ausentes(&mut self, presentes: &[usize]) {
        let ocupadas: Vec<String> = presentes.iter().map(|&i| self.itens[i].chave()).collect();
        for i in 0..self.itens.len() {
            let item = &self.itens[i];
            let so_tem_o_slot = item.address == 0 && item.xinput_slot >= 0;
            if presentes.contains(&i) || !so_tem_o_slot || !ocupadas.contains(&item.chave()) {
                continue;
            }
            let livre = (0..).find(|slot| self.itens.iter().all(|i| i.xinput_slot != *slot));
            if let Some(livre) = livre {
                self.itens[i].xinput_slot = livre;
            }
        }
    }

    pub fn esquecer(&mut self, chave: &str) -> bool {
        let antes = self.itens.len();
        self.itens.retain(|i| i.chave() != chave);
        if self.itens.len() == antes {
            return false;
        }
        self.salvar();
        true
    }

    pub fn renomear(&mut self, chave: &str, nome: &str) -> bool {
        let Some(item) = self.itens.iter_mut().find(|i| i.chave() == chave) else {
            return false;
        };

        let novo = match nome.trim() {
            n if n == item.name => "",
            n => n,
        };
        if item.apelido == novo {
            return false;
        }
        item.apelido = novo.to_string();
        self.salvar();
        true
    }

    pub fn salvar(&mut self) {
        if self.pendente {
            let Some(do_disco) = Self::do_disco() else { return };
            let da_memoria = std::mem::replace(&mut self.itens, do_disco);
            self.absorver(da_memoria);
            self.pendente = false;
        }
        if let Ok(texto) = serde_json::to_string(&self.itens) {
            let _ = caminhos::gravar(ARQUIVO, &texto);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn no_slot(container: &str, slot: i32) -> Controle {
        Controle {
            nome: format!("Controle {container}"),
            container: container.into(),
            slot_xinput: slot,
            ..Default::default()
        }
    }

    fn conhecidos(controles: &[Controle]) -> Conhecidos {
        let mut c = Conhecidos::default();
        c.juntar(controles, "antes");
        c
    }

    fn container_e_chave(c: &Conhecidos) -> Vec<(&str, String)> {
        c.itens().iter().map(|i| (i.container_id.as_str(), i.chave())).collect()
    }

    fn troca(de: &str, para: &str) -> (String, String) {
        (de.into(), para.into())
    }

    #[test]
    fn o_segundo_controle_sozinho_no_primeiro_slot_nao_vira_o_primeiro() {
        for ordem in [[no_slot("a", 0), no_slot("b", 1)], [no_slot("b", 1), no_slot("a", 0)]] {
            let mut c = conhecidos(&ordem);
            let mut fusao = c.juntar(&[no_slot("b", 0)], "depois");
            fusao.trocas.sort();

            let mut quem = container_e_chave(&c);
            quem.sort();
            assert_eq!(quem, [("a", "xinput:1".to_string()), ("b", "xinput:0".to_string())]);
            assert_eq!(
                fusao.trocas,
                [troca("xinput:0", "xinput:1"), troca("xinput:1", "xinput:0")],
                "o historico precisa seguir cada um"
            );
            assert!(fusao.mudou);
        }
    }

    #[test]
    fn trocar_de_slot_avisa_a_chave_nova() {
        let mut c = conhecidos(&[no_slot("a", 0)]);
        let fusao = c.juntar(&[no_slot("a", 2)], "depois");
        assert_eq!(fusao.trocas, [troca("xinput:0", "xinput:2")]);
        assert_eq!(c.quantidade(), 1);
    }

    #[test]
    fn controle_novo_no_slot_de_um_ausente_nao_herda_a_chave() {
        let mut c = conhecidos(&[no_slot("a", 0)]);
        let fusao = c.juntar(&[no_slot("novo", 0)], "depois");
        assert_eq!(fusao.trocas, [troca("xinput:0", "xinput:1")]);
        assert_eq!(
            container_e_chave(&c),
            [("a", "xinput:1".to_string()), ("novo", "xinput:0".to_string())]
        );
    }

    #[test]
    fn rever_o_mesmo_controle_nao_muda_nada() {
        let mut c = conhecidos(&[no_slot("a", 0), no_slot("b", 1)]);
        assert_eq!(c.juntar(&[no_slot("a", 0), no_slot("b", 1)], "depois"), Fusao::default());
    }

    #[test]
    fn a_lista_que_voltou_a_abrir_recebe_so_quem_faltava() {
        let mut do_disco = conhecidos(&[no_slot("a", 0)]);
        do_disco.itens[0].apelido = "O meu".into();
        let da_memoria = conhecidos(&[no_slot("a", 0), no_slot("b", 1)]);
        do_disco.absorver(da_memoria.itens);
        assert_eq!(do_disco.quantidade(), 2);
        assert_eq!(do_disco.itens()[0].apelido, "O meu");
    }
}
