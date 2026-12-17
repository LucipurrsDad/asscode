//! The built-in secret guard: file and folder names that usually hold secrets (keys, recovery codes, tokens,
//! credentials). File tools withhold their contents unless the policy lists the path in `secrets_allowed`.
use std::path::{Component, Path};

/// Folders whose whole contents are secret.
const SECRET_DIRS: [&str; 7] = [".ssh", ".gnupg", ".password-store", "keyrings", ".aws", ".kube", ".docker"];

/// Whether a workspace-relative path looks like a secret (by its name or a folder it is in).
pub fn looks_secret(relative: &Path) -> bool {
    let parts: Vec<String> = relative
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    let Some(name) = parts.last() else { return false };
    parts.iter().any(|part| SECRET_DIRS.contains(&part.as_str())) || secret_name(name)
}

/// Whether a folder name is one whose whole contents are secret (`.ssh`, `.gnupg`, ...), whatever the files in it are
/// called. Other folders with secret-looking names (a `token` folder of style sheets) hold ordinary files.
pub fn secret_folder(name: &std::ffi::OsStr) -> bool {
    SECRET_DIRS.contains(&name.to_string_lossy().to_ascii_lowercase().as_str())
}

/// Whether one file or folder name looks like a secret (for walks that never enter secret folders, where the name
/// alone decides). Same result as `looks_secret` on a path whose folders are not secret.
pub fn name_looks_secret(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    SECRET_DIRS.contains(&name.as_str()) || secret_name(&name)
}

fn secret_name(name: &str) -> bool {
    // Examples and public halves are not secret.
    let harmless = [".example", ".sample", ".template", ".dist", ".pub"];
    if harmless.iter().any(|suffix| name.ends_with(suffix)) {
        return false;
    }
    let exact = [
        ".env",
        ".netrc",
        ".pypirc",
        ".npmrc",
        ".git-credentials",
        ".pgpass",
        "credentials",
        "credentials.json",
        "credentials.toml",
        "credentials.yaml",
        "credentials.yml",
        "secrets.json",
        "secrets.toml",
        "secrets.yaml",
        "secrets.yml",
        "auth.json",
        "token",
        "capability-token",
        "token.json",
        "tokens.json",
        "client_secret.json",
        "service-account.json",
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        "known_hosts",
        "authorized_keys",
    ];
    if exact.contains(&name) {
        return true;
    }
    let extensions = [".key", ".p12", ".pfx", ".keystore", ".jks", ".kdbx", ".gpg", ".asc", ".ovpn", ".token"];
    if extensions.iter().any(|extension| name.ends_with(extension)) {
        return true;
    }
    // .pem is mostly public certificates (CA bundles that tools need); hidden only when it names a private key.
    if name.ends_with(".pem") && ["key", "priv", "secret", "id_"].iter().any(|word| name.contains(word)) {
        return true;
    }
    if name.starts_with(".env.")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
    {
        return true;
    }
    // Source code and documentation *about* keys (apiKeyIdentity.js, load-api-key-error.ts, private_key.rs) is not a key.
    let code = [
        ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".map", ".py", ".rs", ".go", ".java", ".kt", ".cs", ".c", ".cc",
        ".cpp", ".h", ".hpp", ".rb", ".php", ".swift", ".lua", ".dart", ".scala", ".vue", ".svelte", ".html", ".css",
        ".md",
    ];
    if code.iter().any(|extension| name.ends_with(extension)) {
        return false;
    }
    let words = [
        "recovery-codes",
        "recovery_codes",
        "recoverycodes",
        "backup-codes",
        "backup_codes",
        "recovery-key",
        "recovery_key",
        "seed-phrase",
        "seed_phrase",
        "private-key",
        "private_key",
        "api-key",
        "api_key",
        "apikey",
    ];
    words.iter().any(|word| name.contains(word))
}

