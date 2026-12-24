use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

const TENTATIVAS: u32 = 3;
const ESPERA_ENTRE_TENTATIVAS: Duration = Duration::from_millis(60);

static UMA_GRAVACAO_POR_VEZ: Mutex<()> = Mutex::new(());

#[derive(Debug, PartialEq)]
pub(crate) enum Carga<T> {
    Ausente,
    Ilegivel,
    Indisponivel,
    Pronta(T),
}

pub fn dir_de_dados() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("Kontro")
}

pub fn arquivo(nome: &str) -> PathBuf {
    dir_de_dados().join(nome)
}

pub fn garantir_dir() {
    let _ = std::fs::create_dir_all(dir_de_dados());
}

pub fn ler(nome: &str) -> Option<String> {
    let bruto = std::fs::read_to_string(arquivo(nome)).ok()?;
    Some(sem_bom(&bruto).to_string())
}

pub(crate) fn carregar<T>(nome: &str, entender: impl Fn(&str) -> Option<T>) -> Carga<T> {
    carregar_de(&arquivo(nome), entender)
}

pub(crate) fn gravar(nome: &str, texto: &str) -> io::Result<()> {
    garantir_dir();
    gravar_em(&arquivo(nome), texto)
}

pub(crate) fn guardar_copia(nome: &str) -> io::Result<()> {
    let caminho = arquivo(nome);
    std::fs::copy(&caminho, invalido_livre(&caminho)).map(|_| ())
}

pub(crate) fn mais_velho_que(nome: &str, idade: Duration) -> bool {
    std::fs::metadata(arquivo(nome))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|quando| quando.elapsed().ok())
        .map_or(true, |passou| passou > idade)
}

fn carregar_de<T>(caminho: &Path, entender: impl Fn(&str) -> Option<T>) -> Carga<T> {
    let bytes = match insistir(|| std::fs::read(caminho)) {
        Ok(bytes) => bytes,
        Err(erro) if erro.kind() == ErrorKind::NotFound => return Carga::Ausente,
        Err(_) => return Carga::Indisponivel,
    };
    if let Some(valor) = std::str::from_utf8(&bytes).ok().and_then(|t| entender(sem_bom(t))) {
        return Carga::Pronta(valor);
    }
    match std::fs::rename(caminho, invalido_livre(caminho)) {
        Ok(()) => Carga::Ilegivel,
        Err(_) => Carga::Indisponivel,
    }
}

fn gravar_em(destino: &Path, texto: &str) -> io::Result<()> {
    let _vez = UMA_GRAVACAO_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
    let temporario = com_sufixo(destino, "tmp");

    let resultado = escrever_ate_o_disco(&temporario, texto)
        .and_then(|_| insistir(|| std::fs::rename(&temporario, destino)));
    if resultado.is_err() {
        let _ = std::fs::remove_file(&temporario);
    }
    resultado
}

fn escrever_ate_o_disco(caminho: &Path, texto: &str) -> io::Result<()> {
    let mut arquivo = std::fs::File::create(caminho)?;
    arquivo.write_all(texto.as_bytes())?;
    arquivo.sync_all()
}

fn insistir<T>(operacao: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let mut resultado = operacao();
    for _ in 1..TENTATIVAS {
        match &resultado {
            Err(erro) if erro.kind() != ErrorKind::NotFound => {
                std::thread::sleep(ESPERA_ENTRE_TENTATIVAS);
                resultado = operacao();
            }
            _ => break,
        }
    }
    resultado
}

fn invalido_livre(caminho: &Path) -> PathBuf {
    let primeiro = com_sufixo(caminho, "invalido");
    if !primeiro.exists() {
        return primeiro;
    }
    (2u32..)
        .map(|n| com_sufixo(caminho, &format!("invalido-{n}")))
        .find(|c| !c.exists())
        .unwrap_or(primeiro)
}

fn com_sufixo(caminho: &Path, sufixo: &str) -> PathBuf {
    let mut nome = caminho.as_os_str().to_os_string();
    nome.push(".");
    nome.push(sufixo);
    PathBuf::from(nome)
}

fn sem_bom(texto: &str) -> &str {
    texto.trim_start_matches('\u{feff}')
}

#[cfg(test)]
mod testes {
    use super::*;

    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let pasta =
                std::env::temp_dir().join(format!("kontro-teste-{}-{nome}", std::process::id()));
            let _ = std::fs::remove_dir_all(&pasta);
            std::fs::create_dir_all(&pasta).unwrap();
            Pasta(pasta)
        }

        fn arquivo(&self, nome: &str) -> PathBuf {
            self.0.join(nome)
        }

        fn nomes(&self) -> Vec<String> {
            let mut nomes: Vec<String> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
                .collect();
            nomes.sort();
            nomes
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn numero(texto: &str) -> Option<i32> {
        texto.parse().ok()
    }

    #[test]
    fn gravar_troca_o_conteudo_e_nao_deixa_temporario() {
        let pasta = Pasta::nova("gravar");
        let destino = pasta.arquivo("history.json");
        gravar_em(&destino, "1").unwrap();
        gravar_em(&destino, "2").unwrap();
        assert_eq!(std::fs::read_to_string(&destino).unwrap(), "2");
        assert_eq!(pasta.nomes(), vec!["history.json"]);
    }

    #[test]
    fn a_gravacao_que_falha_nao_estraga_o_que_havia() {
        let pasta = Pasta::nova("falha");
        let destino = pasta.arquivo("history.json");
        std::fs::create_dir_all(destino.join("ocupado")).unwrap();
        assert!(gravar_em(&destino, "1").is_err());
        assert_eq!(pasta.nomes(), vec!["history.json"]);
        assert!(destino.join("ocupado").exists());
    }

    #[test]
    fn arquivo_que_nao_existe_e_diferente_de_arquivo_que_nao_abre() {
        let pasta = Pasta::nova("motivos");
        assert_eq!(carregar_de(&pasta.arquivo("nada.json"), numero), Carga::Ausente);

        let preso = pasta.arquivo("preso.json");
        std::fs::create_dir_all(&preso).unwrap();
        assert_eq!(carregar_de(&preso, numero), Carga::Indisponivel);
        assert_eq!(pasta.nomes(), vec!["preso.json"], "erro de leitura nao mexe no arquivo");
    }

    #[test]
    fn o_ilegivel_vira_copia_sem_apagar_a_anterior() {
        let pasta = Pasta::nova("invalido");
        let caminho = pasta.arquivo("history.json");
        for conteudo in ["{\"jogos\":[", "\0\0\0\0"] {
            std::fs::write(&caminho, conteudo).unwrap();
            assert_eq!(carregar_de(&caminho, numero), Carga::Ilegivel);
        }
        assert_eq!(pasta.nomes(), vec!["history.json.invalido", "history.json.invalido-2"]);
        let primeira = std::fs::read_to_string(pasta.arquivo("history.json.invalido")).unwrap();
        assert_eq!(primeira, "{\"jogos\":[");
    }

    #[test]
    fn a_marca_de_ordem_de_bytes_nao_torna_o_arquivo_ilegivel() {
        let pasta = Pasta::nova("bom");
        let caminho = pasta.arquivo("n.json");
        std::fs::write(&caminho, "\u{feff}42").unwrap();
        assert_eq!(carregar_de(&caminho, numero), Carga::Pronta(42));
    }
}
