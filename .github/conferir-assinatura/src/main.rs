use std::process::ExitCode;

use minisign_verify::{PublicKey, Signature};

fn conferir(chave: &str, assinatura: &str, pacote: &str) -> Result<(), String> {
    let ler = |caminho: &str| {
        std::fs::read_to_string(caminho).map_err(|e| format!("nao consegui ler {caminho}: {e}"))
    };
    let chave = PublicKey::decode(&ler(chave)?).map_err(|e| format!("chave publica: {e}"))?;
    let assinatura =
        Signature::decode(&ler(assinatura)?).map_err(|e| format!("assinatura: {e}"))?;
    let dados = std::fs::read(pacote).map_err(|e| format!("nao consegui ler {pacote}: {e}"))?;
    chave.verify(&dados, &assinatura, true).map_err(|e| format!("{pacote}: {e}"))
}

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let [chave, assinatura, pacote] = argumentos.as_slice() else {
        eprintln!("uso: conferir-assinatura <chave.pub> <assinatura> <pacote>");
        return ExitCode::from(2);
    };
    match conferir(chave, assinatura, pacote) {
        Ok(()) => {
            println!("a assinatura de {pacote} confere");
            ExitCode::SUCCESS
        }
        Err(motivo) => {
            eprintln!("{motivo}");
            ExitCode::FAILURE
        }
    }
}
