//! Checks repository files that name or mirror other files, so that a move or a removal can't leave
//! them behind: Korean translations, code owners, design routes, and the instructions that tell people
//! and agents which script to run.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Translations that never recorded which English version they follow. Someone has to compare them
/// first. Don't add to this list: remove a file from it when it has a `translation_source_sha`.
const NEVER_COMPARED: &[&str] = &[
    "docs/roadmap/architecture/temporal-dynamical-ontology-and-tiered-storage-ko.md",
    "docs/roadmap/change-management/commercial-change-management-integration-ko.md",
    "docs/roadmap/operations/cwe-compatibility-matrix-ko.md",
    "docs/roadmap/operations/vm-oob-deployment-forensic-inspection-ko.md",
    // Has no English original.
    "docs/roadmap/rules-and-detection/temporal-causal-risk-prediction-ko.md",
    "docs/user-guide/official-agent-leaderboards-ko.md",
];

const SHA_FIELD: &str = "translation_source_sha:";
const OWNERS: &str = ".github/CODEOWNERS";
const SURFACE: &str = "scripts/lib/framework-surface.txt";
const ROUTES: &str = "scripts/lib/design-routes.json";

/// Files, or folders with a final slash, that tell people and agents which script to run.
const INSTRUCTIONS: &[&str] = &[
    ".github/skills/",
    ".github/instructions/",
    ".github/prompts/",
    ".vscode/tasks.json",
    "scripts/README.md",
    "CONTRIBUTING.md",
    ROUTES,
];

/// Missing scripts that another branch already takes out of its instruction. Don't add to this list.
/// The branch `fix/install-paths` removes this one; delete the entry when it is merged.
const REMOVED_ELSEWHERE: &[(&str, &str)] = &[(
    ".github/skills/azure-deploy-runner/SKILL.md",
    "scripts/deployment/release/build-standalone-deployment-kit.sh",
)];

const PROGRAMS: &[&str] = &["sh", "py", "rs", "js", "mjs", "cjs", "ts", "ps1"];

/// The id that `git hash-object` gives a file with this content.
fn blob_id(content: &[u8]) -> String {
    let mut context = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    context.update(format!("blob {}\0", content.len()).as_bytes());
    context.update(content);
    context.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The value of the field in the front matter, or `None` without one.
fn recorded_sha(text: &str) -> Option<&str> {
    let front = text.strip_prefix("---\n")?.split("\n---").next()?;
    front.lines().find_map(|line| line.strip_prefix(SHA_FIELD)).map(str::trim)
}

fn is_translation(path: &str) -> bool {
    path.ends_with("-ko.md") && (path.starts_with("docs/") || path == "README-ko.md")
}

/// Records of the work stay English, and so does every file outside the documentation.
fn needs_translation(path: &str) -> bool {
    path.starts_with("docs/")
        && path.ends_with(".md")
        && !path.ends_with("-ko.md")
        && !path.starts_with("docs/roadmap-implementation/")
        && !path.starts_with("docs/internals/")
}

fn source_of(translation: &str) -> String {
    format!("{}.md", translation.trim_end_matches("-ko.md"))
}

fn report(what: &str, problems: &[String]) -> Result<(), String> {
    if problems.is_empty() {
        return Ok(());
    }
    Err(format!("{} {what}:\n  {}", problems.len(), problems.join("\n  ")))
}

/// Checks that every document has a Korean translation that names its present English version.
///
/// # Errors
/// Returns every translation that is behind, or that doesn't name a version.
pub fn check_translations(root: &Path) -> Result<usize, String> {
    let files = crate::ops::list_git_tracked_files(root)?;
    let mut problems = Vec::new();
    let mut checked = 0;
    for path in files.iter().filter(|path| is_translation(path)) {
        // A deleted file stays in the index until the deletion is staged.
        let Ok(text) = fs::read_to_string(root.join(path)) else { continue };
        let excused = NEVER_COMPARED.contains(&path.as_str());
        let source = source_of(path);
        let problem = match (fs::read(root.join(&source)), recorded_sha(&text)) {
            (Ok(content), Some(sha)) if blob_id(&content) == sha => None,
            (Ok(_), Some(_)) => Some(format!("{path}: {source} changed after this translation")),
            (Ok(_), None) => Some(format!("{path}: has no {SHA_FIELD}")),
            (Err(_), _) => Some(format!("{path}: {source} doesn't exist")),
        };
        checked += 1;
        match problem {
            Some(problem) if !excused => problems.push(problem),
            None if excused => problems.push(format!("{path}: remove it from NEVER_COMPARED")),
            _ => {}
        }
    }
    let known: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    for path in files.iter().filter(|path| needs_translation(path)) {
        let translation = format!("{}-ko.md", path.trim_end_matches(".md"));
        if !known.contains(translation.as_str()) {
            problems.push(format!("{path}: has no {translation}"));
        }
    }
    report(
        "translation(s) don't match. Update the Korean text first, then run \
         `cargo run -p fdai-xtask -- refresh-translation-sha <file-ko.md>...`",
        &problems,
    )?;
    Ok(checked)
}

/// Records the present English version in the named translations.
///
/// # Errors
/// Returns the first file that isn't a translation with an English original and the field.
pub fn refresh_translation_sha(root: &Path, paths: &[String]) -> Result<usize, String> {
    if paths.is_empty() {
        return Err(String::from("name the -ko.md files whose text you compared and updated"));
    }
    for path in paths {
        if !is_translation(path) {
            return Err(format!("{path}: is not a translation"));
        }
        let source = source_of(path);
        let content = fs::read(root.join(&source)).map_err(|error| format!("{source}: {error}"))?;
        let text = fs::read_to_string(root.join(path)).map_err(|error| format!("{path}: {error}"))?;
        let old = recorded_sha(&text).ok_or_else(|| format!("{path}: has no {SHA_FIELD}"))?;
        let new = text.replacen(
            &format!("{SHA_FIELD} {old}"),
            &format!("{SHA_FIELD} {}", blob_id(&content)),
            1,
        );
        fs::write(root.join(path), new).map_err(|error| format!("{path}: {error}"))?;
    }
    Ok(paths.len())
}

/// The first word of every line that isn't empty or a comment.
fn entries(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.split('#').next()?.split_whitespace().next())
        .collect()
}

