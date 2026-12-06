//! Loading a configuration from texts, for the tests of the configuration files
//! (§FS-privacy.2.1, §FS-interfaces.2.3).

#![allow(dead_code)]

use std::path::Path;

use akoe_config::{Config, ConfigError};

/// The directory the texts pretend to be in.
pub const DIR: &str = "/var/lib/akoe/.config/akoe";

/// The configuration `main` and `accounts` declare; panics on a problem.
pub fn load(main: &str, accounts: &[(&str, &str)]) -> Config {
    match Config::from_texts(Path::new(DIR), Some(main), accounts) {
        Ok(c) => c,
        Err(e) => panic!("{e}"),
    }
}

/// The problems of a configuration that must not load.
pub fn fails(main: &str, accounts: &[(&str, &str)]) -> ConfigError {
    match Config::from_texts(Path::new(DIR), Some(main), accounts) {
        Ok(_) => panic!("loaded a configuration that has a problem"),
        Err(e) => e,
    }
}

/// `akoe.toml` listing `accounts`.
pub fn main_listing(accounts: &[&str]) -> String {
    let quoted: Vec<String> = accounts.iter().map(|a| format!("\"{a}\"")).collect();
    format!("accounts = [{}]\n", quoted.join(", "))
}

/// A minimal mail account file with one scope under `provider`.
pub fn mail_account(provider: &str, extra: &str) -> String {
    format!(
        "network = \"mail\"\n{extra}\n[mail]\naddress = \"owner@example.org\"\n\
         imap = {{ host = \"imap.example.org\" }}\n\n[[scope]]\nprovider = \"{provider}\"\n\
         folders = [\"INBOX\"]\nsent = \"Sent\"\narchive = \"Archive\"\n\
         selection = \"all-delivered\"\n"
    )
}

/// The account `name` of `c`; panics where `c` has none.
pub fn account<'c>(c: &'c akoe_config::Config, name: &str) -> &'c akoe_config::Account {
    c.account(&name.parse().unwrap()).unwrap()
}
