//! Installing the `pmsg` skill into an agent's user-level skills folder. One marked file per
//! agent: a file carrying [`MARKER`] is ours (created, updated and removed by
//! `petruterm hooks setup|remove`); a file without it is the user's and is never touched. See
//! `specs/005-pmsg-skill/contracts/hooks-skill-cli.md`.

use std::path::{Path, PathBuf};

use super::integrations::AgentIntegration;

/// The skill text, identical for every agent.
pub const PMSG_TEMPLATE: &str = include_str!("../../config/default/agent-messaging/pmsg-skill.md");
/// Folder (and skill) name; also the frontmatter `name`.
pub const SKILL_NAME: &str = "pmsg";
/// Line content that marks a file as created by PetruTerm.
pub const MARKER: &str = "petruterm-managed";
const BACKUP_SUFFIX: &str = ".petruterm-bak";

/// What an agent's `pmsg/SKILL.md` looks like on disk.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum SkillState {
    Missing,
    Installed,
    Outdated,
    Foreign,
    Unreadable,
}

/// `<skills dir>/pmsg/SKILL.md`.
pub fn skill_path(skills_dir: &Path) -> PathBuf {
    skills_dir.join(SKILL_NAME).join("SKILL.md")
}

fn backup_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(BACKUP_SUFFIX);
    PathBuf::from(s)
}

fn is_managed(p: &Path) -> bool {
    std::fs::read_to_string(p).is_ok_and(|c| c.contains(MARKER))
}

pub fn state(path: &Path, template: &str) -> SkillState {
    match std::fs::read_to_string(path) {
        Ok(t) if t == template => SkillState::Installed,
        Ok(t) if t.contains(MARKER) => SkillState::Outdated,
        Ok(_) => SkillState::Foreign,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SkillState::Missing,
        Err(_) => SkillState::Unreadable,
    }
}

/// Create or update the skill file. `Ok` carries the report text (also for "left alone"),
/// `Err` an I/O problem to report with a failing exit code.
pub fn install(path: &Path, template: &str, dry_run: bool) -> Result<String, String> {
    let shown = path.display();
    match state(path, template) {
        SkillState::Installed => Ok("already installed".into()),
        SkillState::Foreign => Ok(format!(
            "{shown} exists and is not managed by petruterm; leaving it alone"
        )),
        SkillState::Unreadable => Err(format!("cannot read {shown}")),
        SkillState::Missing => {
            if dry_run {
                return Ok(format!("would create {shown}"));
            }
            let dir = path
                .parent()
                .ok_or_else(|| format!("cannot write {shown}"))?;
            std::fs::create_dir_all(dir)
                .and_then(|_| std::fs::write(path, template))
                .map_err(|_| format!("cannot write {shown}"))?;
            Ok(format!("installed ({shown})"))
        }
        SkillState::Outdated => {
            if dry_run {
                return Ok(format!("would update {shown}"));
            }
            let bak = backup_path(path);
            std::fs::copy(path, &bak)
                .and_then(|_| std::fs::write(path, template))
                .map_err(|_| format!("cannot write {shown}"))?;
            Ok(format!(
                "updated ({shown}), previous copy in {}",
                bak.display()
            ))
        }
    }
}

/// Delete the skill file if (and only if) it is ours, plus our backup and the then-empty
/// `pmsg` folder.
pub fn remove(path: &Path, dry_run: bool) -> Result<String, String> {
    let shown = path.display();
    if !path.exists() {
        return Ok("nothing to remove".into());
    }
    if !is_managed(path) {
        return Ok(format!(
            "{shown} is not managed by petruterm; leaving it alone"
        ));
    }
    if dry_run {
        return Ok(format!("would remove {shown}"));
    }
    let bak = backup_path(path);
    if is_managed(&bak) {
        let _ = std::fs::remove_file(&bak);
    }
    std::fs::remove_file(path).map_err(|_| format!("cannot remove {shown}"))?;
    if let Some(dir) = path.parent() {
        if dir.file_name().is_some_and(|n| n == SKILL_NAME) {
            let _ = std::fs::remove_dir(dir); // only succeeds when empty
        }
    }
    Ok(format!("removed ({shown})"))
}