fn owner_problems(owners: &str, surface: &str, files: &BTreeSet<&str>) -> Vec<String> {
    let owned: Vec<&str> = entries(owners).iter().map(|path| path.trim_start_matches('/')).collect();
    let covers = |entry: &str, path: &str| {
        if entry.ends_with('/') { path.starts_with(entry) } else { path == entry }
    };
    let gone = owned
        .iter()
        .filter(|entry| !files.iter().any(|path| covers(entry, path)))
        .map(|entry| format!("{OWNERS}: {entry} matches no file"));
    let open = entries(surface)
        .into_iter()
        .filter(|entry| !owned.iter().any(|owned| covers(owned, entry)))
        .map(|entry| format!("{OWNERS}: {entry} from {SURFACE} has no owner"));
    gone.chain(open).collect()
}

/// Every text in the routes that looks like the path of one file.
fn named_files<'a>(value: &'a serde_json::Value, found: &mut BTreeSet<&'a str>) {
    match value {
        serde_json::Value::String(text) => {
            let plain = !text.contains(['*', ' ', '{', '<']) && !text.contains("://");
            let last = text.rsplit('/').next().unwrap_or("");
            if plain && text.contains('/') && last.contains('.') {
                found.insert(text);
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|item| named_files(item, found)),
        serde_json::Value::Object(map) => map.values().for_each(|item| named_files(item, found)),
        _ => {}
    }
}

/// The program files that a line names from the root of the repository.
///
/// Relative paths, web addresses, and paths with a placeholder such as `<file>` aren't among them.
fn named_programs<'a>(line: &'a str, top_folders: &BTreeSet<&str>) -> Vec<&'a str> {
    // Placeholder characters stay in a word, so that `scripts/<name>.sh` is one word to skip.
    line.split(|c: char| !(c.is_ascii_alphanumeric() || "_-./*<>{}$@".contains(c)))
        .map(|word| word.strip_prefix("${workspaceFolder}/").unwrap_or(word))
        .map(|word| word.strip_prefix("./").unwrap_or(word).trim_end_matches('.'))
        .filter(|word| !word.contains(['*', '<', '>', '{', '}', '$', '@']))
        .filter(|word| word.split_once('/').is_some_and(|(top, _)| top_folders.contains(top)))
        .filter(|word| word.rsplit_once('.').is_some_and(|(_, kind)| PROGRAMS.contains(&kind)))
        .collect()
}

/// The programs that a line tells the reader to run and that don't exist.
fn missing_programs<'a>(line: &'a str, top_folders: &BTreeSet<&str>, files: &BTreeSet<&str>) -> Vec<&'a str> {
    // `npm --prefix console test scripts/x.mjs` and `cd console && ...` name files below a folder.
    let folders: Vec<&str> = ["--prefix ", "cd "]
        .iter()
        .flat_map(|marker| line.split(marker).skip(1))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    let exists = |path: &str| {
        files.contains(path)
            || folders.iter().any(|folder| files.contains(format!("{folder}/{path}").as_str()))
    };
    named_programs(line, top_folders).into_iter().filter(|path| !exists(path)).collect()
}

