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
        MinHeight = 165, PlaceholderText = "Which claims need a source? What did you verify?"
    };
    private readonly ContentControl reviewActions = new();
    private Button? previewButton;
    private Panel? exportTools;
    private readonly Grid reviewEditor = new();
    private readonly Grid previewPanel = new() { RowSpacing = 12, Visibility = Visibility.Collapsed };
    private readonly TextBlock reviewTitle = Heading("Comparison");
    private readonly StackPanel counts = new() { Spacing = 2 };
    private readonly TextBlock method = Note("");
    private readonly ListView report = new() { SelectionMode = ListViewSelectionMode.None };
    private string? previewText;

    private FrameworkElement ReviewPage()
    {
        var length = RustyUi.Cell("0 / 8,000", true, true);
        notes.TextChanged += (_, _) =>
        {
            string value = notes.Text.ReplaceLineEndings("\n");
            length.Text = $"{value.EnumerateRunes().Count():N0} / 8,000";
            if (filling || value == draft.Notes.ReplaceLineEndings("\n")) return;
            draft.Notes = value;
            Edited(false);
        };
        reviewTitle.TextWrapping = TextWrapping.Wrap;
        reviewTitle.TextTrimming = TextTrimming.None;
        var editor = Card(Stack(notes, Row(new Grid(), reviewSaveState, length),
            RustyUi.Toolbar(ActionButton("Save draft", SaveDraftAsync), ActionButton("Claim map", CompareAsync)),
            Note("Notes stay with the draft when answers change. Check them again after edits.")));
        var summary = Card(Stack(counts,
            Note("Choose a filter to inspect its claims. Categories can overlap. Export includes every row.")));
        summary.VerticalAlignment = VerticalAlignment.Top;
        var pageBody = Scroll(Stack(reviewTitle, RustyUi.Pair(editor, summary, 660, 1.6),
            RustyUi.Inset(Stack(Label("How to read the map"), method))));
        pageBody.SizeChanged += (_, e) => notes.Height = Math.Clamp(e.NewSize.Height - 320, 200, 640);
        reviewEditor.Children.Add(pageBody);
        previewPanel.RowDefinitions.Add(new() { Height = GridLength.Auto });
        previewPanel.RowDefinitions.Add(new());
        previewButton = ActionButton("Preview export", PreviewAsync, true);
        reviewActions.Content = previewButton;
        exportTools = RustyUi.Toolbar(ActionButton("Save text…", SaveReviewAsync, true),
            ActionButton("Copy review", () =>
            {
                if (previewText != null) CopyText(previewText);
                return Task.CompletedTask;
            }),
            ActionButton("Edit notes", () => { HidePreview(); return Task.CompletedTask; }));
        var wrap = new CheckBox { Content = "Wrap lines", IsChecked = true };
        previewPanel.Children.Add(Row(new Grid(),
            Note("Full review  ·  Contains original excerpts and notes. Choose a folder and a new .txt filename."), wrap));
        report.FontFamily = new FontFamily("Consolas");
        report.ItemContainerStyle = StyleFor("ResultItem");
        AutomationProperties.SetName(report, "Complete review in export order");
        TextWrapping Wrapping() => wrap.IsChecked == true ? TextWrapping.Wrap : TextWrapping.NoWrap;
        void SetWrapping()
        {
            bool enabled = wrap.IsChecked == true;
            ScrollViewer.SetHorizontalScrollMode(report, enabled ? ScrollMode.Disabled : ScrollMode.Enabled);
            ScrollViewer.SetHorizontalScrollBarVisibility(report, enabled ? ScrollBarVisibility.Disabled : ScrollBarVisibility.Auto);
            if (report.ItemsPanelRoot == null) return;
            foreach (var item in report.ItemsPanelRoot.Children.OfType<ListViewItem>())
                if (item.Content is TextBlock text) text.TextWrapping = Wrapping();
        }
        wrap.Click += (_, _) => SetWrapping();
        SetWrapping();
        report.ContainerContentChanging += (_, args) =>
        {
            if (args.InRecycleQueue || args.Item is not string line) return;
            args.ItemContainer.MinHeight = 0;
            args.ItemContainer.Padding = new(2, 1, 2, 2);
            args.ItemContainer.Content = new TextBlock
            {
                FontFamily = report.FontFamily, IsTextSelectionEnabled = true,
                TextWrapping = Wrapping(), Text = line.Length == 0 ? " " : line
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
        counts.Children.Clear();
        counts.Children.Add(Note("Compare at least two complete answers to see a summary."));
        method.Text = "Council compares wording locally. It does not verify facts or rate answers.";
        await EnsureMapAsync();
        static Grid FilterLine(string title, string number, bool header = false) =>
            RustyUi.Cells((RustyUi.Cell(title, muted: header), 2.4), (RustyUi.Cell(number, true, header), 1));
        counts.Children.Clear();
        var heading = RustyUi.Inset(FilterLine("Filter", "Rows", true));
        heading.Padding = new(10, 6, 10, 6);
        counts.Children.Add(heading);
        int index = 0;
        foreach (var filter in comparison.GetProperty("filters").EnumerateArray())
        {
            int selected = index++;
            string name = filter.GetProperty("name").ToString();
            string number = $"{filter.GetProperty("count").GetInt32():N0}";
            var open = new Button
            {
                Content = FilterLine(name, number), Style = StyleFor("SubtleButtonStyle"), Padding = new(9, 4, 9, 4),
                HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch
            };
            AutomationProperties.SetName(open, $"Show {name} in claim map, {number} rows");
            open.Click += (_, _) =>
            {
                SelectFilter(selected);
                offset = 0;
                GoTo(1);
            };
            counts.Children.Add(open);
        }
        method.Text = comparison.GetProperty("method").ToString();
    }

    private void HidePreview()
    {
        previewText = null;
        report.ItemsSource = null;
        reviewActions.Content = previewButton;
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
            reviewActions.Content = exportTools;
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
                XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme, Title = "Save full review", Content = Stack(Note(folder), file,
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
