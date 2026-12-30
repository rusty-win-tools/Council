use crate::{
    alignment::{Filter, Row},
    workspace::{Workspace, letter},
};
use anyhow::{Context, Result, ensure};
use std::{fmt::Write as _, fs::File, io::Write as _, path::Path};

pub const METHOD: &str = "Council matches English wording, not truth. It splits lines, sentences and semicolons, removes common words and compares word stems. A match needs identical stems or at least two in common and 65% Dice overlap. Numbers and negation are checked separately. Missing means no match, not a denial. Paraphrases, reordered quantities, implied negatives and context can mislead.";

pub fn render(doc: &Workspace, rows: &[Row]) -> String {
    let mut out = String::from("COUNCIL  /  CLAIM REVIEW\n");
    if !doc.topic.trim().is_empty() {
        writeln!(out, "\n{}", doc.topic.trim()).unwrap();
    }
    for (i, answer) in doc.answers.iter().enumerate() {
        writeln!(out, "{}  {}", letter(i), answer.label.trim()).unwrap();
    }
    out.push_str("\nRows by filter (categories can overlap)\n");
    for filter in Filter::LIST {
        let count = rows
            .iter()
            .filter(|r| filter.includes(r, doc.answers.len()))
            .count();
        writeln!(out, "{}: {count}", filter.label()).unwrap();
    }
    writeln!(out, "\n{METHOD}").unwrap();
    if !doc.notes.trim().is_empty() {
        writeln!(out, "\nReviewer notes\n{}", doc.notes.trim()).unwrap();
    }
    for (index, row) in rows.iter().enumerate() {
        writeln!(
            out,
            "\n--- {}  /  {}  /  {} of {} answers ---",
            index + 1,
            row.label(),
            row.claims.len(),
            doc.answers.len()
        )
        .unwrap();
        if !row.anchors.is_empty() && row.claims.len() > 1 {
            writeln!(out, "Common stems: {}", row.anchors).unwrap();
        }
        for (i, answer) in doc.answers.iter().enumerate() {
            let label = answer.label.trim();
            match row.get(i) {
                Some(claim) => {
                    writeln!(
                        out,
                        "[{}] {label} · line {}, claim {}",
                        letter(i),
                        claim.line,
                        claim.ordinal
                    )
                    .unwrap();
                    writeln!(out, "    {}", claim.excerpt(doc)).unwrap();
                    writeln!(out, "    {}", claim.cues()).unwrap();
                }
                None => writeln!(out, "[{}] {label} · No matching claim", letter(i)).unwrap(),
            }
        }
    }
    out
}

pub fn save_new(path: &Path, text: &str) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("txt")),
        "Choose a .txt file for this plain-text review."
    );
    let mut file = File::create_new(path)
        .context("Choose a new file name; existing files are not replaced")?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alignment::compare;

    #[test]
    fn review_is_traceable_and_never_overwrites_an_existing_export() {
        let mut doc = Workspace::default();
        doc.answers[0].label = "Cedar".into();
        doc.answers[0].text = "Permit fee: $45.\nParking is free.".into();
        doc.answers[1].label = "Oak".into();
        doc.answers[1].text = "Permit fee: $50.".into();
        doc.notes = "Verify the amount.".into();
        let review = render(&doc, &compare(&doc).unwrap());
        assert!(review.contains("Different numbers"));
        assert!(review.contains("[A] Cedar · line 2, claim 2\n    Parking is free."));
        assert!(review.contains("[B] Oak · No matching claim"));
        assert!(review.contains("Verify the amount."));
        let path = std::path::PathBuf::from(format!("council-export-{}.txt", std::process::id()));
        save_new(&path, &review).unwrap();
        assert!(save_new(&path, "replacement").is_err());
        let saved = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(saved, review);
    }
}
