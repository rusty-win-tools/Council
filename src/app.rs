use crate::{
    alignment::{self, Filter, Row, Values},
    review,
    workspace::{MAX_ANSWERS, MAX_CHARS, MAX_LABEL, MAX_NOTES, MAX_TOPIC, Workspace, letter},
};
use anyhow::{Result, anyhow};
use pulse_ui::{
    self as p, Palette, Shell, eframe,
    egui::{self, Align, Context, Key, Label, Modifiers, RichText, ScrollArea, TextEdit, Ui},
};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

const ANSWERS: usize = 0;
const FINDINGS: usize = 1;
const REVIEW: usize = 2;

struct Job<T> {
    title: &'static str,
    receive: mpsc::Receiver<Result<T>>,
}

impl<T: Send + 'static> Job<T> {
    fn start(
        ctx: &Context,
        title: &'static str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Self {
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        });
        Self { title, receive }
    }

    fn take(&self) -> Option<Result<T>> {
        match self.receive.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err(anyhow!("{} stopped unexpectedly.", self.title))),
        }
    }
}

enum Output {
    Loaded(Workspace),
    Imported(Workspace, usize),
    Compared(Vec<Row>),
    Preview(String),
    Written(PathBuf),
}

#[derive(Clone, Copy)]
enum Confirmation {
    Remove(usize),
    Reset,
    Close,
}

#[derive(Default)]
struct Findings {
    rows: Arc<Vec<Row>>,
    counts: [usize; Filter::LIST.len()],
    filter: Filter,
    query: String,
    visible: Vec<usize>,
    selected: usize,
    source: Option<usize>,
    scroll_source: bool,
    preview: Option<Arc<String>>,
}

impl Findings {
    fn new(rows: Vec<Row>, doc: &Workspace) -> Self {
        let counts = Filter::LIST.map(|f| {
            rows.iter()
                .filter(|r| f.includes(r, doc.answers.len()))
                .count()
        });
        Self {
            counts,
            visible: (0..rows.len()).collect(),
            rows: Arc::new(rows),
            ..Default::default()
        }
    }

    fn filter(&mut self, doc: &Workspace) {
        let mut search = p::TextFilter::new(self.query.trim());
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                (self.filter.includes(row, doc.answers.len())
                    && row.claims.iter().any(|c| {
                        search.matches(c.excerpt(doc))
                            || search.matches(&doc.answers[c.answer].label)
                    }))
                .then_some(i)
            })
            .collect();
        if !self.visible.contains(&self.selected) {
            self.selected = self.visible.first().copied().unwrap_or_default();
        }
    }
}

pub struct Council {
    shell: Shell,
    page: usize,
    doc: Workspace,
    findings: Findings,
    editor_generation: u64,
    focus: Option<usize>,
    ready: bool,
    job: Option<Job<Output>>,
    error: Option<String>,
    confirmation: Option<Confirmation>,
    revision: u64,
    saved: u64,
    save_at: Instant,
    saving: Option<Job<u64>>,
    save_error: Option<String>,
    closing: bool,
    discard: bool,
}

impl Council {
    pub fn new(cc: &eframe::CreationContext<'_>, shell: Shell) -> Self {
        let path = shell.dir.join("workspace.json");
        let job = Job::start(&cc.egui_ctx, "Opening local draft", move || {
            Workspace::load(&path).map(Output::Loaded)
        });
        Self {
            shell,
            page: ANSWERS,
            doc: Workspace::default(),
            findings: Findings::default(),
            editor_generation: 0,
            focus: None,
            ready: false,
            job: Some(job),
            error: None,
            confirmation: None,
            revision: 0,
            saved: 0,
            save_at: Instant::now(),
            saving: None,
            save_error: None,
            closing: false,
            discard: false,
        }
    }

    fn edited(&mut self, inputs_changed: bool) {
        self.revision += 1;
        self.save_at = Instant::now() + Duration::from_millis(500);
        self.error = None;
        if inputs_changed {
            self.findings = Findings::default();
        } else {
            self.findings.preview = None;
        }
    }

