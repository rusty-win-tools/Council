use anyhow::{Context, Result, bail, ensure};
use rusty_council_engine::{
    alignment::{self, Filter, Row},
    review,
    workspace::{self, MAX_ANSWERS, Workspace, letter},
};
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
};

const PAGE_SIZE: usize = 25;

#[derive(Default)]
pub struct Engine {
    draft: Option<Draft>,
}

impl Engine {
    pub fn handle(&mut self, request: &Value) -> Result<Value> {
        if self.draft.is_none() {
            ensure!(
                request["op"] == "open",
                "Reopen Council to recover your last saved draft."
            );
            self.draft = Some(Draft::load(crate::data_dir()?.join("workspace.json"))?);
        }
        self.draft.as_mut().unwrap().handle(request)
    }
}

struct Draft {
    path: PathBuf,
    doc: Workspace,
    rows: Vec<Row>,
    preview: Option<String>,
    import: Option<Import>,
    serial: u64,
}

struct Import {
    before: Workspace,
    after: Workspace,
}

fn check_location(path: &Path) -> Result<()> {
    ensure!(crate::store::local(path), "Choose a local Windows drive.");
    let drive = path.to_string_lossy().as_bytes()[0];
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    ensure!(
        matches!(
            unsafe { GetDriveTypeW(root.as_ptr()) },
            DRIVE_FIXED | DRIVE_REMOVABLE
        ),
        "Choose a fixed or removable local drive."
    );
    let mut part = PathBuf::new();
    for component in path.components() {
        part.push(component);
        if matches!(component, Component::Normal(_)) {
            let info = fs::symlink_metadata(&part).context("The selected item is unavailable.")?;
            ensure!(
                info.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT)
                    == 0,
                "Choose a local copy, not a link or online-only file."
            );
        } else {
            ensure!(
                !matches!(component, Component::ParentDir),
                "Choose a full path without parent segments."
            );
        }
    }
    Ok(())
}

impl Draft {
    fn load(path: PathBuf) -> Result<Self> {
        let doc = Workspace::load(&path).context(
            "Cannot open the local draft. Back it up and repair it or move it aside. It has not been replaced."
        )?;
        Ok(Self {
            path,
            doc,
            rows: vec![],
            preview: None,
            import: None,
            serial: 0,
        })
    }

    fn commit(&mut self, next: Workspace) -> Result<()> {
        if next == self.doc {
            return Ok(());
        }
        ensure!(
            Workspace::load(&self.path)? == self.doc,
            "A different window changed the local draft. Copy your edits before reopening."
        );
        next.save(&self.path)
            .context("Cannot save the local draft")?;
        if next.answers != self.doc.answers {
            self.rows.clear();
        }
        self.import = None;
        self.preview = None;
        self.doc = next;
        Ok(())
    }

    fn edit(&mut self, request: &Value) -> Result<()> {
        let mut next = workspace::draft(&request["draft"])?;
        match request["op"].as_str() {
            Some("add") => {
                ensure!(
                    next.answers.len() < MAX_ANSWERS,
                    "Keep up to eight answers."
                );
                next.add_empty();
            }
            Some("remove") => {
                let index: usize = serde_json::from_value(request["index"].clone())?;
                ensure!(
                    index < next.answers.len() && next.answers.len() > 1,
                    "Keep at least one answer card."
                );
                next.answers.remove(index);
            }
            Some("reset") => next = Workspace::default(),
            _ => {}
        }
        self.commit(next)
    }

    fn review_import(&mut self, request: &Value) -> Result<Value> {
        self.import = None;
        let before = workspace::draft(&request["draft"])?;
        let paths: Vec<PathBuf> = serde_json::from_value(request["paths"].clone())?;
        ensure!(
            (1..=MAX_ANSWERS).contains(&paths.len()),
            "Choose one to eight answer files."
        );
        for path in &paths {
            check_location(path)?;
        }
        let after = before.clone().with_files(&paths)?;
        let additions: Vec<_> = after
            .answers
            .iter()
            .enumerate()
            .filter(|(i, answer)| before.answers.get(*i) != Some(*answer))
            .zip(&paths)
            .map(|((i, answer), path)| {
                json!({
                    "slot":letter(i), "label":answer.label, "length":answer.text.chars().count(),
                    "source":path, "text":answer.text
                })
            })
            .collect();
        self.serial += 1;
        self.import = Some(Import { before, after });
        Ok(json!({"review":self.serial,"additions":additions}))
    }

