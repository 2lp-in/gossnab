//! Testes da reconciliação GitHub por polling (spec-94, emenda do
//! #151): o dono consultado vem do slug de cada repo catalogado e as
//! check suites são consultadas por commit — nunca pela constante
//! antiga nem pela forma repo-wide, que responde 404.

use gossnab::github_webhook::{
    check_suites_url, commits_url, github_owner_from_slug, github_reconcile_targets,
    parse_commits_response, with_github_api_base,
};
use gossnab::models::RepoEntry;

#[test]
fn dono_do_espelho_vem_do_slug_do_repo_catalogado() {
    assert_eq!(github_owner_from_slug("2lp-in/mojuba"), Some("2lp-in"));
    assert_eq!(github_owner_from_slug("2lp-in/gossnab"), Some("2lp-in"));
    assert_eq!(github_owner_from_slug("lumen/lauda"), Some("lumen"));
}

#[test]
fn slug_sem_dono_e_recusado() {
    assert_eq!(github_owner_from_slug("mojuba"), None);
    assert_eq!(github_owner_from_slug("/mojuba"), None);
    assert_eq!(github_owner_from_slug("2lp-in/"), None);
    assert_eq!(github_owner_from_slug(""), None);
}

#[test]
fn alvos_da_reconciliacao_usam_o_dono_de_cada_slug() {
    let repos = vec![
        RepoEntry {
            name: "mojuba".to_string(),
            slug: "2lp-in/mojuba".to_string(),
            ..Default::default()
        },
        RepoEntry {
            name: "lauda".to_string(),
            slug: "lumen/lauda".to_string(),
            ..Default::default()
        },
        RepoEntry {
            name: "mojuba".to_string(),
            slug: "2lp-in/mojuba".to_string(),
            ..Default::default()
        },
        RepoEntry {
            name: "orfao".to_string(),
            slug: "orfao".to_string(),
            ..Default::default()
        },
    ];
    let targets = github_reconcile_targets(&repos);
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].owner, "2lp-in");
    assert_eq!(targets[0].repo, "mojuba");
    assert_eq!(targets[1].owner, "lumen");
    assert_eq!(targets[1].repo, "lauda");
}

#[test]
fn url_das_check_suites_e_por_commit() {
    assert_eq!(
        check_suites_url(
            "2lp-in",
            "mojuba",
            "7ffc394b7677d3a325443ced1caa24fbed400531"
        ),
        "https://api.github.com/repos/2lp-in/mojuba/commits/7ffc394b7677d3a325443ced1caa24fbed400531/check-suites"
    );
}

#[test]
fn url_dos_commits_recentes_monta_a_lista_paginada() {
    assert_eq!(
        commits_url("2lp-in", "mojuba", 10),
        "https://api.github.com/repos/2lp-in/mojuba/commits?per_page=10"
    );
}

#[test]
fn parse_dos_commits_extrai_os_shas_em_ordem() {
    let body = serde_json::json!([
        {"sha": "7ffc394b7677d3a325443ced1caa24fbed400531"},
        {"sha": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
        {"commit": {"message": "sem sha no topo"}},
        {"sha": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}
    ]);
    assert_eq!(
        parse_commits_response(&body),
        vec![
            "7ffc394b7677d3a325443ced1caa24fbed400531".to_string(),
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string()
        ]
    );
}

#[test]
fn base_da_api_vazia_ou_so_espacos_e_ignorada() {
    // Mutação (ph7): a guarda `!base.trim().is_empty()` de
    // with_github_api_base não pode virar `true` — env vazia ou só
    // de espaços NÃO é base, e a URL canônica sai intacta. Nenhum
    // outro teste deste binário lê essa env, então o exercício é
    // seguro aqui.
    let url = "https://api.github.com/repos/2lp-in/mojuba/commits?per_page=10";
    std::env::remove_var("GOSSNAB_GITHUB_API_BASE");
    assert_eq!(with_github_api_base(url), url);
    std::env::set_var("GOSSNAB_GITHUB_API_BASE", "");
    assert_eq!(with_github_api_base(url), url);
    std::env::set_var("GOSSNAB_GITHUB_API_BASE", "   ");
    assert_eq!(with_github_api_base(url), url);
    std::env::set_var("GOSSNAB_GITHUB_API_BASE", "http://127.0.0.1:9999/");
    assert_eq!(
        with_github_api_base(url),
        "http://127.0.0.1:9999/repos/2lp-in/mojuba/commits?per_page=10"
    );
    std::env::remove_var("GOSSNAB_GITHUB_API_BASE");
}

#[test]
fn parse_dos_commits_aceita_lista_vazia_e_corpo_sem_lista() {
    assert!(parse_commits_response(&serde_json::json!([])).is_empty());
    assert!(parse_commits_response(&serde_json::json!({"total_count": 0})).is_empty());
    assert!(parse_commits_response(&serde_json::json!(null)).is_empty());
}
