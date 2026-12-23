---
name: team-review
description: Review a change with all three code reviewers (code-reviewer, code-reviewer-safety, code-reviewer-design), let them check each other's findings, and keep what they agree on. Use ONLY when the owner asks for it (three reviewers / team review / thorough review); otherwise each change is checked by the single code-reviewer.
---

# Team review (three reviewers, compared)

Agent names: installed as a plugin, the agents appear as `code-agents:<name>` (e.g. `code-agents:code-reviewer`); use the form your agent list shows.

1. **Scope**: name the change exactly and what it is meant to do: a commit range, "uncommitted changes", or a pull request (fetch it and give the exact command, `git diff <base>...<head>`). Check that the diff is not empty; if it is, stop and tell the owner.
2. **Round 1 – independent**: start `code-reviewer`, `code-reviewer-safety` and `code-reviewer-design` **in parallel** with the same scope. They must not see each other's results yet.
3. **Round 2 – compare**: collect all findings into one numbered list (merge duplicates; note who found what). Send the full list to each reviewer and ask for a verdict per item: `CONFIRM`, `REJECT – reason` or `UNSURE`, checked against the code, plus anything important they now see missing. Continue the same agents (SendMessage) so they keep their context; if that is not available, start each reviewer again with the scope and the list.
4. **Decide**: keep a finding if the reviewer who found it **and at least one other** confirm it, or if only its finder backs it with concrete evidence (a failing scenario; for design findings the concrete cost in "why it matters") that nobody refuted. Items first raised in round 2 count as findings of their reviewer and need the same: send them to one other reviewer for a short check. Drop rejected ones (say why in one line). Order by severity. No third round.
5. **Report to the owner** (short, in the language the project rules ask for, else the owner's language): verdict, the kept findings (`file:line` – problem – fix), and how many were dropped. Fix them only if the owner asked for fixes.
