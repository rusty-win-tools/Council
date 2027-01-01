using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage.Pickers;
using Windows.System;

namespace RustyPreview;

internal sealed class CouncilDraft
{
    public int Version { get; set; }
    public string Topic { get; set; } = "";
    public string Notes { get; set; } = "";
    public List<CouncilAnswer> Answers { get; set; } = [];
}

internal sealed class CouncilAnswer
{
    public string Label { get; set; } = "";
    public string Text { get; set; } = "";
}

public sealed partial class MainWindow
{
    private static readonly JsonSerializerOptions DraftJson = new() { PropertyNamingPolicy = JsonNamingPolicy.CamelCase };
    private readonly DispatcherTimer autosave = new() { Interval = TimeSpan.FromMilliseconds(500) };
    private readonly SemaphoreSlim operations = new(1, 1);
    private readonly Border answers = new();
    private readonly ContentControl answerEditor = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch };
    private readonly TextBlock saveState = Note("Opening your draft…");
    private readonly TextBlock reviewSaveState = Note("");
    private readonly ProgressBar working = new() { IsIndeterminate = true };
    private readonly TextBox topic = new() { Header = "Question or title (optional)" };
    private readonly Button history = new() { Visibility = Visibility.Collapsed };
    private readonly Button addAnswer = new() { Content = "Add answer" };
    private readonly List<TextBox> answerFields = [];
    private CouncilDraft draft = new();
    private JsonElement comparison, previousDraft;
    private Task? loading;
    private long revision, persisted;
    private bool filling, editing, exporting, redo, saveFailed;
    private string actionName = "";

    private void BuildPages()
    {
        ReceivePathsAsync = ImportPathsAsync;
        CanClosePreviewAsync = async () =>
        {
            if (editing || exporting || loading is { IsCompleted: false } || operations.CurrentCount == 0)
            {
                Notify("Wait for the current operation to finish before closing.");
                return false;
            }
            autosave.Stop();
            if (saveFailed && revision != persisted)
                return await ConfirmAsync("Draft not saved", "Saving failed. Closing now discards unsaved edits. Cancel to retry or copy your work.", "Close without saving");
            await SaveDraftAsync();
            return revision == persisted;
        };
        history.Click += async (_, _) => await GuardAsync(() => EditAsync("history"));
        addAnswer.Click += async (_, _) => await GuardAsync(() => EditAsync("add"));
        autosave.Tick += async (_, _) =>
        {
            autosave.Stop();
            await GuardAsync(SaveDraftAsync);
        };
        LimitText(topic, 240, "title");
        LimitText(notes, 8000, "reviewer notes");
        topic.TextChanged += (_, _) =>
        {
            if (filling || draft.Topic == topic.Text) return;
            draft.Topic = topic.Text;
            Edited(false);
        };
        var guidance = Note("Paste or drop 2–8 answers. UTF-8 .txt and Markdown are read as text. Original files stay unchanged.");
        var draftTools = Stack(RustyUi.Toolbar(ActionButton("Save draft", SaveDraftAsync), history,
            ActionButton("Start over", ResetAsync)), saveState);
        draftTools.VerticalAlignment = VerticalAlignment.Center;
        var context = Card(RustyUi.Pair(Stack(topic, guidance), draftTools, 680, 1.48));
        var panel = Stack(working, context, answers);
        AutomationProperties.SetName(working, "Processing answers");
        void FitEditors()
        {
            double height = Math.Clamp(answerEditor.ActualHeight - context.ActualHeight - 136, 165,
                answerFields.Count > 2 || answers.ActualWidth < 620 ? 276 : 720);
            foreach (var field in answerFields) field.Height = height;
        }
        answerEditor.SizeChanged += (_, _) => FitEditors();
        answers.SizeChanged += (_, _) => FitEditors();
        context.SizeChanged += (_, _) => FitEditors();
        PageSurface.AllowDrop = true;
        PageSurface.DragOver += (_, args) =>
        {
            if (!editing && !hostDialog && !exporting && args.DataView.Contains(StandardDataFormats.StorageItems))
                args.AcceptedOperation = DataPackageOperation.Copy;
        };
        PageSurface.Drop += async (_, args) =>
        {
            if (!args.DataView.Contains(StandardDataFormats.StorageItems)) return;
            args.Handled = true;
            await GuardAsync(async () =>
            {
                var deferral = args.GetDeferral();
                string[] paths;
                try { paths = (await args.DataView.GetStorageItemsAsync()).Select(item => item.Path).ToArray(); }
                finally { deferral.Complete(); }
                await ImportPathsAsync(paths);
            });
        };
        answerEditor.Content = Scroll(panel);
        answerEditor.VerticalContentAlignment = VerticalAlignment.Stretch;
        answerEditor.IsEnabled = notes.IsEnabled = false;
        AddPage("Answers", "\uE8A5", answerEditor, LoadAsync, RustyUi.Toolbar(
            addAnswer, ActionButton("Import files…", PickAnswersAsync), ActionButton("Compare", CompareAsync, true)));
        AddPage("Claim map", "\uE8A1", ClaimMap(), ShowMapAsync,
            RustyUi.Toolbar(ActionButton("Edit answers", () => { GoTo(0); return Task.CompletedTask; }),
                ActionButton("Review", () => { GoTo(2); return Task.CompletedTask; }, true)));
        AddPage("Review", "\uE8BD", ReviewPage(), ShowReviewAsync, reviewActions);
        AddAccelerator(VirtualKey.O, VirtualKeyModifiers.Control, async () => await GuardAsync(PickAnswersAsync));
        AddAccelerator(VirtualKey.N, VirtualKeyModifiers.Control, async () => await GuardAsync(() => EditAsync("add")));
        AddAccelerator(VirtualKey.Enter, VirtualKeyModifiers.Control, async () => await GuardAsync(CompareAsync));
        AddAccelerator(VirtualKey.F, VirtualKeyModifiers.Control, () => { GoTo(1); search.Focus(FocusState.Keyboard); });
        AddAccelerator(VirtualKey.S, VirtualKeyModifiers.Control, async () =>
            await GuardAsync(hostIndex == 2 && previewText != null ? SaveReviewAsync : PreviewAsync));
        AddAccelerator(VirtualKey.Escape, VirtualKeyModifiers.None, () =>
        {
            if (hostIndex == 2) HidePreview();
        });
    }

    private static StackPanel Stack(params UIElement[] items)
    {
        var panel = new StackPanel { Spacing = 10 };
        foreach (var item in items) panel.Children.Add(item);
        return panel;
    }

    private static ScrollViewer Scroll(UIElement child) => new()
    {
        Content = child, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        HorizontalScrollMode = ScrollMode.Disabled, Padding = new(0, 0, 10, 8)
    };

    private static TextBlock Note(string text)
    {
        var note = Caption(text);
        note.TextTrimming = TextTrimming.None;
        note.TextWrapping = TextWrapping.Wrap;
        return note;
    }

    private static TextBlock Body(string text) => new()
    {
        Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true
    };

    private void LimitText(TextBox field, int maximum, string label)
    {
        field.BeforeTextChanging += (_, args) =>
        {
            if (args.NewText.Length <= maximum || args.NewText.ReplaceLineEndings("\n").EnumerateRunes().Count() <= maximum) return;
            args.Cancel = true;
            Notify($"Edit not applied. Use at most {maximum:N0} characters for {label}.", InfoBarSeverity.Warning);
        };
    }

    private static TextBlock WrappedLabel(string text)
    {
        var label = Label(text);
        label.TextTrimming = TextTrimming.None;
        label.TextWrapping = TextWrapping.Wrap;
        return label;
    }

    private JsonElement Snapshot() => JsonSerializer.SerializeToElement(draft, DraftJson);

    private async Task LoadAsync()
    {
        loading ??= OpenAsync();
        try { await loading; }
        catch
        {
            loading = null;
            DescribeSave("Draft unavailable. Reopen Answers to retry.");
            throw;
        }
    }

    private async Task OpenAsync()
    {
        try
        {
            Populate(await CallAsync(new { op = "open" }));
            answerEditor.IsEnabled = notes.IsEnabled = true;
        }
        finally { working.Visibility = Visibility.Collapsed; }
    }

    private void Populate(JsonElement document)
    {
        filling = true;
        try
        {
            draft = document.Deserialize<CouncilDraft>(DraftJson) ?? throw new InvalidDataException("Unreadable draft.");
            answerFields.Clear();
            addAnswer.IsEnabled = draft.Answers.Count < 8;
            topic.Text = draft.Topic;
            notes.Text = draft.Notes;
            answers.Child = RustyUi.Tiles(Enumerable.Range(0, draft.Answers.Count).Select(AnswerCard), 304,
                draft.Answers.Count > 4 ? 3 : 2);
            revision++;
            persisted = revision;
            saveFailed = false;
            comparison = default;
            HidePreview();
            DescribeSave("Autosaved locally as plain text JSON. Avoid secrets.");
        }
        finally { filling = false; }
    }

    private Border AnswerCard(int index)
    {
        var answer = draft.Answers[index];
        char letter = (char)('A' + index);
        var label = new TextBox { Text = answer.Label, PlaceholderText = "Unique answer label" };
        LimitText(label, 48, $"answer {letter}’s label");
        var text = new TextBox
        {
            AcceptsReturn = true, Text = answer.Text, TextWrapping = TextWrapping.Wrap, MinHeight = 165, Height = 200,
            PlaceholderText = $"Paste answer {letter} here…"
        };
        answerFields.Add(text);
        AutomationProperties.SetName(label, $"Answer {letter} label");
        AutomationProperties.SetName(text, $"Answer {letter} text");
        var count = RustyUi.Cell(CharacterCount(answer.Text), true, true);
        LimitText(text, 32000, $"answer {letter}");
        label.TextChanged += (_, _) =>
        {
            if (filling || label.Text == answer.Label) return;
            answer.Label = label.Text;
            Edited();
        };
        text.TextChanged += (_, _) =>
        {
            string normalized = text.Text.ReplaceLineEndings("\n");
            if (filling || normalized == answer.Text.ReplaceLineEndings("\n")) return;
            answer.Text = normalized;
            count.Text = CharacterCount(answer.Text);
            Edited();
        };
        var remove = IconButton("\uE74D", $"Remove answer {letter}");
        remove.IsEnabled = draft.Answers.Count > 1;
        remove.Click += async (_, _) => await GuardAsync(async () =>
        {
            if (await ConfirmAsync("Remove answer?", $"Remove “{answer.Label}” from this draft? Input files are unaffected.", "Remove"))
                await EditAsync("remove", index);
        });
        return Card(Stack(Row(RustyUi.Badge(letter.ToString()), label, remove), text, count));
    }

    private static string CharacterCount(string text)
    {
        int count = text.ReplaceLineEndings("\n").EnumerateRunes().Count();
        return count >= 32000 ? "Limit reached · check the ending" : $"{count:N0} / 32,000";
    }

    private void DescribeSave(string text) => saveState.Text = reviewSaveState.Text = text;

    private void Edited(bool inputs = true)
    {
        if (inputs) comparison = default;
        previousDraft = default;
        history.Visibility = Visibility.Collapsed;
        saveFailed = false;
        HidePreview();
        revision++;
        DescribeSave("Unsaved edits…");
        autosave.Stop();
        autosave.Start();
    }

    private async Task SaveDraftAsync()
    {
        await operations.WaitAsync();
        try
        {
            if (revision == persisted) return;
            long saved = revision;
            await CallAsync(new { op = "save", draft = Snapshot() });
            MarkSaved(saved);
        }
        catch
        {
            saveFailed = true;
            DescribeSave("Not saved. Copy your changes or retry.");
            throw;
        }
        finally { operations.Release(); }
    }

    private void MarkSaved(long saved)
    {
        persisted = saved;
        saveFailed = false;
        if (revision == persisted) DescribeSave("Saved on this device  ·  Unencrypted JSON");
    }

    private async Task EditAsync(string op, int index = 0, string[]? paths = null)
    {
        await LoadAsync();
        if (hostDialog || hostClosing || editing || exporting) throw new InvalidOperationException("Finish the current action first.");
        editing = true;
        answerEditor.IsEnabled = notes.IsEnabled = false;
        await operations.WaitAsync();
        try
        {
            working.Visibility = Visibility.Visible;
            var before = Snapshot();
            JsonElement next;
            if (op == "history")
            {
                if (previousDraft.ValueKind != JsonValueKind.Object) return;
                next = previousDraft;
                await CallAsync(new { op = "save", draft = next });
                redo = !redo;
            }
            else
            {
                if (paths != null)
                {
                    var candidate = await CallAsync(new { op = "reviewImport", paths, draft = before });
                    if (!await ConfirmImportAsync(candidate.GetProperty("additions")))
                    {
                        await CallAsync(new { op = "dismissImport" });
                        return;
                    }
                    next = await CallAsync(new { op = "applyImport", review = candidate.GetProperty("review"), draft = before });
                }
                else next = await CallAsync(new { op, index, draft = before });
                actionName = op switch { "add" => "add", "remove" => "removal", "reset" => "reset", _ => "import" };
                redo = false;
            }
            Populate(next);
            previousDraft = before;
            history.Content = $"{(redo ? "Redo" : "Undo")} {actionName}";
            history.Visibility = Visibility.Visible;
            GoTo(0);
            if (op == "add")
            {
                var added = answerFields[^1];
                DispatcherQueue.TryEnqueue(() =>
                {
                    if (hostIndex != 0) return;
                    added.Focus(FocusState.Programmatic);
                    added.StartBringIntoView();
                });
            }
            if (paths != null) Notify($"Imported {paths.Length} answers. Check their labels before comparing.");
        }
        finally
        {
            working.Visibility = Visibility.Collapsed;
            operations.Release();
            editing = false;
            answerEditor.IsEnabled = notes.IsEnabled = true;
        }
    }

    private async Task ResetAsync()
    {
        if (await ConfirmAsync("Start a new review?", "Clear the question, answers and reviewer notes? Input files and exports stay unchanged.",
            "Clear draft")) await EditAsync("reset");
    }

    private async Task PickAnswersAsync()
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, Hwnd);
        foreach (string extension in new[] { ".txt", ".md", ".markdown" }) picker.FileTypeFilter.Add(extension);
        var files = await picker.PickMultipleFilesAsync();
        if (files.Count > 0) await ImportPathsAsync(files.Select(f => f.Path).ToArray());
    }

    private Task ImportPathsAsync(string[] paths) => EditAsync("import", paths: paths);

    private async Task<bool> ConfirmImportAsync(JsonElement additions)
    {
        if (hostClosing || hostDialog) return false;
        var list = Stack(Note("Expand a file to review the exact text to import. Your other answers and the original files stay unchanged. Import autosaves the text in an unencrypted local draft."));
        foreach (var item in additions.EnumerateArray())
        {
            string label = $"{item.GetProperty("slot")}  ·  {item.GetProperty("label")}";
            var entry = new Expander
            {
                Header = Stack(WrappedLabel(label), Note($"{item.GetProperty("length").GetInt32():N0} characters")),
                Content = Stack(Note(item.GetProperty("source").ToString()), Body(item.GetProperty("text").ToString())),
                HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch
            };
            AutomationProperties.SetName(entry, $"Review answer {label}");
            list.Children.Add(entry);
        }
        var content = Scroll(list);
        content.MaxHeight = Math.Max(160, Root.ActualHeight - 300);
        var dialog = new ContentDialog
        {
            XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme, Title = "Add these answers?", Content = content,
            PrimaryButtonText = "Import", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Close
        };
        hostDialog = true;
        try { return await dialog.ShowAsync() == ContentDialogResult.Primary; }
        finally { hostDialog = false; }
    }

    private async Task CompareAsync()
    {
        await EnsureMapAsync();
        GoTo(1);
    }

    private async Task EnsureMapAsync()
    {
        await LoadAsync();
        await operations.WaitAsync();
        try
        {
            if (comparison.ValueKind == JsonValueKind.Object) return;
            long saved = revision;
            working.Visibility = Visibility.Visible;
            var result = await CallAsync(new { op = "compare", draft = Snapshot() });
            if (revision != saved) throw new InvalidOperationException("Answers changed during comparison. Compare again.");
            MarkSaved(saved);
            comparison = result;
            SetFilters();
        }
        finally
        {
            working.Visibility = Visibility.Collapsed;
            operations.Release();
        }
    }

    partial void OnPreviewClosed()
    {
        autosave.Stop();
        searchDelay.Stop();
    }
}
