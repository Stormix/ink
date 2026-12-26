//! Command names that stay lowercase where a sentence starts.

const COMMANDS: &[&str] = &[
    "bunx",
    "chmod",
    "chown",
    "journalctl",
    "kubectl",
    "mkdir",
    "npm",
    "npx",
    "pnpm",
    "podman",
    "pytest",
    "rustc",
    "rustup",
    "sudo",
    "systemctl",
];

/// What follows `git` or `cargo` when they are the command and not the word.
const SUBCOMMANDS: &[&str] = &[
    "branch", "build", "check", "checkout", "clippy", "clone", "commit", "diff", "fetch", "fmt",
    "install", "log", "merge", "nextest", "pull", "push", "rebase", "run", "stash", "status",
    "test",
];

const CLOSERS: [char; 9] = [',', '?', '!', ';', ':', '"', '”', ')', ']'];

pub fn stays_lowercase(word: &str, next: Option<&str>) -> bool {
    let rest = word
        .trim_start_matches(['(', '[', '{', '"', '\'', '“', '‘', '«'])
        .trim_end_matches(CLOSERS);
    let core = match rest.strip_suffix('.') {
        Some(stem) if !stem.contains('.') => stem,
        _ => rest,
    };
    if matches!(core, "etc" | "vs") || COMMANDS.contains(&core) {
        return true;
    }
    matches!(core, "git" | "cargo")
        && next.is_some_and(|next| {
            let argument = next.trim_end_matches(CLOSERS).trim_end_matches('.');
            argument.starts_with('-') || SUBCOMMANDS.contains(&argument)
        })
}
