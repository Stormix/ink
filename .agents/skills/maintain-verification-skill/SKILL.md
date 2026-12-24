---
name: maintain-verification-skill
description: Audit verify-ink against the current source and a live run of every feature, then correct proven drift. Use for /maintain-verification-skill or "audit the verify skill".
disable-model-invocation: true
---

# Maintain verify-ink

Keep [verify-ink](../verify-ink/SKILL.md) and its [feature map](../verify-ink/features/README.md) true to the app. Check every feature file against source and drive every feature live.

Edit only `.agents/skills/verify-ink/`. When the map and the app disagree, decide which one is wrong. Correct the map for drift. Report a product regression and leave both the app and the recipe as they are.

## Pass

1. **Index.** Compare the README's feature list with the files beside it. Fix missing, extra, duplicate and dead entries. Done when every file has exactly one entry.

2. **Source.** Start one read-only subagent per feature file, all at once. Each traces the feature through source without driving the app and returns a feature summary, source entry points, likely drift with `file:line` citations or "none", and one live recipe. Done when every feature file has a returned summary.

3. **Reconcile.** Check the cited drift yourself. Search changes since the map was last edited, including uncommitted work, for user-facing features it lacks. Call one missing only with a source path. Combine recipes that can share a run.

4. **Live.** Drive the app yourself, following Launch, Doctor, Drive and Evidence in verify-ink. Exercise every feature at least once, even when its source looks clean.
   - Run Doctor on each new run before driving it and again after any failed drive.
   - After each cleanup, list the `proof` folder to confirm the evidence is still there.
   - Clean up failed attempts before retrying.
   - If Doctor fails because the skill is out of date, fix the skill and retry once. If it fails again, the outcome is blocked.
   - Mark a feature unreachable only with the prerequisite it needs and the route you tried. Add that prerequisite to the map if it is missing.

5. **Triage.** Sort each mismatch:
   - **Drift:** the description or recipe is wrong. Fix it.
   - **Harness gap:** the feature works but the recipe or a helper cannot drive it. Fix it and drive it again.
   - **Product gap:** the app is broken. Record steps, expected and actual results, and the evidence path for the report.

6. **Finish.** Reread every changed file, then run Cleanup for the last run. Leave corrections uncommitted in the working tree. Keep run notes in `.ink-local/verify-ink/`.

## Report

Lead with one outcome:

- **Clean:** every feature has source and live coverage, and nothing needed correcting.
- **Changed:** every feature has coverage, and the listed corrections are proven.
- **Blocked:** coverage or a proven fix could not be finished. Name the exact blocker.

Then list each feature with its live result and evidence path, unreachable features and product gaps.

Adapted from [t3-pstack 3.1.2](https://github.com/chhoumann/t3-pstack) (MIT).
