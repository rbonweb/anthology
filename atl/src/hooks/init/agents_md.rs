//! Instructions-file block helpers shared by every agent that writes one (ATL block upsert and
//! removal), and the AGENTS.md reference helpers the Codex flow uses.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum AtlBlockUpsert {
    /// No existing block found — appended new block
    Added,
    /// Existing block found with different content — replaced
    Updated,
    /// Existing block found with identical content — no-op
    Unchanged,
    /// Opening marker found without closing marker — not safe to rewrite
    Malformed,
}

/// Insert or replace the ATL instructions block in `content`.
///
/// Returns `(new_content, action)` describing what happened.
/// The caller decides whether to write `new_content` based on `action`.
fn upsert_atl_block(content: &str, block: &str) -> (String, AtlBlockUpsert) {
    let start_marker = ATL_BLOCK_START;
    let end_marker = ATL_BLOCK_END;

    if let Some(start) = content.find(start_marker) {
        if let Some(relative_end) = content[start..].find(end_marker) {
            let end = start + relative_end;
            let end_pos = end + end_marker.len();
            let current_block = content[start..end_pos].trim();
            let desired_block = block.trim();

            if current_block == desired_block {
                return (content.to_string(), AtlBlockUpsert::Unchanged);
            }

            // Replace stale block with desired block
            let before = content[..start].trim_end();
            let after = content[end_pos..].trim_start();

            let result = match (before.is_empty(), after.is_empty()) {
                (true, true) => desired_block.to_string(),
                (true, false) => format!("{desired_block}\n\n{after}"),
                (false, true) => format!("{before}\n\n{desired_block}"),
                (false, false) => format!("{before}\n\n{desired_block}\n\n{after}"),
            };

            return (result, AtlBlockUpsert::Updated);
        }

        // Opening marker without closing marker — malformed
        return (content.to_string(), AtlBlockUpsert::Malformed);
    }

    // No existing block — append
    let trimmed = content.trim();
    if trimmed.is_empty() {
        (block.to_string(), AtlBlockUpsert::Added)
    } else {
        (
            format!("{trimmed}\n\n{}", block.trim()),
            AtlBlockUpsert::Added,
        )
    }
}

/// Idempotently write an ATL-owned marker block into `path`, preserving user content.
///
/// Reads the file (if any), passes it through [`upsert_atl_block`], and writes the
/// result back via [`atomic_write`]. Refuses to modify files containing an opening
/// marker without a matching closing marker (bails with a diagnostic and the exact
/// `recovery_cmd` to re-run after manual cleanup).
///
/// Returns the [`AtlBlockUpsert`] action so callers can branch on whether anything
/// was actually changed (e.g., to skip post-install steps on `Unchanged`).
///
/// `label` is shown in user-facing messages (e.g., `"atl instructions"`,
/// `"Copilot instructions"`).
pub(super) fn write_atl_block(
    path: &Path,
    block: &str,
    label: &str,
    recovery_cmd: &str,
    ctx: InitContext,
) -> Result<AtlBlockUpsert> {
    let InitContext { dry_run, .. } = ctx;

    let existing = if path.exists() {
        fs::read_to_string(path).with_context(|| format!("Failed to read {}", path.display()))?
    } else {
        String::new()
    };

    let (new_content, action) = upsert_atl_block(&existing, block);

    match action {
        AtlBlockUpsert::Added => {
            if dry_run {
                println!("[dry-run] would add {} to {}", label, path.display());
            } else {
                atomic_write(path, &new_content)
                    .with_context(|| format!("Failed to write {}", path.display()))?;
                println!("[ok] Added {} to {}", label, path.display());
            }
        }
        AtlBlockUpsert::Updated => {
            if dry_run {
                println!("[dry-run] would update {} in {}", label, path.display());
            } else {
                atomic_write(path, &new_content)
                    .with_context(|| format!("Failed to write {}", path.display()))?;
                println!("[ok] Updated {} in {}", label, path.display());
            }
        }
        AtlBlockUpsert::Unchanged => {
            if !dry_run {
                println!("[ok] {} already up to date in {}", label, path.display());
            }
        }
        AtlBlockUpsert::Malformed => {
            eprintln!(
                "[warn] Found '{}' without closing marker in {}",
                ATL_BLOCK_START,
                path.display()
            );
            if let Some((line_num, _)) = existing
                .lines()
                .enumerate()
                .find(|(_, line)| line.contains(ATL_BLOCK_START))
            {
                eprintln!("    Location: line {}", line_num + 1);
            }
            eprintln!("    Action: Manually remove the incomplete block, then re-run:");
            eprintln!("            {recovery_cmd}");
            anyhow::bail!(
                "Refusing to modify malformed {} at {}",
                label,
                path.display()
            );
        }
    }

    Ok(action)
}

