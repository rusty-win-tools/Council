use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

pub const MAX_ANSWERS: usize = 8;
pub const MAX_CHARS: usize = 32_000;
pub const MAX_LABEL: usize = 48;
pub const MAX_TOPIC: usize = 240;
pub const MAX_NOTES: usize = 8_000;
const FORMAT: u8 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Answer {
    pub label: String,
    pub text: String,
}

impl Answer {
    fn empty(index: usize) -> Self {
        Self {
            label: format!("Answer {}", letter(index)),
            text: String::new(),
        }
    }
}

pub fn letter(index: usize) -> char {
    (b'A' + index as u8) as char
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Workspace {
    version: u8,
    pub topic: String,
    pub notes: String,
    pub answers: Vec<Answer>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            version: FORMAT,
            topic: String::new(),
            notes: String::new(),
            answers: vec![Answer::empty(0), Answer::empty(1)],
        }
    }
}

impl Workspace {
    pub fn load(path: &Path) -> Result<Self> {
        let file = match File::open(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            other => other?,
        };
        let mut data = Vec::new();
        let limit = 2 * 1024 * 1024;
        file.take(limit + 1).read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= limit, "Workspace exceeds 2 MiB");
        let doc: Self = serde_json::from_slice(&data).context("Unreadable workspace")?;
        doc.check_limits()?;
        Ok(doc)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.check_limits()?;
        pulse_ui::save(path, serde_json::to_vec(self)?)?;
        Ok(())
    }

    fn check_limits(&self) -> Result<()> {
        ensure!(self.version == FORMAT, "Unsupported workspace version");
        ensure!(
            (1..=MAX_ANSWERS).contains(&self.answers.len())
                && self.topic.chars().count() <= MAX_TOPIC
                && self.notes.chars().count() <= MAX_NOTES
                && self.answers.iter().all(|a| {
                    a.text.chars().count() <= MAX_CHARS && a.label.chars().count() <= MAX_LABEL
                }),
            "Workspace fields exceed the editing limits"
        );
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        self.check_limits()?;
        ensure!(self.answers.len() >= 2, "Add at least two answers.");
        let mut labels = Vec::new();
        for (i, a) in self.answers.iter().enumerate() {
            let label = a.label.trim().to_lowercase();
            ensure!(
                !label.is_empty() && !a.label.contains(char::is_control),
                "Give answer {} a single-line label.",
                letter(i)
            );
            ensure!(
                !labels.contains(&label),
                "Use different labels for each answer. “{}” occurs twice.",
                a.label.trim()
            );
            ensure!(
                !a.text.trim().is_empty(),
                "Paste text into “{}” or remove that answer.",
                a.label.trim()
            );
            labels.push(label);
        }
        Ok(())
    }

    pub fn add_empty(&mut self) {
        if self.answers.len() == MAX_ANSWERS {
            return;
        }
        let mut answer = Answer::empty(self.answers.len());
        answer.label = self.available_label(&answer.label);
        self.answers.push(answer);
    }

    fn available_label(&self, base: &str) -> String {
        let trimmed: String = base.trim().chars().filter(|c| !c.is_control()).collect();
        let base = if trimmed.is_empty() { "File" } else { &trimmed };
        let mut n = 1;
        loop {
            let suffix = if n == 1 {
                String::new()
            } else {
                format!(" ({n})")
            };
            let mut name: String = base.chars().take(MAX_LABEL - suffix.len()).collect();
            name.push_str(&suffix);
            if !self
                .answers
                .iter()
                .any(|x| x.label.trim().to_lowercase() == name.trim().to_lowercase())
            {
                return name;
            }
            n += 1;
        }
    }

    pub fn with_files(mut self, files: &[PathBuf]) -> Result<Self> {
        ensure!(
            files.len() <= MAX_ANSWERS,
            "Choose at most {MAX_ANSWERS} files."
        );
        for path in files {
            let slot = self
                .answers
                .iter()
                .enumerate()
                .position(|(i, a)| a.text.is_empty() && a.label == Answer::empty(i).label);
            ensure!(
                slot.is_some() || self.answers.len() < MAX_ANSWERS,
                "There is room for {MAX_ANSWERS} answers. Import fewer files or remove an answer."
            );
            let base = path.file_stem().unwrap_or_default().to_string_lossy();
            let answer = Answer {
                label: self.available_label(&base),
                text: read_answer(path)
                    .with_context(|| format!("Cannot import {}", path.display()))?,
            };
            if let Some(index) = slot {
                self.answers[index] = answer;
            } else {
                self.answers.push(answer);
            }
        }
        Ok(self)
    }
}

fn read_answer(path: &Path) -> Result<String> {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    ensure!(
        matches!(ext.as_str(), "txt" | "md" | "markdown") && path.is_file(),
        "Choose UTF-8 .txt or .md files"
    );
    let mut bytes = Vec::new();
    File::open(path)?
        .take((4 * MAX_CHARS + 4) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 4 * MAX_CHARS + 3,
        "File exceeds the answer size limit"
    );
    let text = std::str::from_utf8(&bytes)
        .context("Expected UTF-8 text")?
        .trim_start_matches('\u{feff}');
    ensure!(
        !text.contains('\0') && !text.trim().is_empty(),
        "The file is empty or binary"
    );
    ensure!(
        text.chars().count() <= MAX_CHARS,
        "Limit: {MAX_CHARS} characters per answer"
    );
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_fill_only_unused_slots_and_save_the_original_answers() {
        let stem = format!("council-fixture-{}", std::process::id());
        let file = PathBuf::from(format!("{stem}.md"));
        let save = PathBuf::from(format!("{stem}.json"));
        assert!(!file.exists() && !save.exists());
        std::fs::write(
            &file,
            "\u{feff}The library opens at 8.\r\nDogs are allowed.",
        )
        .unwrap();
        let mut doc = Workspace::default();
        doc.answers[0].text = "Dogs are not allowed.".into();
        let mut doc = doc.with_files(&[file.clone(), file.clone()]).unwrap();
        std::fs::remove_file(file).unwrap();
        assert_eq!(doc.answers.len(), 3);
        assert_eq!(doc.answers[0].text, "Dogs are not allowed.");
        assert_eq!(
            doc.answers[1].text,
            "The library opens at 8.\r\nDogs are allowed."
        );
        assert_eq!(doc.answers[2].label, format!("{stem} (2)"));
        doc.validate().unwrap();
        doc.notes = "Check hours with the library.".into();
        doc.save(&save).unwrap();
        let restored = Workspace::load(&save).unwrap();
        std::fs::remove_file(save).unwrap();
        assert_eq!(restored, doc);
    }

    #[test]
    fn unfinished_drafts_are_not_valid_comparisons() {
        let mut doc = Workspace::default();
        assert!(doc.validate().is_err());
        for a in &mut doc.answers {
            a.text = "Five grants were awarded.".into();
        }
        doc.answers[1].label = " answer a ".into();
        assert!(doc.validate().is_err());
    }
}
