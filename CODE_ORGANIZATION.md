# How to keep the code tidy

Rules for keeping a codebase organized when an AI assistant writes most of it. They work in any language.

`CLAUDE.md` points here. In this project `cargo xtask check` runs the checks of section 6 and ends with `ALLGREEN`.

## 1. Structure

- **One direction of dependencies.** Split the project into layers and let each one use only the layers below it:
  1. Core: basic types and pure calculations
  2. Model: the data and every way it can change
  3. Services: files, network, devices
  4. Interface: screens, commands
  5. App: connects everything
- **Pure logic stays out of the interface.** If a function only turns data into other data, it belongs in core or model, where it is easy to test.
- **One file, one topic.** The first lines of a file say in one or two sentences what it is for. If that needs an "and", split the file.
- **Split by meaning, not by size.** Treat about 500 lines per file and 60 lines per function as a reason to look, not as a hard limit. A long function may stay when its order matters. Write down why.
- **Group state that belongs together.** When a central object collects dozens of fields, make named groups, such as `recording`, `plugins` and `windows`.

## 2. Names and comments

- Name things after what they mean to the user, and use the same word everywhere (code, interface, docs).
- Give constants a name and a unit: `SAVE_EVERY_SECONDS = 30`, not a bare `30`.
- Comments explain **why**. The code already shows what it does.
- Every public function has a short description, including what happens in special cases.
- No dead code and no commented-out code. Git remembers it.

## 3. Changing code

- **Look first.** Search for existing code that does the job before writing something new.
- **No second copy.** When the same logic is needed again, move it to a shared place.
- **Refactoring and new behaviour are separate commits.** A refactoring changes nothing the user can notice.
- **Fix the cause.** If the same kind of bug can occur elsewhere, check those places too.
- **Small side finds:** fix them right away if they are tiny and related, otherwise note them under "Open issues".
- **One way to change data.** All changes go through the same mechanism, so undo, saving and tests work for each of them.

## 4. Errors

- Errors have clear types in the lower layers and become readable messages in the interface.
- A message says what happened and what the user can do.
- Never hide an error silently. If ignoring it is right, a comment says why.
- Treat everything from outside (files, network, user input) as possibly broken.

## 5. Tests

- Every new behaviour gets a test, and every fixed bug gets a test that would have caught it.
- **Prove the test.** Switch the fix off once and check that the test fails.
- Name tests after the behaviour: `a_deleted_item_can_be_restored`.
- Test edges: empty, one, very many, broken, twice in a row.
- For output that is hard to describe (sound, images, reports), save a reference result and compare against it. Renew it only for intended changes.
- Look at visible changes in the running app too. Tests do not notice an ugly or unclickable button.

## 6. Before every commit

Run all three, and commit only when everything is green:

1. Formatter: `cargo fmt --all`
2. Linter, warnings count as errors: `cargo clippy --workspace --all-targets -- -D warnings`
3. All tests: `cargo test --workspace`

Put them into one script that prints a clear final line such as `ALLGREEN`, and let the commit step check for that line. Reading the output by eye is how red tests get committed.

## 7. Commits

- Small and about one thing.
- The first line has a type and says what changed for the user: `feat:`, `fix:`, `refactor:`, `test:`, `docs:`.
- The text below says why.
- No secrets, no generated files, no downloads.

## 8. Working order for a task

1. Read the relevant code and the notes.
2. For anything not trivial, write a short plan: files, steps, tests, risks.
3. Ask the owner only about decisions that are hard to reverse or a matter of taste. Decide the rest and write it down.
4. Build in small steps that each work.
5. Have the change reviewed by someone who did not write it (a person or a second agent).
6. Fix the findings, run all checks again, commit.
7. Update the docs.

## 9. Documents

| File | Holds |
|---|---|
| `README.md`, `README.de.md` | what it does, how to install and build it; always changed together. Layout shared with the owner's other apps |
| `docs/GUIDE.md` | everything the program can do, by topic |
| `ARCHITECTURE.md` | how the code is built today |
| `ROADMAP.md` | what is done, what is next |
| `NOTES.md` | decisions with date and reason, open issues, known limits |
| `CLAUDE.md` | rules for the AI assistant |

- Each fact lives in one place. Other files link to it.
- Docs change in the same commit as the behaviour they describe.
- Every folder without code has a short `README.md` that says what lives there.
- A decision without its reason is worth little. Always write down both.

## 10. Regular cleanup

After every larger phase:

- Look for the longest files and functions, and split those that mix topics.
- Remove what nothing uses any more.
- Check that the docs still match the code.
- Go through "Open issues": do it, or delete it.
- Update dependencies in a commit of its own.

## Short version for CLAUDE.md

```markdown
- Dependencies point one way: core → model → services → interface → app.
- One topic per file. Pure logic never lives in the interface.
- Search before writing; no duplicate logic, no dead code.
- Refactoring and new behaviour are separate commits.
- Every fix has a test that fails without it.
- Commit only when formatter, linter and all tests are green.
- Every change is reviewed by someone who did not write it.
- Docs and decisions are updated in the same commit.
```
