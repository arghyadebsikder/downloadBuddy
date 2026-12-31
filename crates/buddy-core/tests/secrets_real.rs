//! Uses this computer's real credential store (under its own account), so it is not run by default:
//!   cargo test -p buddy-core --test secrets_real -- --ignored
use buddy_core::Config;

#[test]
#[ignore]
fn the_proxy_password_is_not_written_to_the_settings_file() {
    std::env::set_var("BUDDY_VAULT_ACCOUNT", "proxy-test");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let full = "http://me:s3cret-pass@proxy.test:8080";
    let mut cfg = Config {
        proxy_mode: "manual".into(),
        proxy_url: full.into(),
        ..Default::default()
    };
    cfg.save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("s3cret-pass"), "{text}");
    assert_eq!(Config::load(&file).proxy_url, full);
    // Taking the login out forgets the password.
    cfg.proxy_url = "http://proxy.test:8080".into();
    cfg.save(&file).unwrap();
    assert_eq!(Config::load(&file).proxy_url, cfg.proxy_url);
}