    fn handle(&mut self, request: &Value) -> Result<Value> {
        match request["op"].as_str().unwrap_or_default() {
            "open" => Ok(json!(self.doc)),
            "reviewImport" => self.review_import(request),
            "dismissImport" => {
                self.import = None;
                Ok(Value::Null)
            }
            "applyImport" => {
                let import = self.import.take().context("Review the files first.")?;
                ensure!(
                    request["review"] == self.serial
                        && workspace::draft(&request["draft"])? == import.before,
                    "The draft or selection changed. Review the files again."
                );
                self.commit(import.after)?;
                Ok(json!(self.doc))
            }
            "add" | "remove" | "reset" => {
                self.edit(request)?;
                Ok(json!(self.doc))
            }
            "save" => {
                self.edit(request)?;
                Ok(Value::Null)
            }
            "compare" => {
                self.edit(request)?;
                if self.rows.is_empty() {
                    self.rows = alignment::compare(&self.doc)?;
                }
                let counts = Filter::LIST.map(|filter| {
                    json!({
                        "name":filter.label(), "count":self.rows.iter()
                            .filter(|row| filter.includes(row, self.doc.answers.len())).count()
                    })
                });
                Ok(json!({"filters":counts, "method":review::METHOD}))
            }
            "map" => self.claim_map(request),
            "detail" => self.detail(request),
            "preview" => {
                self.edit(request)?;
                ensure!(
                    !self.rows.is_empty(),
                    "Compare the answers before preparing a review."
                );
                let text = review::render(&self.doc, &self.rows);
                self.preview = Some(text.clone());
                Ok(json!(text))
            }
            "export" => {
                let path = Path::new(request["path"].as_str().context("Choose a text file.")?);
                ensure!(crate::store::local(path), "Choose a local Windows drive.");
                check_location(path.parent().context("Choose a local folder.")?)?;
                let text = self
                    .preview
                    .as_deref()
                    .context("Preview the full review first.")?;
                review::save_new(path, text)?;
                Ok(Value::Null)
            }
            _ => bail!("Unknown Council action."),
        }
    }

