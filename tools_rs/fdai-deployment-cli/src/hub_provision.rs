//! Azure deployment of the signed images that a Release Hub publishes.
//!
//! The Release signature is verified before any Azure effect, by the same `fdai-hub` command that
//! the deployment script and Lifecycle Hub use. The deployment then runs from a checkout of the exact
//! signed source commit, because the images, manifests, and migrations must belong together.
#![forbid(unsafe_code)]

use crate::azure_provision::{
    build_source_deploy_script_args, run_deploy_script, CliError, ProvisionAzurePlan,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const DEFAULT_RELEASE_HUB_URL: &str = "https://hub.msfdai.com";
pub const DEFAULT_RELEASE_CHANNEL: &str = "RELEASE";

const VERIFIER_ENV: &str = "FDAI_ENROLLMENT_HELPER";
const NOTHING_CHANGED: &str = "Nothing was changed in Azure, and no source build was started.";

/// The verified fields that the deployment needs. The script verifies the Release again itself.
#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
struct SignedRelease {
    release_version: String,
    source_commit: String,
}

/// Accepts an origin only: HTTPS, no credentials, path, or query.
pub fn is_https_origin(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|host| {
        !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
    })
}

/// Converts an Ed25519 public key PEM to the base64 of its raw 32 bytes, the form `fdai-hub` reads.
fn release_public_key_b64(pem: &str) -> Option<String> {
    const SPKI_ED25519: [u8; 12] = [
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    let body = pem
        .trim()
        .strip_prefix("-----BEGIN PUBLIC KEY-----")?
        .strip_suffix("-----END PUBLIC KEY-----")?;
    let der = STANDARD
        .decode(body.split_whitespace().collect::<String>())
        .ok()?;
    let raw = der.strip_prefix(&SPKI_ED25519)?;
    (raw.len() == 32).then(|| STANDARD.encode(raw))
}

fn read_public_key(plan: &ProvisionAzurePlan) -> Result<String, CliError> {
    let Some(path) = plan.hub_public_key.as_ref() else {
        return Err(CliError::usage(
            "Release Hub deployment requires --hub-public-key <trusted-public.pem> (or FDAI_HUB_PUBLIC_KEY). Refusing to fall back to --source; pass --source . explicitly for source builds.",
        ));
    };
    let pem = std::fs::read_to_string(path).map_err(|e| {
        CliError::runtime(format!(
            "unable to read the trusted Release Hub public key {}: {e}. Refusing to fall back to --source.",
            path.display()
        ))
    })?;
    release_public_key_b64(&pem).ok_or_else(|| {
        CliError::runtime(format!(
            "file {} is not an Ed25519 public key in PEM form. Never supply a private key.",
            path.display()
        ))
    })
}

/// Finds `fdai-hub`: the configured program, then the one on PATH, then a build of this checkout.
fn release_verifier(checkout: &Path) -> Result<PathBuf, CliError> {
    if let Some(configured) = std::env::var_os(VERIFIER_ENV).filter(|value| !value.is_empty()) {
        return std::fs::canonicalize(&configured).map_err(|e| {
            CliError::runtime(format!(
                "{VERIFIER_ENV} names {}, which can't be used: {e}",
                PathBuf::from(&configured).display()
            ))
        });
    }
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join("fdai-hub"))
            .find(|candidate| candidate.is_file())
    });
    if let Some(found) = on_path {
        return std::fs::canonicalize(&found).map_err(|e| {
            CliError::runtime(format!("unable to use {}: {e}", found.display()))
        });
    }
    eprintln!("[fdaictl] Building fdai-hub from this checkout to verify the Release signature...");
    let build = Command::new("cargo")
        .args(["build", "--locked", "-p", "fdai-hub", "--bin", "fdai-hub"])
        .arg("--message-format=json-render-diagnostics")
        .current_dir(checkout)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| CliError::runtime(format!("failed to start cargo to build fdai-hub: {e}")))?;
    let executable = String::from_utf8_lossy(&build.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|message| message["executable"].as_str().map(PathBuf::from))
        .find(|path| path.file_stem().is_some_and(|name| name == "fdai-hub"));
    match executable {
        Some(path) if build.status.success() => Ok(path),
        _ => Err(CliError::runtime(format!(
            "could not build fdai-hub, which verifies the Release signature. {NOTHING_CHANGED}"
        ))),
    }
}