/// Checks that code owners, design routes, and instructions name files that exist, and that every
/// path of the framework surface has an owner.
///
/// # Errors
/// Returns every entry that is out of date.
pub fn check_named_paths(root: &Path) -> Result<usize, String> {
    let listed = crate::ops::list_git_tracked_files(root)?;
    let files: BTreeSet<&str> = listed.iter().map(String::as_str).collect();
    let read = |path: &str| {
        fs::read_to_string(root.join(path)).map_err(|error| format!("{path}: {error}"))
    };
    let owners = read(OWNERS)?;
    let mut problems = owner_problems(&owners, &read(SURFACE)?, &files);
    let routes: serde_json::Value =
        serde_json::from_str(&read(ROUTES)?).map_err(|error| format!("{ROUTES}: {error}"))?;
    let mut named = BTreeSet::new();
    named_files(&routes, &mut named);
    let gone = named.iter().filter(|path| !files.contains(*path));
    problems.extend(gone.map(|path| format!("{ROUTES}: {path} doesn't exist")));

    let top_folders: BTreeSet<&str> =
        files.iter().filter_map(|path| path.split_once('/')).map(|(top, _)| top).collect();
    let instructions: Vec<&str> = files
        .iter()
        .copied()
        .filter(|path| {
            INSTRUCTIONS.iter().any(|entry| path == entry || entry.ends_with('/') && path.starts_with(entry))
        })
        .collect();
    for path in &instructions {
        for (index, line) in read(path)?.lines().enumerate() {
            for program in missing_programs(line, &top_folders, &files) {
                // A route path that names one file is already checked above.
                let reported = *path == ROUTES && named.contains(program);
                if !reported && !REMOVED_ELSEWHERE.contains(&(*path, program)) {
                    problems.push(format!("{path}:{}: {program} doesn't exist", index + 1));
                }
            }
        }
    }
    report("path(s) are out of date", &problems)?;
    Ok(entries(&owners).len() + named.len() + instructions.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_is_the_one_that_git_uses() {
        // `printf 'hello\n' | git hash-object --stdin`
        assert_eq!(blob_id(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
    }

    #[test]
    fn only_the_front_matter_records_a_version() {
        let text = "---\ntitle: x\ntranslation_source_sha: abc\n---\ntext\n";
        assert_eq!(recorded_sha(text), Some("abc"));
        assert_eq!(recorded_sha("---\ntitle: x\n---\ntranslation_source_sha: abc\n"), None);
        assert_eq!(recorded_sha("translation_source_sha: abc\n"), None);
    }

    #[test]
    fn only_documents_for_readers_need_a_translation() {
        for path in ["docs/roadmap/a.md", "docs/user-guide/b.md"] {
            assert!(needs_translation(path), "{path}");
        }
        for path in ["docs/roadmap/a-ko.md", "docs/internals/a.md", "docs/roadmap-implementation/x/a.md",
            "docs/a.json", ".github/a.md"] {
            assert!(!needs_translation(path), "{path}");
        }
    }

    #[test]
    fn owners_must_exist_and_cover_the_framework_surface() {
        let files = BTreeSet::from(["crates/a/lib.rs", "rules/x.yaml"]);
        let surface = "# list\ncrates/a/\nrules/x.yaml\n";
        let complete = "/crates/a/ @owners\n/rules/ @owners # why\n";
        assert_eq!(owner_problems(complete, surface, &files), Vec::<String>::new());
        let old = "/crates/a/ @owners\n/services/old.py @owners\n";
        let problems = owner_problems(old, surface, &files);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("services/old.py matches no file"));
        assert!(problems[1].contains("rules/x.yaml"));
    }

    #[test]
    fn routes_name_files_but_not_globs_or_words() {
        let routes = serde_json::json!({"routes": [{"docs": ["docs/a.md", "docs/**/*.md", "a b/c.d"],
            "owner": "core", "folder": "crates/a"}]});
        let mut found = BTreeSet::new();
        named_files(&routes, &mut found);
        assert_eq!(found, BTreeSet::from(["docs/a.md"]));
    }

    #[test]
    fn instructions_must_name_programs_that_exist() {
        let files = BTreeSet::from(["scripts/a.sh", "console/scripts/b.mjs"]);
        let tops = BTreeSet::from(["scripts", "console"]);
        let missing = |line| missing_programs(line, &tops, &files);

        assert_eq!(missing("Run `bash scripts/old.sh --all`, then ./scripts/a.sh."), ["scripts/old.sh"]);
        assert_eq!(missing("\"command\": \"${workspaceFolder}/scripts/old.sh\""), ["scripts/old.sh"]);
        assert_eq!(missing("node scripts/b.mjs"), ["scripts/b.mjs"]);

        for fine in [
            "npm --prefix console test -- --run scripts/b.mjs",
            "cd console && node scripts/b.mjs",
            "[gone](https://github.com/x/y/blob/abc/scripts/old.py)",
            "`src/old.ts` and ../../scripts/old.sh",
            "scripts/<name>.sh, scripts/{name}.sh, scripts/**/*.sh, scripts/$NAME.sh",
            "scripts/old.yaml and scripts/old/",
        ] {
            assert_eq!(missing(fine), Vec::<&str>::new(), "{fine}");
        }
    }
}
