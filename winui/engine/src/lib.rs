#[path = r"..\..\..\src\alignment.rs"]
pub mod alignment;
#[path = r"..\..\..\src\review.rs"]
pub mod review;
pub mod store;

pub mod workspace {
    use super::store as pulse_ui;

    pub fn draft(value: &serde_json::Value) -> anyhow::Result<Workspace> {
        let doc = Workspace::deserialize(value)?;
        doc.check_limits()?;
        Ok(doc)
    }

    include!(r"..\..\..\src\workspace.rs");
}