fn verify_release(
    verifier: &Path,
    environment: &[(&str, &str)],
    hub_url: &str,
    channel: &str,
    version: &str,
) -> Result<SignedRelease, CliError> {
    let output = Command::new(verifier)
        .args(["verify-installation-release", hub_url, channel, version])
        .envs(environment.iter().copied())
        .output()
        .map_err(|e| CliError::runtime(format!("failed to start {}: {e}", verifier.display())))?;
    if !output.status.success() {
        return Err(CliError::runtime(format!(
            "no Release on {hub_url} passed verification (channel={channel}, version={}): {} {NOTHING_CHANGED}",
            if version.is_empty() { "latest" } else { version },
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    serde_json::from_slice::<SignedRelease>(&output.stdout)
        .ok()
        .filter(|release| {
            release.source_commit.len() == 40
                && release.source_commit.bytes().all(|b| b.is_ascii_hexdigit())
                && !release.release_version.is_empty()
        })
        .ok_or_else(|| {
            CliError::runtime(format!(
                "{} returned no usable Release. {NOTHING_CHANGED}",
                verifier.display()
            ))
        })
}

fn git(checkout: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(checkout)
        .args(args)
        .output()
        .map_err(|e| format!("failed to start git: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// True when `checkout` holds exactly `commit`, with no local change to tracked files or migrations.
fn is_exact_checkout(checkout: &Path, commit: &str) -> bool {
    let unchanged = |args: &[&str]| git(checkout, args).is_ok_and(|changes| changes.is_empty());
    git(checkout, &["rev-parse", "--verify", "HEAD"]).is_ok_and(|head| head == commit)
        && unchanged(&["status", "--porcelain", "--untracked-files=no"])
        && unchanged(&[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignored=matching",
            "--",
            "migrations",
        ])
}

/// Returns a checkout of the signed commit: this one, or a separate Git worktree beside it.
fn release_checkout(checkout: &Path, commit: &str) -> Result<PathBuf, CliError> {
    if is_exact_checkout(checkout, commit) {
        return Ok(checkout.to_path_buf());
    }
    let worktree = checkout.join(".fdai/release-checkouts").join(commit);
    if !worktree.exists() {
        let path = worktree.display().to_string();
        git(checkout, &["worktree", "add", "--detach", &path, commit]).map_err(|reason| {
            CliError::runtime(format!(
                "could not check out the signed Release commit {commit}: {reason}. Run `git -C {} fetch origin {commit}` and try again. {NOTHING_CHANGED}",
                checkout.display()
            ))
        })?;
        eprintln!("[fdaictl] Checked out the signed Release commit in {path}");
    }
    if is_exact_checkout(&worktree, commit) {
        return Ok(worktree);
    }
    Err(CliError::runtime(format!(
        "{0} doesn't hold the unmodified Release commit {commit}. Run `git -C {1} worktree remove --force {0}` and try again. {NOTHING_CHANGED}",
        worktree.display(),
        checkout.display()
    )))
}

pub fn execute_hub_provision(
    checkout: &Path,
    plan: &ProvisionAzurePlan,
) -> Result<String, CliError> {
    let public_key = read_public_key(plan)?;
    let checkout = std::fs::canonicalize(checkout)
        .ok()
        .filter(|root| root.join("Cargo.toml").is_file())
        .ok_or_else(|| {
            CliError::runtime(format!(
                "{} is not an FDAI checkout (it has no Cargo.toml)",
                checkout.display()
            ))
        })?;
    let hub_url = plan.hub_url.as_deref().unwrap_or(DEFAULT_RELEASE_HUB_URL);
    let channel = plan
        .hub_channel
        .as_deref()
        .unwrap_or(DEFAULT_RELEASE_CHANNEL);
    let verifier = release_verifier(&checkout)?;
    let verifier_path = verifier.display().to_string();
    let environment = [
        ("FDAI_CUSTOMER_RELEASE_HUB_ORIGIN", hub_url),
        ("FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64", public_key.as_str()),
        (VERIFIER_ENV, verifier_path.as_str()),
    ];
    let requested = plan.hub_release.as_deref().unwrap_or_default();
    let release = verify_release(&verifier, &environment, hub_url, channel, requested)?;
    println!(
        "[fdaictl] Verified signed Release {} from {hub_url} (channel={channel}, source_commit={})",
        release.release_version, release.source_commit
    );
    let root = release_checkout(&checkout, &release.source_commit)?;
    let mut args = build_source_deploy_script_args(plan);
    for (flag, value) in [
        ("--release-hub-url", hub_url),
        ("--channel", channel),
        ("--release-version", release.release_version.as_str()),
    ] {
        args.extend([String::from(flag), String::from(value)]);
    }
    run_deploy_script(&root, &args, &environment, plan.dry_run)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    const PEM: &str = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAAAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=\n-----END PUBLIC KEY-----\n";

    #[test]
    fn public_key_must_be_an_ed25519_public_key() {
        let raw: Vec<u8> = (0..32).collect();
        assert_eq!(release_public_key_b64(PEM), Some(STANDARD.encode(raw)));
        for rejected in [
            "",
            "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA\n-----END PUBLIC KEY-----\n",
            "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n",
        ] {
            assert_eq!(release_public_key_b64(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn release_hub_must_be_a_bare_https_origin() {
        assert!(is_https_origin(DEFAULT_RELEASE_HUB_URL));
        for rejected in [
            "http://hub.example.com",
            "https://",
            "https://user@hub.example.com",
            "https://hub.example.com/path",
        ] {
            assert!(!is_https_origin(rejected), "{rejected}");
        }
    }

    fn run_git(root: &Path, args: &[&str]) -> String {
        let mut full = vec!["-c", "user.name=t", "-c", "user.email=t@example.com"];
        full.extend(args);
        git(root, &full).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
    }

    /// A clone whose first commit is the Release and whose second commit is newer development.
    fn clone_with_release(name: &str) -> (PathBuf, String) {
        let root = std::env::temp_dir().join(format!("fdai-hub-provision-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let scripts = root.join("scripts/deployment/azure");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::create_dir_all(root.join("migrations")).unwrap();
        std::fs::write(root.join("migrations/1.sql"), "SELECT 1;\n").unwrap();
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        std::fs::write(root.join(".gitignore"), ".fdai/\n*.out\n*.pem\nverifier\n").unwrap();
        std::fs::write(
            scripts.join("deploy-console-azure.sh"),
            "#!/usr/bin/env bash\nroot=\"$(cd \"$(dirname \"$0\")/../../..\" && pwd)\"\n{ echo \"args: $*\"; echo \"root: $root\"; env | grep -E '^FDAI_(CUSTOMER_RELEASE|ENROLLMENT)' | sort; } >\"${root%/.fdai/*}/deploy.out\"\n",
        )
        .unwrap();
        run_git(&root, &["init", "-q"]);
        run_git(&root, &["add", "."]);
        run_git(&root, &["commit", "-q", "-m", "release"]);
        let release = run_git(&root, &["rev-parse", "HEAD"]);
        std::fs::write(root.join("newer"), "").unwrap();
        run_git(&root, &["add", "."]);
        run_git(&root, &["commit", "-q", "-m", "newer"]);
        std::fs::write(root.join("hub.pem"), PEM).unwrap();
        (std::fs::canonicalize(root).unwrap(), release)
    }

    fn verifier(root: &Path, body: &str) -> PathBuf {
        let path = root.join("verifier");
        std::fs::write(&path, format!("#!/usr/bin/env bash\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    #[test]
    fn a_newer_clone_deploys_from_the_signed_commit_with_the_verified_release() {
        let (root, commit) = clone_with_release("deploy");
        let fake = verifier(
            &root,
            &format!("[[ \"$*\" == 'verify-installation-release https://hub.example.com RELEASE ' ]] || exit 9\necho '{{\"release_version\":\"1.2.3\",\"registry\":\"r.example.com\",\"source_commit\":\"{commit}\",\"images\":{{}}}}'"),
        );
        let environment = [("FDAI_CUSTOMER_RELEASE_HUB_ORIGIN", "https://hub.example.com")];
        let release = verify_release(&fake, &environment, "https://hub.example.com", "RELEASE", "").unwrap();
        assert_eq!(release.release_version, "1.2.3");

        let deploy_root = release_checkout(&root, &release.source_commit).unwrap();
        assert_eq!(deploy_root, root.join(".fdai/release-checkouts").join(&commit));
        assert!(!deploy_root.join("newer").exists());
        // A second run reuses the same checkout, and the user's clone stays as it was.
        assert_eq!(release_checkout(&root, &commit).unwrap(), deploy_root);
        assert_eq!(run_git(&root, &["status", "--porcelain"]), "");

        run_deploy_script(&deploy_root, &[String::from("--dry-run")], &environment, true).unwrap();
        let seen = std::fs::read_to_string(root.join("deploy.out")).unwrap();
        assert!(seen.contains("args: --dry-run\n"), "{seen}");
        assert!(seen.contains(&format!("root: {}\n", deploy_root.display())), "{seen}");
        assert!(seen.contains("FDAI_CUSTOMER_RELEASE_HUB_ORIGIN=https://hub.example.com\n"), "{seen}");

        std::fs::write(deploy_root.join("migrations/2.sql"), "").unwrap();
        let changed = release_checkout(&root, &commit).unwrap_err();
        assert!(changed.message.contains("worktree remove"), "{}", changed.message);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failed_verification_or_missing_commit_stops_before_deployment() {
        let (root, _) = clone_with_release("refuse");
        let fake = verifier(&root, "echo 'signature mismatch' >&2; exit 1");
        let refused = verify_release(&fake, &[], "https://hub.example.com", "DEV", "").unwrap_err();
        assert_eq!(refused.exit_code, 1);
        assert!(refused.message.contains("signature mismatch"));
        assert!(refused.message.contains("Nothing was changed in Azure"));

        let absent = "0123456789012345678901234567890123456789";
        let missing = release_checkout(&root, absent).unwrap_err();
        assert!(missing.message.contains(&format!("fetch origin {absent}")), "{}", missing.message);
        assert!(!root.join("deploy.out").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
