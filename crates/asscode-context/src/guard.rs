//! What is never read from a shared folder, whatever a glob says: credential files. Checked on the name of every part
//! of the path, and again on the real file when the path is a link.
use std::path::{Component, Path};

/// Credential files in any app's folder, on top of AssCode's own secret guard (`asscode_policy::secrets`).
const DENY: [&str; 6] = ["auth.json", ".credentials.json", ".env", "oauth_creds.json", "mcp-auth.json", "cookies"];

fn denied_name(name: &str, rule: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    if DENY.contains(&name.as_str()) || rule.iter().any(|deny| deny.eq_ignore_ascii_case(&name)) {
        return true;
    }
    if name.starts_with(".env.") || name.ends_with(".key") || name.ends_with(".pem") {
        return true;
    }
    // Token and sign-in stores under other names (oauth_token.json, credentials.db, auth.json.bak).
    let data = [".json", ".jsonc", ".toml", ".yaml", ".yml", ".db", ".sqlite", ".txt", ".bak", ".lock"]
        .iter()
        .any(|end| name.ends_with(end));
    let words = ["oauth", "credential", "auth.json", "token", "secret"];
    (data && words.iter().any(|word| name.contains(word)))
        || asscode_policy::secrets::name_looks_secret(std::ffi::OsStr::new(&name))
}

/// Whether any part of `path` is on the deny list.
pub fn denied(path: &Path, rule: &[&str]) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => denied_name(&name.to_string_lossy(), rule),
        _ => false,
    })
}

/// A folder for keys (.ssh, .gnupg, ...), or one inside it.
pub fn secret_folder(path: &Path) -> bool {
    path.components().any(|part| {
        matches!(part, Component::Normal(name)
            if [".ssh", ".gnupg", ".password-store", "keyrings", ".aws", ".kube", ".docker"].iter().any(|dir| name == *dir))
    })
}
