---
name: pair-coding
description: Build a very big and difficult task with two coders (coder-a, coder-b) working in parallel on a planner's split, then cross-review and integrate. Use only for very big and difficult tasks or when the owner asks; normal tasks are coded directly.
---

# Pair coding

Agent names: installed as a plugin, the agents appear as `code-agents:<name>` (e.g. `code-agents:planner`); use the form your agent list shows. You (the orchestrator) own the interface, the shared files (build files, manifests, lockfiles) and every decision below.

1. **Plan**: run `planner` with the task and ask for a **split for two coders**: Package A (core) and Package B (integration) with disjoint files, the shared interface (types and signatures), the shared files, parallel or which goes first, and who updates which docs. Ask the owner only the questions the plan marks as theirs.
2. **Interface first**: write the interface and any shared-file changes yourself (types, signatures, stubs without `todo`s that compile) and make the project build, so both coders start from the same base.
3. **Code**: start `coder-a` (Package A) and `coder-b` (Package B), each with: the plan, its package, the interface, the files it may touch and "do not commit".
   - In parallel only if the plan says they are independent and their files are disjoint; otherwise one after the other in the plan's order.
   - If your agent tool can give each coder its own git worktree, do that and merge both into the main checkout afterwards. Otherwise they share the checkout and run only checks scoped to their own files (their agent rules say so).
   - If a coder stops and reports that it needs a change to the interface, a shared file or the other package: make the change yourself (or decide against it), rebuild, and continue that coder (SendMessage to the same agent if available, else start it again with the plan, its package and the change).
4. **Cross-review**: send each coder the other's report and diff, new files included (`git add -N <their files>` first, then `git diff -- <their files>`), and ask for a review. Continue the same agents if you can (SendMessage), else start new ones with the plan, the package and the diff. Check each reported problem against the code yourself; the coder who owns the file fixes the confirmed ones.
5. **Integrate**: run the project's full checks (formatter, linter, all tests). Then one `code-reviewer` pass on the whole change (the three-reviewer team only if the owner asks). On `fix first`: fix the findings, re-run the full checks, and allow at most one more `code-reviewer` pass.
6. **Stop rule**: after two fix rounds (cross-review or review) with problems left, stop and report them to the owner instead of looping.
7. Commit as the project requires, make sure the docs from the plan are updated (by whoever the plan assigned, else by you), and report to the owner in plain words, in the language the project rules ask for, what to click / run to see it.