/// Patch AGENTS.md: add @ATL.md (or absolute path), migrate old inline block if present
pub(super) fn patch_agents_md(path: &Path, atl_md_ref: &str, ctx: InitContext) -> Result<bool> {
    let InitContext {
        verbose, dry_run, ..
    } = ctx;
    let mut content = if path.exists() {
        fs::read_to_string(path)
            .with_context(|| format!("Failed to read AGENTS.md: {}", path.display()))?
    } else {
        String::new()
    };

    let mut migrated = false;
    if content.contains(ATL_BLOCK_START) {
        let (new_content, did_migrate) = remove_atl_block(&content);
        if did_migrate {
            content = new_content;
            migrated = true;
            if verbose > 0 {
                eprintln!("Migrated: removed old ATL block from AGENTS.md");
            }
        }
    }

    // ISSUE #892: Check for both relative and absolute @ATL.md references
    if has_atl_reference(&content, &[ATL_MD_REF, atl_md_ref]) {
        if verbose > 0 {
            eprintln!("{} reference already present in AGENTS.md", atl_md_ref);
        }
        // ISSUE #892: Migrate old relative @ATL.md to absolute path if needed
        if atl_md_ref != ATL_MD_REF
            && has_atl_reference(&content, &[ATL_MD_REF])
            && !has_atl_reference(&content, &[atl_md_ref])
        {
            // Replace only the reference line; whole-file replace rewrote
            // unrelated user prose that merely mentioned @ATL.md (#4650).
            content = content
                .split_inclusive('\n')
                .map(|line| {
                    if normalize_reference_line(line) == ATL_MD_REF {
                        line.replacen(ATL_MD_REF, atl_md_ref, 1)
                    } else {
                        line.to_string()
                    }
                })
                .collect::<String>();
            if dry_run {
                println!(
                    "[dry-run] would migrate {} to {} in {}",
                    ATL_MD_REF,
                    atl_md_ref,
                    path.display()
                );
            } else {
                atomic_write(path, &content)
                    .with_context(|| format!("Failed to write AGENTS.md: {}", path.display()))?;
                if verbose > 0 {
                    eprintln!("Migrated {} to {}", ATL_MD_REF, atl_md_ref);
                }
            }
            return Ok(true);
        }
        if migrated {
            if dry_run {
                println!(
                    "[dry-run] would write migrated AGENTS.md: {}",
                    path.display()
                );
            } else {
                atomic_write(path, &content)
                    .with_context(|| format!("Failed to write AGENTS.md: {}", path.display()))?;
            }
        }
        return Ok(false);
    }

    let new_content = if content.is_empty() {
        format!("{}\n", atl_md_ref)
    } else {
        format!("{}\n\n{}\n", content.trim(), atl_md_ref)
    };

    if dry_run {
        println!(
            "[dry-run] would add {} reference to AGENTS.md: {}",
            atl_md_ref,
            path.display()
        );
        if verbose > 0 {
            println!("[dry-run] content:\n{}", new_content);
        }
    } else {
        atomic_write(path, &new_content)
            .with_context(|| format!("Failed to write AGENTS.md: {}", path.display()))?;
        if verbose > 0 {
            eprintln!("Added {} reference to AGENTS.md", atl_md_ref);
        }
    }

    Ok(true)
}

/// A reference occupies a whole line once U+FEFF characters at the start of
/// the line (a BOM some Windows editors prepend) and then the surrounding
/// whitespace are removed.
pub(super) fn normalize_reference_line(line: &str) -> &str {
    line.trim_start_matches('\u{FEFF}').trim()
}