    fn autosave(&mut self, ctx: &Context) {
        if let Some(result) = self.saving.as_ref().and_then(Job::take) {
            self.saving = None;
            match result {
                Ok(revision) => self.saved = revision,
                Err(e) => self.save_error = Some(format!("Could not save draft: {e:#}")),
            }
        }
        let needs_save = self.revision != self.saved;
        if !self.discard
            && ctx.input(|i| i.viewport().close_requested())
            && (needs_save || self.job.is_some())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
        }
        if self.closing && self.job.is_none() {
            if !needs_save {
                self.closing = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.save_error.is_some() {
                self.closing = false;
                self.confirmation = Some(Confirmation::Close);
            }
        }
        if needs_save && self.saving.is_none() && self.save_error.is_none() {
            let delay = self.save_at.saturating_duration_since(Instant::now());
            if self.closing || delay.is_zero() {
                let doc = self.doc.clone();
                let revision = self.revision;
                let path = self.shell.dir.join("workspace.json");
                self.saving = Some(Job::start(ctx, "Saving draft", move || {
                    doc.save(&path)?;
                    Ok(revision)
                }));
            } else {
                ctx.request_repaint_after(delay);
            }
        }
        if self.saving.is_some() || self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn complete(&mut self) {
        let Some(result) = self.job.as_ref().and_then(Job::take) else {
            return;
        };
        self.job = None;
        match result {
            Ok(Output::Loaded(doc)) => {
                self.doc = doc;
                self.ready = true;
                self.page = ANSWERS;
            }
            Ok(Output::Imported(doc, count)) => {
                self.doc = doc;
                self.editor_generation += 1;
                self.edited(true);
                self.shell.notice(format!(
                    "Imported {count} answer(s). Check their labels before comparing."
                ));
                self.page = ANSWERS;
            }
            Ok(Output::Compared(rows)) => self.findings = Findings::new(rows, &self.doc),
            Ok(Output::Preview(text)) => self.findings.preview = Some(Arc::new(text)),
            Ok(Output::Written(path)) => self
                .shell
                .notice(format!("Review saved to {}", path.display())),
            Err(e) => {
                if self.findings.rows.is_empty() {
                    self.page = ANSWERS;
                }
                self.error = Some(format!("{e:#}"));
            }
        }
    }

    fn import(&mut self, ctx: &Context, files: Vec<PathBuf>) {
        if files.is_empty() || self.job.is_some() {
            return;
        }
        let doc = self.doc.clone();
        self.error = None;
        self.job = Some(Job::start(ctx, "Reading selected answers", move || {
            Ok(Output::Imported(doc.with_files(&files)?, files.len()))
        }));
    }

    fn pick(&mut self, ctx: &Context) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("UTF-8 answers", &["txt", "md", "markdown"])
            .pick_files()
        {
            self.import(ctx, files);
        }
    }

    fn add(&mut self) {
        if self.doc.answers.len() < MAX_ANSWERS {
            self.page = ANSWERS;
            self.focus = Some(self.doc.answers.len());
            self.doc.add_empty();
            self.edited(true);
        } else {
            self.shell
                .notice("This comparison already contains eight answers.");
        }
    }

    fn go(&mut self, ctx: &Context, page: usize) {
        if self.job.is_some() {
            return;
        }
        self.page = page;
        self.findings.source = None;
        self.error = None;
        if page != ANSWERS && self.findings.rows.is_empty() {
            let doc = self.doc.clone();
            self.job = Some(Job::start(ctx, "Aligning claims locally", move || {
                alignment::compare(&doc).map(Output::Compared)
            }));
        }
    }

    fn preview(&mut self, ctx: &Context) {
        self.go(ctx, REVIEW);
        if self.job.is_some() || self.findings.preview.is_some() {
            return;
        }
        let rows = Arc::clone(&self.findings.rows);
        let doc = self.doc.clone();
        self.job = Some(Job::start(ctx, "Preparing review", move || {
            Ok(Output::Preview(review::render(&doc, &rows)))
        }));
    }

    fn save_review(&mut self, ctx: &Context) {
        let Some(text) = self.findings.preview.clone() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Plain text", &["txt"])
            .set_file_name("Council review.txt")
            .save_file()
        else {
            return;
        };
        self.error = None;
        self.job = Some(Job::start(ctx, "Writing review", move || {
            review::save_new(&path, &text)?;
            Ok(Output::Written(path))
        }));
    }

