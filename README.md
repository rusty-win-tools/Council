<p align="center"><img src="docs/images/banner.svg" width="100%" alt="Rusty Council: Compare answers and highlight points of disagreement"></p>
<h1 align="center"><img src="docs/images/icon.svg" width="40" height="40" align="middle" alt=""> Rusty Council</h1>
<p align="center">
  <a href="https://github.com/rusty-win-tools/Council/actions/workflows/windows.yml"><img src="https://github.com/rusty-win-tools/Council/actions/workflows/windows.yml/badge.svg?branch=main" alt="Windows CI and release"></a>
  <a href="https://github.com/rusty-win-tools/Council/actions/workflows/security.yml"><img src="https://github.com/rusty-win-tools/Council/actions/workflows/security.yml/badge.svg?branch=main" alt="Repository security"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>
<p align="center"><a href="#windows-downloads">Install</a> &middot; <a href="#review-a-set-of-answers">Review a set of answers</a> &middot; <a href="#privacy-and-shortcuts">Shortcuts</a> &middot; <a href="#build-locally">Build</a> &middot; <a href="https://github.com/rusty-win-tools/Council/blob/main/docs/images/icon.ico?raw=true">Windows icon</a></p>

Compare answers you already have. Council runs locally on Windows, lines up similar claims and lists the original passages beneath a comparison table. It does **not** call a model, send a prompt, check facts or rate answers.

## Windows downloads

Choose the download that matches **Settings > System > About > System type**. No GitHub account is required.

| Your PC | Installer | Portable |
| --- | --- | --- |
| Intel or AMD (x64) | [Install x64](https://github.com/rusty-win-tools/Council/releases/latest/download/Council-windows-x64.msi) | [x64 ZIP](https://github.com/rusty-win-tools/Council/releases/latest/download/Council-windows-x64.zip) |
| Windows on Arm (ARM64) | [Install ARM64](https://github.com/rusty-win-tools/Council/releases/latest/download/Council-windows-arm64.msi) | [ARM64 ZIP](https://github.com/rusty-win-tools/Council/releases/latest/download/Council-windows-arm64.zip) |

- **Installer:** Close the app before updating. Run the MSI, then open **Rusty Council** from Start. It installs for your account only. Uninstall in **Settings > Apps** without removing your data or portable copies.
- **Portable:** Extract the **entire ZIP** into a new folder and run `Council.exe`. Keep `rusty-council-engine.exe`, the runtime, resources and subfolders together.

Both formats contain the WinUI 3 app, its local Rust engine, .NET and the Windows App SDK.
`Council.exe` alone is not a portable copy. To check the download in PowerShell, run
`Get-FileHash .\Council-windows-x64.msi -Algorithm SHA256`, replacing the filename with your MSI or ZIP.
Compare the hash with the entry in [SHA256SUMS.txt](https://github.com/rusty-win-tools/Council/releases/latest/download/SHA256SUMS.txt) from the same release.

No account, model server or API key is needed.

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

Council makes no network requests except for optional app update checks. One working draft, including original text, labels, title and notes, autosaves as plain JSON in `%LOCALAPPDATA%\Rusty\Council.WinUI\workspace.json`. Appearance is stored alongside it. Edits invalidate the comparison, not your notes; review those again after changes. A draft that cannot be read is not replaced. Close the app before backing up or restoring the file. Clipboard copies and chosen exports contain the original excerpts.

| Shortcut | Action |
| --- | --- |
| Ctrl+O / Ctrl+N | Import files / add answer |
| Ctrl+Enter | Compare |
| Ctrl+F | Search the claim map |
| Ctrl+S | Go to review or preview; save from preview |
| Esc | Return from original or preview |
| Ctrl+B | Toggle compact sidebar |

## App updates

**App updates > Check for updates** compares this copy with the latest stable release on GitHub.
Turn on **Check automatically** for daily checks while the app is open and an in-app notice for each new version.
Checks are optional and off by default. They request only this app's public release address, never upload
your files or install anything. Check preferences and results are saved locally.

## Worksets and offline guide

Open **Worksets** from the sidebar or press **Ctrl+Alt+J**. Search page names,
saved worksets and the built-in guide. Press Enter to open the first matching page.
Choose **Build**, add pages in the order you use them, rearrange the steps and
save a named workset. Reopen it under **Saved** and choose a step to go there.
Press **Ctrl+Alt+J** again to pick up at the next step. A step changes the view;
it never automatically runs a command. Up to 24 worksets are stored locally in
`worksets.txt` alongside appearance settings.

To reuse inputs, drop them into the app first. **Attach last drop** adds up to
64 local paths to a draft. Saving records the paths in plain text, not the files
or unsaved changes. Review the list and use **Open inputs in this view** to send
it through the normal drop handler. Existing format and item limits still apply.
Removing a workset never removes source files.

From Hub or a shortcut, `Council.exe --handoff "C:\Example\input"` routes local
paths through the same import flow at startup. Use supported input types only.

## WinUI 3 and local builds

The Windows downloads use WinUI 3 and a local Rust engine. Settings and
Worksets live in `%LOCALAPPDATA%\Rusty\Council.WinUI`, separate from the classic app.

For a framework-dependent build, use the .NET 10 SDK, Windows App Runtime 2, stable Rust
for MSVC, Visual C++ tools and the Windows SDK:

```powershell
dotnet build .\winui\RustyCouncil.csproj -c Release -r win-x64 -p:Platform=x64
cargo test --locked --release --manifest-path .\winui\engine\Cargo.toml
```

Open `Council.exe` in the build output. Keep `rusty-council-engine.exe` and
the other output files beside it. Press **Ctrl+Alt+J** for Worksets and help.

For a self-contained build, run `.\release.ps1` from the repository root.
It checks the Rust engine, publishes the WinUI project and verifies the ZIP
under `dist`. The root Cargo project also contains the classic interface.
GitHub Actions builds x64 and ARM64, checks the installers against the ZIPs,
and publishes both formats and checksums only for the PR merge at the tip of `main`.

## Build locally

Use stable Rust with the Windows MSVC toolchain, Visual Studio C++ Build Tools, Windows SDK, Rustfmt and Clippy. The included `pulse_ui` uses eframe/egui. Cargo resolves text processing (`regex`, `unicode-segmentation`, `rust-stemmers`), native file dialogs (`rfd`), errors (`anyhow`), JSON persistence (`serde`, `serde_json`) and Windows resources (`winresource`) from the lockfile. The first build may need internet access to fetch crates.

```powershell
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
.\release.ps1
```

The release script builds for the host architecture by default and writes the verified archive to `dist`. Install the corresponding Rust target and MSVC libraries before using `-Architecture arm64` or `-Architecture x64`.

### Build the Windows installer

From the repository root in PowerShell 7.3 or later, with the .NET 10 SDK:

```powershell
.\release.ps1 -Architecture x64
.\installer\build.ps1 -Architecture x64
```

Use `arm64` in both commands for Windows on Arm. The installer script restores WiX 5.0.2
in a temporary folder and checks every installed file against the ZIP before writing
the MSI to `dist`.
