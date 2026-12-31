using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private readonly TextBox notes = new()
    {
        Header = "Reviewer notes", AcceptsReturn = true, TextWrapping = TextWrapping.Wrap,
        MinHeight = 165, MaxHeight = 360, PlaceholderText = "Which claims need a source? What did you verify?"
    };
    private readonly Grid reviewEditor = new();
    private readonly Grid previewPanel = new() { RowSpacing = 12, Visibility = Visibility.Collapsed };
    private readonly TextBlock reviewTitle = Heading("Comparison");
    private readonly TextBlock counts = Note("");
    private readonly TextBlock method = Note("");
    private readonly ListView report = new() { SelectionMode = ListViewSelectionMode.None };
    private string? previewText;

    private FrameworkElement ReviewPage()
    {
        notes.TextChanged += (_, _) =>
        {
            string value = notes.Text.ReplaceLineEndings("\n");
            if (filling || value == draft.Notes.ReplaceLineEndings("\n")) return;
            draft.Notes = value;
            Edited(false);
        };
        reviewEditor.Children.Add(Scroll(Stack(
            Card(Stack(reviewTitle, counts, Note("Categories can overlap. The export includes every row, even when a filter hides some of them."))),
            Card(Stack(notes, Note("Notes stay with the draft when answers change. Check them again after edits."),
                Row(ActionButton("Save draft", SaveDraftAsync), reviewSaveState, ActionButton("Claim map", CompareAsync)))),
            Card(Stack(Label("How to read the map"), method)))));
        previewPanel.RowDefinitions.Add(new() { Height = GridLength.Auto });
        previewPanel.RowDefinitions.Add(new());
        previewPanel.Children.Add(Stack(Bar(ActionButton("Save text…", SaveReviewAsync, true),
            ActionButton("Copy review", () =>
            {
                if (previewText != null) CopyText(previewText);
                return Task.CompletedTask;
            }),
            ActionButton("Edit notes", () => { HidePreview(); return Task.CompletedTask; })),
            Note("Full review  ·  Contains original excerpts and notes. Select a folder and a new .txt filename.")));
        report.FontFamily = new FontFamily("Consolas");
        AutomationProperties.SetName(report, "Complete review in export order");
        ScrollViewer.SetHorizontalScrollMode(report, ScrollMode.Enabled);
        ScrollViewer.SetHorizontalScrollBarVisibility(report, ScrollBarVisibility.Auto);
        report.ContainerContentChanging += (_, args) =>
        {
            if (args.InRecycleQueue || args.Item is not string line) return;
            args.ItemContainer.MinHeight = 0;
            args.ItemContainer.Padding = new(2, 1, 2, 2);
            args.ItemContainer.Content = new TextBlock
            {
                FontFamily = report.FontFamily, IsTextSelectionEnabled = true,
                TextWrapping = TextWrapping.NoWrap, Text = line.Length == 0 ? " " : line
            };
            args.Handled = true;
        };
        var scroll = Card(report);
        Grid.SetRow(scroll, 1);
        previewPanel.Children.Add(scroll);
        var page = new Grid();
        page.Children.Add(reviewEditor);
        page.Children.Add(previewPanel);
        return page;
    }

    private async Task ShowReviewAsync()
    {
        await LoadAsync();
        reviewTitle.Text = string.IsNullOrWhiteSpace(draft.Topic) ? "Comparison" : draft.Topic;
        counts.Text = "Compare at least two complete answers to see a summary.";
        method.Text = "Council compares wording locally. It does not verify facts or rate answers.";
        await EnsureMapAsync();
        counts.Text = string.Join("   ·   ", comparison.GetProperty("filters").EnumerateArray()
            .Select(f => $"{f.GetProperty("name")}: {f.GetProperty("count")}"));
        method.Text = comparison.GetProperty("method").ToString();
    }

    private void HidePreview()
    {
        previewText = null;
        report.ItemsSource = null;
        previewPanel.Visibility = Visibility.Collapsed;
        reviewEditor.Visibility = Visibility.Visible;
    }

    private async Task PreviewAsync()
    {
        await EnsureMapAsync();
        if (hostIndex != 2) GoTo(2);
        await operations.WaitAsync();
        try
        {
            long saved = revision;
            var result = await CallAsync(new { op = "preview", draft = Snapshot() });
            if (revision != saved) throw new InvalidOperationException("The draft changed. Preview the review again.");
            MarkSaved(saved);
            previewText = result.ToString();
            report.ItemsSource = previewText.Split('\n');
            reviewEditor.Visibility = Visibility.Collapsed;
            previewPanel.Visibility = Visibility.Visible;
        }
        finally { operations.Release(); }
    }

    private void CopyText(string text)
    {
        var data = new DataPackage();
        data.SetText(text);
        Clipboard.SetContent(data);
        Notify("Copied to the clipboard.");
    }

    private async Task SaveReviewAsync()
    {
        if (previewText == null || exporting || hostDialog) return;
        long snapshot = revision;
        exporting = true;
        try
        {
            if (await OpenFolderAsync() is not string folder || hostDialog || hostClosing) return;
            var file = new TextBox { Header = "New filename", Text = "Council review.txt", MaxLength = 200 };
            var dialog = new ContentDialog
            {
                XamlRoot = Root.XamlRoot, Title = "Save full review", Content = Stack(Note(folder), file,
                    Note("UTF-8 text, including excerpts and notes. Existing files are never replaced.")),
                PrimaryButtonText = "Save", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Close
            };
            hostDialog = true;
            try { if (await dialog.ShowAsync() != ContentDialogResult.Primary) return; }
            finally { hostDialog = false; }
            string name = file.Text.Trim();
            if (name.Length == 0 || name.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                throw new InvalidDataException("Choose a valid filename without folders.");
            if (!name.EndsWith(".txt", StringComparison.OrdinalIgnoreCase)) name += ".txt";
            if (snapshot != revision || previewText == null) throw new InvalidOperationException("Preview the latest review first.");
            await CallAsync(new { op = "export", path = Path.Combine(folder, name) });
            Notify($"Saved {name}.", InfoBarSeverity.Success);
        }
        finally { exporting = false; }
    }
}