    fn shortcuts(&mut self, ctx: &Context) {
        let paths = p::dropped(ctx);
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, key));
        if !paths.is_empty() {
            self.import(ctx, paths);
        } else if pressed(Key::O) {
            self.pick(ctx);
        } else if pressed(Key::N) {
            self.add();
        } else if pressed(Key::Enter) {
            self.go(ctx, FINDINGS);
        } else if pressed(Key::S) {
            if self.page == REVIEW && self.findings.preview.is_some() {
                self.save_review(ctx);
            } else {
                self.preview(ctx);
            }
        } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.findings.source = None;
            if self.page == REVIEW {
                self.findings.preview = None;
            }
        }
    }

    fn answers(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        p::header(ui, "Answers", |ui| {
            if p::primary(ui, t, "Compare  ·  Ctrl+Enter").clicked() {
                self.go(ui.ctx(), FINDINGS);
            }
            if ui.button("Import files…").clicked() {
                self.pick(ui.ctx());
            }
            if ui
                .add_enabled(
                    self.doc.answers.len() < MAX_ANSWERS,
                    egui::Button::new("Add answer"),
                )
                .clicked()
            {
                self.add();
            }
        });
        if self.job.is_some() {
            return;
        }
        ui.horizontal(|ui| {
            let topic = TextEdit::singleline(&mut self.doc.topic)
                .id_salt(("topic", self.editor_generation))
                .char_limit(MAX_TOPIC)
                .hint_text("Question or review title (optional)")
                .desired_width((ui.available_width() - 130.).max(90.));
            if ui.add(topic).changed() {
                self.edited(false);
            }
            if ui.button("Start over…").clicked() {
                self.confirmation = Some(Confirmation::Reset);
            }
        });
        let status = if self.save_error.is_some() {
            "Unsaved"
        } else if self.revision != self.saved {
            "Saving…"
        } else if self.revision > 0 || self.doc != Workspace::default() {
            "Draft saved locally"
        } else {
            "Local draft"
        };
        ui.label(p::small(t, format!("{status}  ·  Paste 2–8 labeled answers or drop UTF-8 .txt / .md files. No model connection.")));
        let count = self.doc.answers.len();
        let columns = if ui.available_width() >= 630. && count > 1 {
            2
        } else {
            1
        };
        let height = (ui.available_height() - 134.).clamp(150., 350.);
        let mut changed = false;
        ScrollArea::vertical().id_salt("editors").show(ui, |ui| {
            for start in (0..count).step_by(columns) {
                ui.columns(columns, |cells| {
                    for (j, ui) in cells.iter_mut().enumerate() {
                        let index = start + j;
                        let Some(answer) = self.doc.answers.get_mut(index) else {
                            break;
                        };
                        let accent = t.series[(index + 1) % t.series.len()];
                        let focus = self.focus == Some(index);
                        let card =
                            p::card(t)
                                .stroke(egui::Stroke::new(1_f32, accent))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.push_id((self.editor_generation, index), |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(letter(index).to_string())
                                                    .color(accent)
                                                    .font(p::bold(19.)),
                                            );
                                            changed |= ui
                                                .add(
                                                    TextEdit::singleline(&mut answer.label)
                                                        .hint_text("Model or source")
                                                        .char_limit(MAX_LABEL)
                                                        .desired_width(
                                                            (ui.available_width() - 64.).max(60.),
                                                        ),
                                                )
                                                .changed();
                                            if count > 1
                                                && p::glyph_button(ui, "\u{e74d}", "Remove answer…")
                                                    .clicked()
                                            {
                                                self.confirmation =
                                                    Some(Confirmation::Remove(index));
                                            }
                                        });
                                        ScrollArea::vertical()
                                            .id_salt("answer")
                                            .max_height(height)
                                            .auto_shrink([false, false])
                                            .show(ui, |ui| {
                                                let editor = ui.add(
                                                TextEdit::multiline(&mut answer.text)
                                                    .char_limit(MAX_CHARS)
                                                    .desired_width(f32::INFINITY)
                                                    .desired_rows((height / 18.) as usize)
                                                    .hint_text(
                                                        "Paste one model’s original answer here…",
                                                    ),
                                            );
                                                changed |= editor.changed();
                                                if focus {
                                                    editor.request_focus();
                                                }
                                            });
                                        let n = answer.text.chars().count();
                                        if n == MAX_CHARS {
                                            ui.colored_label(
                                                t.warning,
                                                "Limit reached. Check for a cut-off paste.",
                                            );
                                        } else {
                                            ui.label(p::small(
                                                t,
                                                format!("{n} / {MAX_CHARS} characters"),
                                            ));
                                        }
                                    });
                                });
                        if focus {
                            card.response.scroll_to_me(Some(Align::Center));
                            self.focus = None;
                        }
                    }
                });
            }
        });
        if changed {
            self.edited(true);
        }
    }

    fn findings(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        if let Some(answer) = self.findings.source {
            self.original(ui, answer);
            return;
        }
        p::header(ui, "Claim map", |ui| {
            if p::primary(ui, t, "Review & export").clicked() {
                self.go(ui.ctx(), REVIEW);
            }
            if ui.button("Edit answers").clicked() {
                self.go(ui.ctx(), ANSWERS);
            }
        });
        let state = &mut self.findings;
        let previous = (state.filter, state.query.clone());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 7.;
            for (filter, count) in Filter::LIST.into_iter().zip(state.counts) {
                ui.selectable_value(
                    &mut state.filter,
                    filter,
                    format!("{}  {count}", filter.label()),
                );
            }
        });
        let count = format!("{} rows", state.visible.len());
        p::filter_bar(
            ui,
            t,
            &mut state.query,
            "Search excerpts or labels  ·  Ctrl+F",
            &count,
        );
        if previous != (state.filter, state.query.clone()) {
            state.filter(&self.doc);
        }
        if state.visible.is_empty() {
            p::empty(
                ui,
                t,
                "\u{e721}",
                "No matching claims",
                "Clear the search or choose another filter.",
            );
            return;
        }
        let n = self.doc.answers.len();
        let headings: Vec<_> = (0..n).map(|i| letter(i).to_string()).collect();
        matrix_row(ui, t, "First excerpt", "Finding", &headings, true, false).on_hover_text(
            "Letters identify answers. Cells show claim numbers; a dash means no match.",
        );
        let height = (ui.available_height() * 0.44).max(90.);
        ScrollArea::vertical()
            .id_salt("map")
            .max_height(height)
            .auto_shrink([false, false])
            .show_rows(ui, p::ROW, state.visible.len(), |ui, range| {
                for i in range {
                    let index = state.visible[i];
                    let row = &state.rows[index];
                    let cells: Vec<_> = (0..n)
                        .map(|i| {
                            row.get(i)
                                .map_or_else(|| "—".into(), |c| c.ordinal.to_string())
                        })
                        .collect();
                    let text = row.claims[0].excerpt(&self.doc);
                    if matrix_row(
                        ui,
                        t,
                        text,
                        row.label(),
                        &cells,
                        false,
                        state.selected == index,
                    )
                    .on_hover_text(text)
                    .clicked()
                    {
                        state.selected = index;
                    }
                }
            });
        let row = &state.rows[state.selected];
        ScrollArea::vertical()
            .id_salt(("evidence", state.selected))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let color = if row.values != Values::Same || row.polarity {
                        t.warning
                    } else {
                        t.accent
                    };
                    ui.label(
                        p::section(format!("{}  ·  {}", state.selected + 1, row.label()))
                            .color(color),
                    );
                    ui.label(p::small(
                        t,
                        format!(
                            "{} of {n} answers  ·  Check the originals, not a verdict.",
                            row.claims.len()
                        ),
                    ));
                });
                if row.claims.len() > 1 && !row.anchors.is_empty() {
                    ui.label(p::small(t, format!("Common stems: {}", row.anchors)));
                }
                for (index, a) in self.doc.answers.iter().enumerate() {
                    let title = format!("{}   {}", letter(index), a.label.trim());
                    p::panel(ui, t, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(title)
                                    .font(p::bold(16.))
                                    .color(t.series[(index + 1) % t.series.len()]),
                            );
                            if let Some(c) = row.get(index) {
                                ui.label(p::small(
                                    t,
                                    format!("Line {}  ·  Claim {}", c.line, c.ordinal),
                                ));
                            }
                            if ui.small_button("Read original").clicked() {
                                state.source = Some(index);
                                state.scroll_source = true;
                            }
                        });
                        if let Some(c) = row.get(index) {
                            ui.add(Label::new(c.excerpt(&self.doc)).wrap().selectable(true));
                            ui.label(p::small(t, c.cues()));
                        } else {
                            ui.label(p::small(t, "No matching claim. This is not a denial."));
                        }
                    });
                }
                ui.label(p::small(t, review::METHOD));
            });
    }

    fn original(&mut self, ui: &mut Ui, answer: usize) {
        let t = self.shell.t;
        let a = &self.doc.answers[answer];
        p::header(ui, "Original answer", |ui| {
            if ui.button("Back to claims  ·  Esc").clicked() {
                self.findings.source = None;
            }
            if ui.button("Copy answer").clicked() {
                ui.ctx().copy_text(a.text.clone());
                self.shell.notice("Original answer copied.");
            }
        });
        let target = self.findings.rows[self.findings.selected].get(answer);
        ui.label(p::section(format!(
            "{}   {}",
            letter(answer),
            a.label.trim()
        )));
        ui.label(p::small(
            t,
            target.map_or_else(
                || "No matched line".into(),
                |claim| format!("Matched excerpt on line {}", claim.line),
            ),
        ));
        let jump = std::mem::take(&mut self.findings.scroll_source);
        ScrollArea::vertical()
            .id_salt(("original", answer))
            .show(ui, |ui| {
                for (index, line) in a.text.lines().enumerate() {
                    let number = index + 1;
                    let highlighted = target.filter(|claim| claim.line == number);
                    let response = ui.horizontal_top(|ui| {
                        ui.label(p::small(t, number.to_string()));
                        let label = if let Some(claim) = highlighted {
                            let (before, excerpt, after) = claim.line_parts(&self.doc);
                            let mut job = egui::text::LayoutJob::default();
                            let normal = egui::TextFormat::simple(
                                egui::TextStyle::Body.resolve(ui.style()),
                                t.ink,
                            );
                            job.append(before, 0., normal.clone());
                            job.append(
                                excerpt,
                                0.,
                                egui::TextFormat {
                                    font_id: p::bold(p::BODY),
                                    color: t.accent,
                                    background: t.hover,
                                    ..Default::default()
                                },
                            );
                            job.append(after, 0., normal);
                            Label::new(job)
                        } else {
                            Label::new(line)
                        };
                        ui.add(label.wrap().selectable(true));
                    });
                    if highlighted.is_some() && jump {
                        response.response.scroll_to_me(Some(Align::Center));
                    }
                }
            });
    }

    fn review(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        if let Some(text) = self.findings.preview.clone() {
            p::header(ui, "Export preview", |ui| {
                if p::primary(ui, t, "Save text…").clicked() {
                    self.save_review(ui.ctx());
                }
                if ui.button("Copy review").clicked() {
                    ui.ctx().copy_text((*text).clone());
                    self.shell.notice("Full review copied to the clipboard.");
                }
                if ui.button("Edit notes").clicked() {
                    self.findings.preview = None;
                }
            });
            ui.label(p::small(
                t,
                "UTF-8 text  ·  Includes original excerpts. Choose a new filename to save.",
            ));
            let lines: Vec<_> = text.lines().collect();
            ui.spacing_mut().item_spacing.y = 3.;
            let height = ui.text_style_height(&egui::TextStyle::Monospace);
            ScrollArea::both().id_salt("preview").show_rows(
                ui,
                height,
                lines.len(),
                |ui, range| {
                    for &line in &lines[range] {
                        ui.add(Label::new(RichText::new(line).monospace()).extend());
                    }
                },
            );
            return;
        }
        p::header(ui, "Review", |ui| {
            if p::primary(ui, t, "Preview export").clicked() {
                self.preview(ui.ctx());
            }
            if ui.button("Claim map").clicked() {
                self.go(ui.ctx(), FINDINGS);
            }
        });
        ScrollArea::vertical().id_salt("notes").show(ui, |ui| {
            p::panel(ui, t, |ui| {
                ui.label(p::section(if self.doc.topic.trim().is_empty() { "Comparison" } else { self.doc.topic.trim() }));
                ui.horizontal_wrapped(|ui| {
                    for (filter, count) in Filter::LIST.into_iter().zip(self.findings.counts) {
                        p::badge(ui, t, &format!("{}  {count}", filter.label()));
                    }
                });
                ui.label(p::small(t, "Filters can overlap. The export includes every row, including rows hidden by a filter."));
            });
            p::panel(ui, t, |ui| {
                ui.label(p::section("Reviewer notes"));
                let notes = ui.add(TextEdit::multiline(&mut self.doc.notes)
                    .char_limit(MAX_NOTES)
                    .id_salt(("notes", self.editor_generation))
                    .desired_rows(6)
                    .desired_width(f32::INFINITY)
                    .hint_text("Which details need a source? What did you verify?"));
                if notes.changed() {
                    self.edited(false);
                }
                ui.label(p::small(t, "Your notes stay with this draft when you edit answers. Recheck them after changes."));
            });
            ui.label(p::small(t, review::METHOD));
        });
    }

    fn confirm(&mut self, ctx: &Context) {
        let Some(action) = self.confirmation else {
            return;
        };
        let (heading, message, label) = match action {
            Confirmation::Remove(index) => ("Remove answer?", format!("Remove “{}” from the local draft? Imported files are unaffected.", self.doc.answers[index].label), "Remove"),
            Confirmation::Reset => ("Start a new review?", "This clears all answers, title and notes in the local draft. Export first if you need a copy.".into(), "Clear draft"),
            Confirmation::Close => ("Draft not saved", "Saving failed. Closing now discards unsaved edits. Cancel to retry.".into(), "Close without saving"),
        };
        let mut accepted = false;
        let close = p::dialog(ctx, self.shell.t, heading, |ui| {
            ui.label(message);
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel").clicked();
                accepted = ui
                    .button(RichText::new(label).color(self.shell.t.danger))
                    .clicked();
                accepted || cancel
            })
            .inner
        });
        if close {
            self.confirmation = None;
        }
        if accepted {
            match action {
                Confirmation::Remove(index) => {
                    self.doc.answers.remove(index);
                }
                Confirmation::Reset => self.doc = Workspace::default(),
                Confirmation::Close => {
                    self.discard = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
            self.editor_generation += 1;
            self.edited(true);
            self.page = ANSWERS;
        }
    }
}