pub(super) fn has_atl_reference(content: &str, refs: &[&str]) -> bool {
    content
        .lines()
        .map(normalize_reference_line)
        .any(|line| refs.contains(&line))
}

pub(super) fn remove_atl_reference_from_agents(
    path: &Path,
    refs: &[&str],
    ctx: InitContext,
) -> Result<bool> {
    let InitContext {
        verbose, dry_run, ..
    } = ctx;
    if !path.exists() {
        return Ok(false);
    }

    let content = fs::read_to_string(path)
        .with_context(|| format!("Failed to read AGENTS.md: {}", path.display()))?;
    if !has_atl_reference(&content, refs) {
        return Ok(false);
    }

    let new_content = content
        .lines()
        .filter(|line| !refs.contains(&normalize_reference_line(line)))
        .collect::<Vec<_>>()
        .join("\n");
    let cleaned = clean_double_blanks(&new_content);

    if dry_run {
        println!(
            "[dry-run] would remove ATL.md reference from AGENTS.md: {}",
            path.display()
        );
        if verbose > 0 {
            println!("[dry-run] content:\n{}", cleaned);
        }
        return Ok(true);
    }

    atomic_write(path, &cleaned)
        .with_context(|| format!("Failed to write AGENTS.md: {}", path.display()))?;

    if verbose > 0 {
        eprintln!(
            "Removed ATL.md reference from AGENTS.md: {}",
            path.display()
        );
    }

    Ok(true)
}

