//! Reconciliação GitHub ponta a ponta, hermética (spec-94, emenda
//! do #151): um servidor HTTP local faz o papel da API do GitHub
//! (base trocada pela env `GOSSNAB_GITHUB_API_BASE`) e o tique real
//! roda contra ele — commits recentes, check suites por commit sob
//! o dono do slug catalogado e o despacho `publish-dev` nascendo
//! exatamente uma vez no banco temporário.

use gossnab::db::Database;
use gossnab::github_webhook::run_github_reconcile_tick;
use gossnab::models::{AppState, RepoEntry};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use tempfile::tempdir;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

#[tokio::test]
async fn tique_da_reconciliacao_despacha_uma_vez_pelo_caminho_por_commit() {
    // Servidor local: responde os dois passos da reconciliação e
    // grava os caminhos pedidos, na ordem.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local");
    let port = listener.local_addr().expect("porta").port();
    let paths = Arc::new(Mutex::new(Vec::<String>::new()));
    let paths_in_thread = paths.clone();
    // A thread do servidor é destacada de propósito (sem `join`):
    // se o código sob teste fizer menos pedidos que o esperado —
    // exatamente o que um mutante de corpo faz —, o teste tem que
    // FALHAR rápido na asserção, nunca travar esperando conexão.
    let _server = std::thread::spawn(move || {
        // Dois tiques × dois pedidos (commits, depois check-suites).
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone do stream"));
            let mut request_line = String::new();
            reader.read_line(&mut request_line).expect("linha do pedido");
            // Consome os headers até a linha vazia.
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("header");
                if line.trim().is_empty() {
                    break;
                }
            }
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .to_string();
            paths_in_thread
                .lock()
                .expect("mutex")
                .push(path.clone());
            let (status, body) = if path == "/repos/2lp-in/ficticio/commits?per_page=10" {
                ("200 OK", format!("[{{\"sha\":\"{}\"}}]", SHA))
            } else if path == format!("/repos/2lp-in/ficticio/commits/{}/check-suites", SHA)
            {
                (
                    "200 OK",
                    format!(
                        "{{\"total_count\":1,\"check_suites\":[{{\"head_sha\":\"{0}\",\"head_commit\":{{\"id\":\"{0}\"}},\"status\":\"completed\",\"conclusion\":\"success\"}}]}}",
                        SHA
                    ),
                )
            } else {
                ("404 Not Found", "{\"message\":\"Not Found\"}".to_string())
            };
            let response = format!(
                "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                status,
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("resposta");
            stream.flush().expect("flush");
        }
    });

    std::env::set_var(
        "GOSSNAB_GITHUB_API_BASE",
        format!("http://127.0.0.1:{}", port),
    );

    let dir = tempdir().expect("tempdir");
    let db = Arc::new(Database::open(&dir.path().join("t.db")).expect("db"));
    db.upsert_repos(&[RepoEntry {
        name: "ficticio".to_string(),
        forge: "gambi".to_string(),
        slug: "2lp-in/ficticio".to_string(),
        aliases: vec![],
        description: String::new(),
        topics: vec![],
        license: "GPL-3.0".to_string(),
        website: String::new(),
        is_upstream: true,
        is_mirror: false,
        open_tickets: None,
        ci_status: vec![],
        canonical_url: None,
        server_host: Some("gambi.2lp.in".to_string()),
    }])
    .expect("catálogo");
    let state = Arc::new(AppState {
        db: Some(db.clone()),
        ..Default::default()
    });

    // Dois tiques: o segundo prova a idempotência pelo caminho real.
    run_github_reconcile_tick(&state);
    run_github_reconcile_tick(&state);

    std::env::remove_var("GOSSNAB_GITHUB_API_BASE");

    // Espera limitada pelos 4 caminhos: com o código íntegro eles
    // já chegaram; com mutante, a espera vence e a asserção cai.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while paths.lock().expect("mutex").len() < 4 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let records = db
        .list_dispatches(None, None, Some("publish-dev"), 50)
        .expect("lista dispatches");
    assert_eq!(records.len(), 1, "exatamente um despacho publish-dev");
    assert_eq!(records[0].app, "ficticio");
    assert_eq!(records[0].version, SHA);
    assert_eq!(records[0].channel, "dev");
    let command = records[0].command.clone().unwrap_or_default();
    assert!(
        command.contains("publish crate")
            && command.contains("--repo 2lp-in/ficticio")
            && command.contains(&format!("--sha {}", SHA)),
        "comando do contrato registrado: {}",
        command
    );

    let expected_paths = vec![
        "/repos/2lp-in/ficticio/commits?per_page=10".to_string(),
        format!("/repos/2lp-in/ficticio/commits/{}/check-suites", SHA),
        "/repos/2lp-in/ficticio/commits?per_page=10".to_string(),
        format!("/repos/2lp-in/ficticio/commits/{}/check-suites", SHA),
    ];
    assert_eq!(
        *paths.lock().expect("mutex"),
        expected_paths,
        "a reconciliação consultou os commits e, por commit, as check-suites"
    );
}