fn matrix_row(
    ui: &mut Ui,
    t: Palette,
    excerpt: &str,
    kind: &str,
    cells: &[String],
    header: bool,
    selected: bool,
) -> egui::Response {
    let w = ui.available_width().max(1.);
    let col = (44. / w).min(0.5 / cells.len() as f32);
    let status = (166. / w).min(0.26);
    let mut data = vec![
        (excerpt, 1. - col * cells.len() as f32 - status, Align::Min),
        (kind, status, Align::Min),
    ];
    data.extend(cells.iter().map(|s| (s.as_str(), col, Align::Center)));
    p::row(ui, t, &data, header, selected)
}

impl eframe::App for Council {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.complete();
        let mut page = self.page;
        self.shell.nav(ctx, &mut page, &[
            ("\u{e8a5}", "Answers"),
            ("\u{e80a}", "Claim map"),
            ("\u{e8a1}", "Review"),
        ], "Ctrl+O   Import\nCtrl+N   Add answer\nCtrl+Enter   Compare\nCtrl+S   Export\nCtrl+B   Sidebar");
        if self.ready && self.job.is_none() && self.confirmation.is_none() && !self.closing {
            if page != self.page {
                self.go(ctx, page);
            } else {
                self.shortcuts(ctx);
            }
        }
        let t = self.shell.t;
        p::body(t).show(ctx, |ui| {
            if let Some(job) = &self.job {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(job.title);
                });
            } else if !self.ready {
                p::empty(
                    ui,
                    t,
                    "\u{e7ba}",
                    "Draft not opened",
                    &format!(
                        "{}\nYour file has not been replaced. Check {} and reopen Council.",
                        self.error.as_deref().unwrap_or("Load failed"),
                        self.shell.dir.join("workspace.json").display()
                    ),
                );
            } else if self.closing {
                ui.label("Saving your draft…");
            } else {
                if let Some(message) = self.save_error.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(t.danger, message);
                        if ui.button("Retry save").clicked() {
                            self.save_error = None;
                        }
                    });
                }
                if let Some(message) = self.error.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(t.warning, message);
                        if ui.small_button("Dismiss").clicked() {
                            self.error = None;
                        }
                    });
                }
                match self.page {
                    FINDINGS => self.findings(ui),
                    REVIEW => self.review(ui),
                    _ => self.answers(ui),
                }
            }
        });
        self.autosave(ctx);
        self.confirm(ctx);
        self.shell.finish(ctx);
    }
}