    fn claim_map(&self, request: &Value) -> Result<Value> {
        ensure!(!self.rows.is_empty(), "Compare the answers first.");
        let filter = Filter::LIST
            .into_iter()
            .find(|f| f.label() == request["filter"])
            .context("Choose a claim filter.")?;
        let query = request["query"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let offset = request["offset"].as_u64().unwrap_or_default() as usize;
        let labels: Vec<_> = self
            .doc
            .answers
            .iter()
            .map(|a| a.label.to_lowercase())
            .collect();
        let visible: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                filter.includes(row, labels.len())
                    && (query.is_empty()
                        || row.claims.iter().any(|claim| {
                            labels[claim.answer].contains(&query)
                                || claim.excerpt(&self.doc).to_lowercase().contains(&query)
                        }))
            })
            .collect();
        let page: Vec<_> = visible
            .iter()
            .skip(offset)
            .take(PAGE_SIZE)
            .map(|(index, row)| {
                let cells: Vec<_> = (0..labels.len())
                    .map(|answer| row.get(answer).map(|c| c.ordinal))
                    .collect();
                let excerpt: String = row.claims[0].excerpt(&self.doc).chars().take(180).collect();
                json!({"index":index, "title":excerpt, "finding":row.label(), "cells":cells})
            })
            .collect();
        Ok(json!({"total":visible.len(), "rows":page, "pageSize":PAGE_SIZE}))
    }

    fn detail(&self, request: &Value) -> Result<Value> {
        let index: usize = serde_json::from_value(request["index"].clone())?;
        let row = self.rows.get(index).context("Select a claim.")?;
        let claims: Vec<_> = self
            .doc
            .answers
            .iter()
            .enumerate()
            .map(|(i, answer)| {
                let claim = row.get(i).map(|c| {
                    let (before, excerpt, after) = c.line_parts(&self.doc);
                    json!({"line":c.line, "ordinal":c.ordinal, "before":before, "excerpt":excerpt,
                       "after":after, "cues":c.cues()})
                });
                json!({"name":format!("{}  ·  {}", letter(i), answer.label.trim()), "match":claim})
            })
            .collect();
        Ok(json!({
            "finding":row.label(), "claims":claims, "matched":row.claims.len(),
            "common":if row.claims.len() > 1 { &row.anchors } else { "" }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn draft(name: &str) -> Draft {
        let path = PathBuf::from("src").join(format!(".{name}-{}.json", std::process::id()));
        assert!(!path.exists());
        Draft::load(path).unwrap()
    }

    fn question() -> Workspace {
        let mut doc = Workspace::default();
        doc.answers[0].text = "🕗  Museum opens at 8. Dogs are allowed.".into();
        doc.answers[1].text = "Dogs aren't allowed.\r\nMuseum opens at 9.".into();
        doc
    }

    #[test]
    fn map_filters_keep_absolute_row_ids_and_original_context() {
        let mut app = draft("map");
        app.handle(&json!({"op":"compare","draft":question()}))
            .unwrap();
        let map = app
            .handle(&json!({"op":"map", "filter":"Negation","query":"DOGS"}))
            .unwrap();
        assert_eq!(map["total"], 1);
        assert_eq!(map["rows"][0]["cells"], json!([2, 1]));
        let detail = app
            .handle(&json!({"op":"detail","index":map["rows"][0]["index"]}))
            .unwrap();
        let original = &detail["claims"][0]["match"];
        assert_eq!(original["before"], "🕗  Museum opens at 8. ");
        assert_eq!(original["excerpt"], "Dogs are allowed.");
        let text = app
            .handle(&json!({"op":"preview","draft":question()}))
            .unwrap();
        assert!(text.as_str().unwrap().contains("Different numbers"));
        fs::remove_file(app.path).unwrap();
    }

    #[test]
    fn notes_preserve_the_map_but_never_export_a_stale_preview() {
        let mut app = draft("notes");
        let mut doc = question();
        app.handle(&json!({"op":"compare","draft":doc})).unwrap();
        app.handle(&json!({"op":"preview","draft":doc})).unwrap();
        doc.notes = "Verify the schedule".into();
        doc.topic = "Hours".into();
        app.handle(&json!({"op":"save","draft":doc})).unwrap();
        assert!(app.preview.is_none() && !app.rows.is_empty());
        doc.answers[1].text.clear();
        app.handle(&json!({"op":"save","draft":doc})).unwrap();
        assert!(app.rows.is_empty());
        assert_eq!(Workspace::load(&app.path).unwrap(), doc);
        fs::remove_file(app.path).unwrap();
    }

    #[test]
    fn invalid_batch_and_concurrent_changes_leave_the_previous_draft_intact() {
        let mut app = draft("import");
        let doc = Workspace::default();
        let valid = std::path::absolute(app.path.with_extension("md")).unwrap();
        let invalid = valid.with_extension("txt");
        fs::write(&valid, "A note").unwrap();
        fs::write(&invalid, [0xff]).unwrap();
        assert!(
            app.handle(&json!({"op":"reviewImport","draft":doc,"paths":[valid,invalid]}))
                .is_err()
        );
        assert!(app.doc == doc && !app.path.exists());
        question().save(&app.path).unwrap();
        assert!(app.handle(&json!({"op":"add","draft":doc})).is_err());
        assert_eq!(Workspace::load(&app.path).unwrap(), question());
        for path in [valid, invalid, app.path] {
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn import_review_pairs_each_source_with_its_slot_and_cancel_keeps_the_draft_private() {
        let mut app = draft("cancel");
        let mut doc = Workspace::default();
        doc.answers[1].text = "In progress".into();
        let a = std::path::absolute(app.path.with_extension("txt")).unwrap();
        let b = a.with_extension("md");
        fs::write(&a, "First").unwrap();
        fs::write(&b, "Second").unwrap();
        let review = app
            .handle(&json!({"op":"reviewImport","draft":doc,"paths":[a,b]}))
            .unwrap();
        for (item, slot, source, text) in [
            (&review["additions"][0], "A", &a, "First"),
            (&review["additions"][1], "C", &b, "Second"),
        ] {
            assert_eq!(item["slot"], slot);
            assert_eq!(item["source"], json!(source));
            assert_eq!(item["text"], text);
        }
        assert_ne!(
            review["additions"][0]["label"],
            review["additions"][1]["label"]
        );
        app.handle(&json!({"op":"dismissImport"})).unwrap();
        assert!(
            app.handle(&json!({"op":"applyImport","review":review["review"],"draft":doc}))
                .is_err()
        );
        assert!(!app.path.exists());
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
    }

    #[test]
    fn reviewed_files_fill_only_empty_slots_and_never_reread_after_approval() {
        let mut app = draft("approved");
        let mut doc = Workspace::default();
        doc.answers[0].text = "My unsaved answer".into();
        let path = std::path::absolute(app.path.with_extension("md")).unwrap();
        fs::write(&path, "Imported\r\nanswer").unwrap();
        let request = json!({"op":"reviewImport","draft":doc,"paths":[path]});
        let review = app.handle(&request).unwrap();
        assert_eq!(review["additions"][0]["slot"], "B");
        assert!(!app.path.exists());
        let mut changed = doc.clone();
        changed.topic = "Newer draft".into();
        assert!(
            app.handle(&json!({"op":"applyImport","draft":changed,"review":review["review"]}))
                .is_err()
        );
        let review = app.handle(&request).unwrap();
        fs::remove_file(&path).unwrap();
        let approve = json!({"op":"applyImport","draft":doc,"review":review["review"]});
        let saved = app.handle(&approve).unwrap();
        assert_eq!(saved["answers"][0]["text"], "My unsaved answer");
        assert_eq!(saved["answers"][1]["text"], "Imported\r\nanswer");
        assert!(app.handle(&approve).is_err());
        fs::remove_file(app.path).unwrap();
    }
}
