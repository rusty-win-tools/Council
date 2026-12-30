![Rusty Council](docs/images/banner.svg)

# Council

Compare answers you already have. Council runs locally on Windows, lines up similar claims and lists the original passages beneath a comparison table. It does **not** call a model, send a prompt, check facts or rate answers.

[Download the latest Windows release](https://github.com/rusty-win-tools/Council/releases/latest). Extract the x64 or ARM64 archive and run `Council.exe`. No account, model server or API key is needed.

## Review a set of answers

1. On **Answers**, optionally enter the question or a short title. Paste each answer into its own card and give it a unique label. Or drop/import UTF-8 `.txt`, `.md` or `.markdown` files, one answer per file. Markdown is read as plain text. File names become editable labels. Import fills unused default cards before adding cards; invalid selections leave the draft unchanged.
2. Choose **Compare**. In **Claim map**, letters refer to the cards. Each cell gives the claim number in that answer; a dash means no match. Select a row for line numbers, original excerpts, shared word stems and detected values or negative wording. **Read original** shows the whole answer and highlights the exact excerpt.
3. Search excerpts or labels, or choose a filter. **Numbers** includes differing values and missing numbers within matched claims. **Negation** means some matched claims have a negative cue and others do not. **Unique** has one answer; **Missing** has fewer than all answers. **Shared** has equal stem sets and cues. **Related** has different but overlapping wording without detected numeric or negation differences. Filters can overlap.
4. On **Review**, record what needs verification. **Preview export** includes every row, not just filtered results. Check it before copying or saving as a new UTF-8 `.txt` file. Existing files are not replaced. **Start over** clears the local draft after confirmation, not your input files or exports.

For example, compare “The museum opens at 9. Dogs are allowed.” with “Dogs aren't allowed. The museum opens at 10.” The order differs, but you should get a time discrepancy and a separate negation flag. Neither identifies the correct answer.

## How matches work

Council splits on lines, Unicode sentence boundaries and semicolons; it strips leading list markers but keeps excerpt offsets in the original. It lowercases words, removes common function words, stems English words and compares distinct stems. Identical sets qualify; otherwise at least two stems must match and `2 × shared / (left count + right count)` must reach 65%. Each new answer is paired greedily with the first excerpt of each row, strongest match first, at most once per row. Equal values and matching negation break ties.

Ordered digit quantities are compared separately, normalizing thousands separators, trailing decimal zeros and some currencies and units. Cues include *not*, *never*, *without*, *cannot* and *n't*. **These are review hints, not judgments.** Answer order, bare numbers, different subjects with similar words, paraphrases, long clauses, implicit or double negatives, dates, number words, unit conversions and non-English text can give misleading matches or misses. No match is not a denial. Check the cited wording in context.

Use 2–8 answers, up to 32,000 characters and 300 extracted claims each. Large files are rejected. Check the character counter after a long paste; the editor stops at the limit.

## Privacy and shortcuts

Council does not make network requests. One working draft, including original text, labels, title and notes, autosaves as plain JSON in `%LOCALAPPDATA%\Council\workspace.json`. Appearance is stored alongside it. Edits invalidate the comparison, not your notes; review those again after changes. A draft that cannot be read is not replaced. Close the app before backing up or restoring the file. Clipboard copies and chosen exports contain the original excerpts.

| Shortcut | Action |
| --- | --- |
| Ctrl+O / Ctrl+N | Import files / add answer |
| Ctrl+Enter | Compare |
| Ctrl+F | Search the claim map |
| Ctrl+S | Go to review or preview; save from preview |
| Esc | Return from original or preview |
| Ctrl+B | Toggle compact sidebar |

## Build locally

Use stable Rust with the Windows MSVC toolchain, Visual Studio C++ Build Tools, Windows SDK, Rustfmt and Clippy. The included `pulse_ui` uses eframe/egui. Cargo resolves text processing (`regex`, `unicode-segmentation`, `rust-stemmers`), native file dialogs (`rfd`), errors (`anyhow`), JSON persistence (`serde`, `serde_json`) and Windows resources (`winresource`) from the lockfile. The first build may need internet access to fetch crates.

```powershell
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
.\release.ps1
```

The release script builds for the host architecture by default and writes the verified archive to `dist`. Install the corresponding Rust target and MSVC libraries before using `-Architecture arm64` or `-Architecture x64`.