/// Status text for `hooks status`; `binary_found` turns a missing file into "agent not
/// installed" when the agent itself is absent.
pub fn status(path: &Path, template: &str, binary_found: bool) -> &'static str {
    match state(path, template) {
        SkillState::Installed => "installed",
        SkillState::Outdated => "outdated",
        SkillState::Foreign => "not managed by petruterm",
        SkillState::Unreadable => "unreadable",
        SkillState::Missing if binary_found => "missing",
        SkillState::Missing => "agent not installed",
    }
}

/// One `hooks setup|remove|status` step for the agent's skill: appends the report line(s) to
/// `out` and returns true when something failed (the caller then exits 1).
pub fn run_step(
    i: &dyn AgentIntegration,
    sub: &str,
    home: &Path,
    binary_found: bool,
    dry_run: bool,
    out: &mut String,
) -> bool {
    let Some(dir) = i.skill_dir(home) else {
        return false;
    };
    let path = skill_path(&dir);
    let id = i.id();
    let result = match sub {
        "setup" if !binary_found => {
            out.push_str(&format!(
                "{id}: pmsg skill skipped, {} not found on PATH\n",
                i.binaries().join(" or ")
            ));
            return false;
        }
        "setup" => install(&path, PMSG_TEMPLATE, dry_run),
        "remove" => remove(&path, dry_run),
        _ => Ok(status(&path, PMSG_TEMPLATE, binary_found).to_string()),
    };
    match result {
        Ok(line) => {
            let changed = sub == "setup" && !dry_run && !line.starts_with("already");
            let wrote = changed && (line.starts_with("installed") || line.starts_with("updated"));
            let how = if wrote {
                format!("; use {}", i.skill_invocation())
            } else {
                String::new()
            };
            out.push_str(&format!("{id}: pmsg skill {line}{how}\n"));
            if let (true, Some(note)) = (wrote, i.skill_note()) {
                out.push_str(&format!("  note: {note}\n"));
            }
            false
        }
        Err(e) => {
            out.push_str(&format!("{id}: pmsg skill {e}\n"));
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(d: &tempfile::TempDir) -> PathBuf {
        skill_path(&d.path().join("skills"))
    }

    #[test]
    fn creates_the_folder_and_file_when_missing() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        let r = install(&p, PMSG_TEMPLATE, false).unwrap();
        assert!(r.starts_with("installed"), "{r}");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), PMSG_TEMPLATE);
        assert_eq!(state(&p, PMSG_TEMPLATE), SkillState::Installed);
    }

    #[test]
    fn identical_content_is_a_no_op() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        install(&p, PMSG_TEMPLATE, false).unwrap();
        let before = std::fs::metadata(&p).unwrap().modified().unwrap();
        assert_eq!(
            install(&p, PMSG_TEMPLATE, false).unwrap(),
            "already installed"
        );
        assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn a_managed_but_different_file_is_updated_with_a_backup() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let old = format!("old text\n<!-- {MARKER} -->\n");
        std::fs::write(&p, &old).unwrap();
        assert_eq!(state(&p, PMSG_TEMPLATE), SkillState::Outdated);
        let r = install(&p, PMSG_TEMPLATE, false).unwrap();
        assert!(r.starts_with("updated"), "{r}");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), PMSG_TEMPLATE);
        assert_eq!(std::fs::read_to_string(backup_path(&p)).unwrap(), old);
    }

    #[test]
    fn a_foreign_file_is_never_touched() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "my own pmsg skill").unwrap();
        let r = install(&p, PMSG_TEMPLATE, false).unwrap();
        assert!(r.contains("not managed"), "{r}");
        let r = remove(&p, false).unwrap();
        assert!(r.contains("not managed"), "{r}");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "my own pmsg skill");
        assert_eq!(state(&p, PMSG_TEMPLATE), SkillState::Foreign);
    }

    #[test]
    fn remove_deletes_file_backup_and_empty_folder() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        install(&p, PMSG_TEMPLATE, false).unwrap();
        std::fs::write(backup_path(&p), format!("x {MARKER}")).unwrap();
        let r = remove(&p, false).unwrap();
        assert!(r.starts_with("removed"), "{r}");
        assert!(!p.exists() && !backup_path(&p).exists());
        assert!(!p.parent().unwrap().exists());
    }

    #[test]
    fn remove_keeps_a_folder_that_holds_other_files() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        install(&p, PMSG_TEMPLATE, false).unwrap();
        let other = p.parent().unwrap().join("notes.txt");
        std::fs::write(&other, "mine").unwrap();
        remove(&p, false).unwrap();
        assert!(!p.exists());
        assert!(other.exists());
    }

    #[test]
    fn dry_run_writes_and_deletes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        let r = install(&p, PMSG_TEMPLATE, true).unwrap();
        assert!(r.starts_with("would create"), "{r}");
        assert!(!p.exists());
        install(&p, PMSG_TEMPLATE, false).unwrap();
        std::fs::write(&p, format!("old {MARKER}")).unwrap();
        assert!(install(&p, PMSG_TEMPLATE, true)
            .unwrap()
            .starts_with("would update"));
        assert!(remove(&p, true).unwrap().starts_with("would remove"));
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            format!("old {MARKER}")
        );
        assert!(!backup_path(&p).exists());
    }

    #[test]
    fn an_unreadable_path_is_an_error_and_reported() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        std::fs::create_dir_all(&p).unwrap(); // a directory where the file should be
        assert_eq!(state(&p, PMSG_TEMPLATE), SkillState::Unreadable);
        assert!(install(&p, PMSG_TEMPLATE, false).is_err());
        assert_eq!(status(&p, PMSG_TEMPLATE, true), "unreadable");
    }

    #[test]
    fn status_distinguishes_missing_from_agent_not_installed() {
        let d = tempfile::tempdir().unwrap();
        let p = file(&d);
        assert_eq!(status(&p, PMSG_TEMPLATE, true), "missing");
        assert_eq!(status(&p, PMSG_TEMPLATE, false), "agent not installed");
    }

    fn frontmatter(t: &str) -> (&str, &str) {
        let rest = t.strip_prefix("---\n").expect("starts with ---");
        let end = rest.find("\n---\n").expect("frontmatter closes");
        (&rest[..end], &rest[end + 5..])
    }

    #[test]
    fn pmsg_template_has_valid_frontmatter_and_the_marker() {
        let (fm, body) = frontmatter(PMSG_TEMPLATE);
        assert!(fm.lines().any(|l| l == "name: pmsg"));
        let desc = fm
            .lines()
            .find_map(|l| l.strip_prefix("description: "))
            .expect("description");
        assert!(!desc.is_empty() && desc.len() <= 1024, "{}", desc.len());
        assert!(body.trim_start().starts_with("<!-- petruterm-managed"));
        assert!(PMSG_TEMPLATE.contains(MARKER));
    }

    #[test]
    fn pmsg_template_teaches_the_command() {
        let t = PMSG_TEMPLATE;
        assert!(t.contains("petruterm msg <name>"));
        assert!(t.contains("--no-reply"));
        assert!(t.contains("<<'EOF'"));
    }

    #[test]
    fn pmsg_template_has_no_agent_specific_parts() {
        let t = PMSG_TEMPLATE;
        for bad in [
            "$ARGUMENTS",
            "$1",
            "allowed-tools",
            "Claude Code",
            "Antigravity",
        ] {
            assert!(!t.contains(bad), "template contains {bad}");
        }
    }

    #[test]
    fn pmsg_template_carries_the_autonomy_rules() {
        let t = PMSG_TEMPLATE.to_lowercase();
        for phrase in [
            "on your own",
            "tell the user the target",
            "third agents",
            "stop and ask the user",
            "never invent a target",
            "do not message yourself",
            "built-in way",
            "even for an agent of your own kind",
        ] {
            assert!(t.contains(phrase), "template lacks `{phrase}`");
        }
    }
}