/// Strip the inline ATL block from an instructions file's content, returning the cleaned
/// text and whether a block was removed.
pub(super) fn remove_atl_block(content: &str) -> (String, bool) {
    if let Some(start) = content.find(ATL_BLOCK_START)
        && let Some(relative_end) = content[start..].find(ATL_BLOCK_END)
    {
        let end_pos = start + relative_end + ATL_BLOCK_END.len();
        let before = content[..start].trim_end();
        let after = content[end_pos..].trim_start();

        let result = if after.is_empty() {
            format!("{}\n", before)
        } else {
            format!("{}\n\n{}", before, after)
        };

        (result, true) // migrated
    } else if content.contains(ATL_BLOCK_START) {
        eprintln!(
            "[warn] Warning: Found '{}' without closing marker.",
            ATL_BLOCK_START
        );
        eprintln!("    This can happen if CLAUDE.md was manually edited.");

        if let Some((line_num, _)) = content
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(ATL_BLOCK_START))
        {
            eprintln!("    Location: line {}", line_num + 1);
        }

        eprintln!("    Action: Manually remove the incomplete block, then re-run:");
        eprintln!("            atl init -g");
        (content.to_string(), false)
    } else {
        (content.to_string(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_remove_atl_block_ignores_end_marker_before_start() {
        let before =
            format!("# My rules\n\nThe closing marker is `{ATL_BLOCK_END}`.\nKeep these notes.");
        let input = format!("{before}\n\n{ATL_INSTRUCTIONS}\n\nMore user content.");

        let (cleaned, removed) = remove_atl_block(&input);

        assert!(removed);
        assert_eq!(cleaned, format!("{before}\n\nMore user content."));
        assert_eq!(remove_atl_block(&cleaned), (cleaned.clone(), false));
    }

    #[test]
    fn test_remove_atl_block_preserves_unmatched_markers() {
        for input in [
            "# User rules\n".to_string(),
            format!("# User rules\n{ATL_BLOCK_END}\nKeep this.\n"),
            format!("# User rules\n{ATL_BLOCK_START} v2 -->\nKeep this.\n"),
            format!(
                "# User rules\n{ATL_BLOCK_END}\nKeep this.\n{ATL_BLOCK_START} v2 -->\nUnfinished.\n"
            ),
        ] {
            assert_eq!(remove_atl_block(&input), (input.clone(), false));
        }
    }

    #[test]
    fn test_remove_atl_block_stops_at_first_end_marker() {
        let after = format!("The closing marker is `{ATL_BLOCK_END}`.\nKeep these notes.");
        let input = format!("# My rules\n\n{ATL_INSTRUCTIONS}\n\n{after}\n");

        let (cleaned, removed) = remove_atl_block(&input);

        assert!(removed);
        assert_eq!(cleaned, format!("# My rules\n\n{after}\n"));
    }

    #[test]
    fn test_upsert_atl_block_appends_when_missing() {
        let input = "# Team instructions";
        let (content, action) = upsert_atl_block(input, ATL_INSTRUCTIONS);
        assert_eq!(action, AtlBlockUpsert::Added);
        assert!(content.contains("# Team instructions"));
        assert!(content.contains(ATL_BLOCK_START));
    }

    #[test]
    fn test_upsert_atl_block_updates_stale_block() {
        let input = format!(
            "# Team instructions\n\n{} v1 -->\nOLD ATL CONTENT\n{}\n\nMore notes\n",
            ATL_BLOCK_START, ATL_BLOCK_END
        );

        let (content, action) = upsert_atl_block(&input, ATL_INSTRUCTIONS);
        assert_eq!(action, AtlBlockUpsert::Updated);
        assert!(!content.contains("OLD ATL CONTENT"));
        assert!(content.contains("atl cargo test")); // from current ATL_INSTRUCTIONS
        assert!(content.contains("# Team instructions"));
        assert!(content.contains("More notes"));
    }

    #[test]
    fn test_upsert_atl_block_noop_when_already_current() {
        let input = format!(
            "# Team instructions\n\n{}\n\nMore notes\n",
            ATL_INSTRUCTIONS
        );
        let (content, action) = upsert_atl_block(&input, ATL_INSTRUCTIONS);
        assert_eq!(action, AtlBlockUpsert::Unchanged);
        assert_eq!(content, input);
    }

    #[test]
    fn test_upsert_atl_block_detects_malformed_block() {
        let input = format!("{} v2 -->\npartial", ATL_BLOCK_START);
        let (content, action) = upsert_atl_block(&input, ATL_INSTRUCTIONS);
        assert_eq!(action, AtlBlockUpsert::Malformed);
        assert_eq!(content, input);
    }

    #[test]
    fn test_patch_agents_md_adds_reference_once() {
        let temp = TempDir::new().unwrap();
        let agents_md = temp.path().join("AGENTS.md");

        fs::write(&agents_md, "# Team rules\n").unwrap();
        let first_added = patch_agents_md(&agents_md, ATL_MD_REF, InitContext::default()).unwrap();
        let second_added = patch_agents_md(&agents_md, ATL_MD_REF, InitContext::default()).unwrap();

        assert!(first_added);
        assert!(!second_added);

        let content = fs::read_to_string(&agents_md).unwrap();
        assert_eq!(content.matches("@ATL.md").count(), 1);
    }

    #[test]
    fn test_patch_agents_md_creates_missing_file() {
        let temp = TempDir::new().unwrap();
        let agents_md = temp.path().join("AGENTS.md");

        let added = patch_agents_md(&agents_md, ATL_MD_REF, InitContext::default()).unwrap();

        assert!(added);
        let content = fs::read_to_string(&agents_md).unwrap();
        assert_eq!(content, "@ATL.md\n");
    }

    #[test]
    fn test_patch_agents_md_migrates_inline_block() {
        let temp = TempDir::new().unwrap();
        let agents_md = temp.path().join("AGENTS.md");
        fs::write(
            &agents_md,
            format!(
                "# Team rules\n\n{} v2 -->\nold\n{}\n",
                ATL_BLOCK_START, ATL_BLOCK_END
            ),
        )
        .unwrap();

        let added = patch_agents_md(&agents_md, ATL_MD_REF, InitContext::default()).unwrap();

        assert!(added);
        let content = fs::read_to_string(&agents_md).unwrap();
        assert!(!content.contains("old"));
        assert_eq!(content.matches("@ATL.md").count(), 1);
    }

    #[test]
    fn test_reference_requires_a_whole_line_not_a_mention() {
        let prose = "Please read @ATL.md before editing this file.\n";
        assert!(!has_atl_reference(prose, &[ATL_MD_REF]));
        assert!(has_atl_reference(
            "Notes\n@ATL.md\nMore notes\n",
            &[ATL_MD_REF]
        ));
    }

    #[test]
    fn test_bom_prefixed_reference_is_still_a_reference() {
        assert!(has_atl_reference("\u{feff}@ATL.md\n", &[ATL_MD_REF]));
        // BOM can precede indentation; normalize the BOM before trimming (#5206).
        assert!(has_atl_reference("\u{feff}  @ATL.md  \n", &[ATL_MD_REF]));
    }

    #[test]
    fn test_prose_only_mention_still_gets_a_reference_line() {
        // A prose mention is not a reference: init must still add a whole line.
        let temp = TempDir::new().unwrap();
        let agents_md = temp.path().join("AGENTS.md");
        fs::write(&agents_md, "Read @ATL.md for details.\n").unwrap();

        let added = patch_agents_md(&agents_md, ATL_MD_REF, InitContext::default()).unwrap();

        assert!(added);
        let content = fs::read_to_string(&agents_md).unwrap();
        assert!(content.lines().any(|line| line == ATL_MD_REF), "{content}");
        assert!(
            content.starts_with("Read @ATL.md for details."),
            "{content}"
        );
    }

    #[test]
    fn test_migration_does_not_rewrite_user_prose() {
        // #4650: the old whole-file replace rewrote "Read @ATL.md" in prose.
        let temp = TempDir::new().unwrap();
        let agents_md = temp.path().join("AGENTS.md");
        let absolute = "/home/user/.config/atl/ATL.md";
        fs::write(&agents_md, "Read @ATL.md for details.\n\n@ATL.md\n").unwrap();

        let migrated = patch_agents_md(&agents_md, absolute, InitContext::default()).unwrap();

        assert!(migrated);
        let content = fs::read_to_string(&agents_md).unwrap();
        assert!(
            content.contains("Read @ATL.md for details."),
            "user prose was rewritten: {content}"
        );
        assert!(content.contains(&format!("\n{absolute}\n")));
    }

    #[test]
    fn test_migration_ignores_absolute_ref_mentioned_in_prose() {
        let temp = TempDir::new().expect("create temp dir");
        let agents_md = temp.path().join("AGENTS.md");
        let absolute = "@/home/user/.codex/ATL.md";
        fs::write(
            &agents_md,
            format!("rules\n@ATL.md\nWe used {absolute} before.\n"),
        )
        .expect("write AGENTS.md");

        let migrated =
            patch_agents_md(&agents_md, absolute, InitContext::default()).expect("patch AGENTS.md");

        assert!(migrated);
        assert_eq!(
            fs::read_to_string(&agents_md).expect("read AGENTS.md"),
            format!("rules\n{absolute}\nWe used {absolute} before.\n")
        );
    }

    #[test]
    fn test_migration_skipped_when_absolute_line_present() {
        let temp = TempDir::new().expect("create temp dir");
        let agents_md = temp.path().join("AGENTS.md");
        let absolute = "@/home/user/.codex/ATL.md";
        let content = format!("@ATL.md\n{absolute}\n");
        fs::write(&agents_md, &content).expect("write AGENTS.md");

        let migrated =
            patch_agents_md(&agents_md, absolute, InitContext::default()).expect("patch AGENTS.md");

        assert!(!migrated);
        assert_eq!(
            fs::read_to_string(&agents_md).expect("read AGENTS.md"),
            content
        );
    }

    #[test]
    fn test_remove_reference_with_bom() {
        let temp = TempDir::new().unwrap();
        let agents_md = temp.path().join("AGENTS.md");
        fs::write(&agents_md, format!("\u{feff}{ATL_MD_REF}\nOther rules\n")).unwrap();

        let removed =
            remove_atl_reference_from_agents(&agents_md, &[ATL_MD_REF], InitContext::default())
                .unwrap();

        assert!(removed);
        // Existing remover joins `lines()` with "\n", so the final newline is
        // not preserved; that behavior is out of scope for #4650.
        assert_eq!(fs::read_to_string(&agents_md).unwrap(), "Other rules");
    }
}