/// The owner's rule files: the instructions every model is given (AssCode feeds AGENTS.md and CLAUDE.md to models, and
/// a project's GEMINI.md, .cursorrules, .cursor/rules and .claude/rules when the owner shares those apps' context; the
/// CLIs read CLAUDE.local.md and AGENTS.override.md too). Models may read them but never change them.
pub fn is_rules_file(relative: &Path) -> bool {
    let parts: Vec<String> = relative
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    let named = parts.last().is_some_and(|name| {
        matches!(
            name.as_str(),
            "agents.md" | "claude.md" | "claude.local.md" | "agents.override.md" | "gemini.md" | ".cursorrules"
        )
    });
    named
        || parts.windows(2).enumerate().any(|(index, pair)| {
            index + 2 < parts.len() && matches!(pair[0].as_str(), ".cursor" | ".claude") && pair[1] == "rules"
        })
}

#[cfg(test)]
mod tests {
    use super::{is_rules_file, looks_secret};
    use std::path::Path;

    #[test]
    fn rule_files_are_recognised() {
        for rules in [
            "AGENTS.md",
            "CLAUDE.md",
            "projects/game/AGENTS.md",
            "Agents.md",
            "x/CLAUDE.local.md",
            "AGENTS.override.md",
            "game/GEMINI.md",
            ".cursorrules",
            "game/.cursor/rules/ui/style.mdc",
            ".claude/rules/tests.md",
        ] {
            assert!(is_rules_file(Path::new(rules)), "{rules}");
        }
        for plain in [
            "README.md",
            "agents/notes.md",
            "SESSION.md",
            "AGENTS.md.bak",
            "docs/claude-tips.md",
            ".cursor/rules",
            "rules/a.md",
        ] {
            assert!(!is_rules_file(Path::new(plain)), "{plain}");
        }
    }

    #[test]
    fn secrets_are_recognised() {
        for secret in [
            "github-recovery-codes.txt",
            ".env",
            ".env.local",
            "config/.env.production",
            "certs/server-key.pem",
            "private.pem",
            "tls.key",
            "id_rsa",
            "id_ed25519",
            ".ssh/config",
            "home/.gnupg/pubring.kbx",
            "auth.json",
            ".git-credentials",
            "Backup_Codes.txt",
            "steam-api-key.txt",
            "vault.kdbx",
            ".aws/credentials",
            "api_key.txt",
            "openai-api-key",
            "private_key",
            "api_key.json",
            "recovery-codes.md.txt",
        ] {
            assert!(looks_secret(Path::new(secret)), "{secret} should be hidden");
        }
        for plain in [
            ".env.example",
            "id_rsa.pub",
            "README.md",
            "src/keyboard.rs",
            "keys/README.md",
            "Cargo.toml",
            "monkey.png",
            "token_bucket.rs",
            "docs/environment.md",
            "SESSION.md",
            "certifi/cacert.pem",
            "ssl_cert.pem",
            "trustedroots/codesignctl.pem",
            "@smithy/types/dist-es/identity/apiKeyIdentity.js",
            "src/errors/load-api-key-error.ts",
            "auth/HttpApiKeyAuth.d.ts",
            "httpApiKeyAuth.js.map",
            "src/private_key.rs",
            "docs/api-key-setup.md",
        ] {
            assert!(!looks_secret(Path::new(plain)), "{plain} should be visible");
        }
    }
}

#[cfg(test)]
mod scan {
    /// Lists what the guard hides under $ASSCODE_SCAN (manual check of a real folder).
    #[test]
    #[ignore = "manual: scans the folder named in ASSCODE_SCAN"]
    fn scan_folder() {
        let Some(root) = std::env::var_os("ASSCODE_SCAN").map(std::path::PathBuf::from) else { return };
        let started = std::time::Instant::now();
        let (mut seen, mut hidden) = (0usize, Vec::new());
        let mut pending = vec![std::path::PathBuf::new()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(root.join(&dir)) else { continue };
            for entry in entries.flatten() {
                seen += 1;
                let relative = dir.join(entry.file_name());
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_symlink() || relative.starts_with(".git") {
                    continue;
                }
                if super::looks_secret(&relative) {
                    hidden.push(relative)
                } else if kind.is_dir() {
                    pending.push(relative)
                }
            }
        }
        println!("SCAN {} entries in {:?}; hidden {}:", seen, started.elapsed(), hidden.len());
        for path in hidden.iter().take(40) {
            println!("  {}", path.display());
        }
    }
}
