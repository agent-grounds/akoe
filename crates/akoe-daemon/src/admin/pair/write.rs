//! What a confirmed pairing writes: the account's file with its verified
//! identity and confirmed scope, and its app password beside its other
//! credentials (§FS-privacy.1, §FS-privacy.2.1, §FS-record.7.3).
//!
//! The account's file is written whole and the configuration loaded again;
//! one that does not load is put back as it was, so a pairing never leaves a
//! configuration `akoed` would refuse at its next start. The password goes to
//! `~/.secrets/akoe/<account>/secret`, the directory `0700` and the file
//! `0600`, replaced in one rename, and is written nowhere else.

use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

use akoe_config::{Config, Layout};
use akoe_rpc::RpcError;

use super::refused;
use crate::adapters::SECRET_FILE;

/// Writes `account`'s file and answers the configuration it makes; one that
/// does not load is refused, with the old file put back.
pub(super) fn account_file(
    layout: &Layout,
    account: &akoe_config::Account,
) -> Result<Config, RpcError> {
    let path = layout.account_file(&account.name);
    let before = fs::read_to_string(&path).ok();
    let failed = |e: io::Error| RpcError::internal(format!("the account's file: {e}"));
    layout.write_account(account).map_err(failed)?;
    match Config::load(layout) {
        Ok(config) => Ok(config),
        Err(e) => {
            match &before {
                Some(text) => fs::write(&path, text).map_err(failed)?,
                None => fs::remove_file(&path).map_err(failed)?,
            }
            Err(refused(format!(
                "the confirmed scope does not load; nothing written:\n{e}"
            )))
        }
    }
}

/// Writes the account's secret, replacing any earlier one in one rename.
pub(super) fn secret(
    layout: &Layout,
    account: &akoe_model::AccountName,
    secret: &str,
) -> io::Result<PathBuf> {
    let dir = layout.secrets_dir(account);
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let path = dir.join(SECRET_FILE);
    let tmp = dir.join(format!(".{SECRET_FILE}.new"));
    let _ = fs::remove_file(&tmp);
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(secret.as_bytes())?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_secret_is_the_accounts_alone() {
        let home = tempfile::tempdir().unwrap();
        let layout = Layout::new(home.path());
        let account = "mail-small".parse().unwrap();
        let path = secret(&layout, &account, "app-password").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "app-password\n");
        let mode = |p: &std::path::Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        secret(&layout, &account, "rotated").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "rotated\n");
    }
}
