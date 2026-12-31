using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private readonly TextBox search = new() { PlaceholderText = "Search excerpts or labels", MaxLength = 240 };
    private readonly ComboBox category = new() { MinWidth = 170, PlaceholderText = "Filter claims" };
    private readonly DispatcherTimer searchDelay = new() { Interval = TimeSpan.FromMilliseconds(220) };
    private readonly ContentControl columnTitles = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, Margin = new(12, 0, 12, 0) };
    private readonly ListView claimList = new() { SelectionMode = ListViewSelectionMode.Single };
    private readonly StackPanel details = new() { Spacing = 10 };
    private readonly ScrollViewer evidence = new() { VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
    private readonly TextBlock range = Note("Compare answers to see matching claims.");
    private readonly Button previous = IconButton("\uE76B", "Previous 25 claims");
    private readonly Button next = IconButton("\uE76C", "Next 25 claims");
    private int offset, pageSize = 25, mapRequest, detailRequest, currentClaim = -1;
    private bool filtering;

    private FrameworkElement ClaimMap()
    {
        AutomationProperties.SetName(search, "Search claim text or answer labels");
        AutomationProperties.SetName(category, "Claim filter");
        AutomationProperties.SetName(claimList, "Matched claim numbers by answer");
        search.TextChanged += (_, _) =>
        {
            if (filtering) return;
            searchDelay.Stop();
            searchDelay.Start();
        };
        searchDelay.Tick += async (_, _) =>
        {
            searchDelay.Stop();
            await GuardAsync(() => ReadMapAsync(0));
        };
        category.SelectionChanged += async (_, _) =>
        {
            if (!filtering) await GuardAsync(() => ReadMapAsync(0));
        };
        previous.Click += async (_, _) => await GuardAsync(() => ReadMapAsync(Math.Max(0, offset - pageSize)));
        next.Click += async (_, _) => await GuardAsync(() => ReadMapAsync(offset + pageSize));
        claimList.SelectionChanged += async (_, _) =>
        {
            if (claimList.SelectedItem is ListViewItem { Tag: int row })
                await GuardAsync(() => ReadDetailAsync(row));
        };
        var reset = IconButton("\uE711", "Clear search and reset claim filters");
        reset.Click += async (_, _) =>
        {
            filtering = true;
            searchDelay.Stop();
            search.Text = "";
            if (category.Items.Count != 0) category.SelectedIndex = 0;
            filtering = false;
            await GuardAsync(() => ReadMapAsync(0));
        };
        evidence.Content = details;
        evidence.Padding = new(0, 0, 10, 8);
        var grid = new Grid { RowSpacing = 8 };
        FrameworkElement[] children =
        [
            Row(category, search, Bar(reset, previous, next)), range, columnTitles, claimList, evidence
        ];
        for (int i = 0; i < children.Length; i++)
        {
            grid.RowDefinitions.Add(new() { Height = i < 3 ? GridLength.Auto : new(1, GridUnitType.Star) });
            Grid.SetRow(children[i], i);
            grid.Children.Add(children[i]);
        }
        return grid;
    }

    private void SetFilters()
    {
        filtering = true;
        try
        {
            offset = 0;
            currentClaim = -1;
            category.Items.Clear();
            search.Text = "";
            foreach (var entry in comparison.GetProperty("filters").EnumerateArray())
            {
                string name = entry.GetProperty("name").ToString();
                category.Items.Add(new ComboBoxItem { Tag = name, Content = $"{name}  ·  {entry.GetProperty("count")}" });
            }
            category.SelectedIndex = 0;
            columnTitles.Content = MatrixRow(null);
        }
        finally { filtering = false; }
    }

    private Grid MatrixRow(JsonElement? row)
    {
        var line = new Grid { ColumnSpacing = 6 };
        void Cell(string text, GridLength width, bool centered = false)
        {
            var cell = row == null ? Label(text) : Caption(text);
            cell.VerticalAlignment = VerticalAlignment.Center;
            if (centered) cell.TextAlignment = TextAlignment.Center;
            Grid.SetColumn(cell, line.ColumnDefinitions.Count);
            line.ColumnDefinitions.Add(new() { Width = width });
            line.Children.Add(cell);
        }
        Cell(row == null ? "Claim excerpt" : $"{row.Value.GetProperty("index").GetInt32() + 1}. {row.Value.GetProperty("title")}",
            new(1, GridUnitType.Star));
        Cell(row?.GetProperty("finding").ToString() ?? "Review hint", new(152));
        for (int i = 0; i < draft.Answers.Count; i++)
        {
            string text = ((char)('A' + i)).ToString();
            if (row is { } item)
            {
                var cell = item.GetProperty("cells")[i];
                text = cell.ValueKind == JsonValueKind.Null ? "—" : cell.ToString();
            }
            Cell(text, new(32), true);
            ToolTipService.SetToolTip(line.Children.Last(), draft.Answers[i].Label);
        }
        return line;
    }

    private async Task ShowMapAsync()
    {
        if (comparison.ValueKind != JsonValueKind.Object)
        {
            details.Children.Clear();
            columnTitles.Content = null;
            claimList.Items.Clear();
            range.Text = "Add at least two complete answers, then compare to align claims locally.";
        }
        await EnsureMapAsync();
        await ReadMapAsync(offset);
    }

    private async Task ReadMapAsync(int start)
    {
        if (comparison.ValueKind != JsonValueKind.Object || category.SelectedItem is not ComboBoxItem selected) return;
        int request = ++mapRequest;
        long snapshot = revision;
        range.Text = "Matching claims…";
        var map = await CallAsync(new { op = "map", filter = selected.Tag, query = search.Text, offset = start });
        if (request != mapRequest || snapshot != revision) return;
        detailRequest++;
        details.Children.Clear();
        claimList.Items.Clear();
        offset = start;
        pageSize = map.GetProperty("pageSize").GetInt32();
        int total = map.GetProperty("total").GetInt32();
        if (start > 0 && start >= total) { await ReadMapAsync(0); return; }
        previous.IsEnabled = offset > 0;
        next.IsEnabled = offset + pageSize < total;
        int select = 0;
        foreach (var row in map.GetProperty("rows").EnumerateArray())
        {
            int index = row.GetProperty("index").GetInt32();
            var item = new ListViewItem
            {
                HorizontalContentAlignment = HorizontalAlignment.Stretch, Tag = index, Content = MatrixRow(row)
            };
            AutomationProperties.SetName(item, $"Row {index + 1}. {row.GetProperty("finding")}. {row.GetProperty("title")}");
            ToolTipService.SetToolTip(item, row.GetProperty("title").ToString());
            if (index == currentClaim) select = claimList.Items.Count;
            claimList.Items.Add(item);
        }
        range.Text = total == 0 ? "No matches. Clear the search or choose another filter." :
            $"{start + 1}–{start + claimList.Items.Count} of {total}  ·  Each letter is an answer. Numbers are claim positions. A dash means no match.";
        if (claimList.Items.Count > 0)
        {
            claimList.SelectedIndex = select;
            claimList.ScrollIntoView(claimList.Items[select]);
        }
    }

    private async Task ReadDetailAsync(int index)
    {
        int request = ++detailRequest;
        long snapshot = revision;
        var detail = await CallAsync(new { op = "detail", index });
        if (request != detailRequest || snapshot != revision) return;
        currentClaim = index;
        evidence.ChangeView(null, 0, null, true);
        details.Children.Clear();
        details.Children.Add(Heading($"Row {index + 1}  ·  {detail.GetProperty("finding")}"));
        details.Children.Add(Note($"{detail.GetProperty("matched")} of {draft.Answers.Count} answers  ·  Check the originals. Matching wording is not a verdict."));
        string common = detail.GetProperty("common").ToString();
        if (common.Length > 0) details.Children.Add(Note("Common stems: " + common));
        int i = 0;
        foreach (var source in detail.GetProperty("claims").EnumerateArray())
        {
            int answer = i++;
            string name = source.GetProperty("name").ToString();
            var match = source.GetProperty("match");
            var open = ActionButton("Read original", () => ShowSourceAsync(name, draft.Answers[answer].Text, match));
            var card = Stack(Row(open, Label(name), new Grid()));
            if (match.ValueKind == JsonValueKind.Null) card.Children.Add(Note("No matching claim. This is not a denial."));
            else
            {
                card.Children.Add(Body(match.GetProperty("excerpt").ToString()));
                card.Children.Add(Note($"Line {match.GetProperty("line")}  ·  Claim {match.GetProperty("ordinal")}  ·  {match.GetProperty("cues")}"));
            }
            details.Children.Add(Card(card));
        }
        details.Children.Add(Note(comparison.GetProperty("method").ToString()));
    }

    private async Task ShowSourceAsync(string name, string text, JsonElement match)
    {
        if (hostDialog || hostClosing) return;
        var document = Stack();
        var lines = text.Split('\n');
        void Numbered(int start, int end)
        {
            for (int i = start; i < end; i += 200)
                document.Children.Add(Body(string.Join("\n", lines.Skip(i).Take(Math.Min(end - i, 200))
                    .Select((value, n) => $"{i + n + 1}   {value.TrimEnd('\r')}"))));
        }
        if (match.ValueKind == JsonValueKind.Null)
        {
            document.Children.Add(Note("No matching line in this answer."));
            Numbered(0, lines.Length);
        }
        else
        {
            int line = match.GetProperty("line").GetInt32();
            Numbered(0, line - 1);
            var target = Body("");
            target.Inlines.Add(new Run { Text = match.GetProperty("before").ToString() });
            target.Inlines.Add(new Run
            {
                Text = match.GetProperty("excerpt").ToString(), FontWeight = Microsoft.UI.Text.FontWeights.Bold,
                TextDecorations = Windows.UI.Text.TextDecorations.Underline
            });
            target.Inlines.Add(new Run { Text = match.GetProperty("after").ToString() });
            var highlighted = Card(Stack(Caption($"Matched wording  ·  line {line}"), target));
            document.Children.Add(highlighted);
            Numbered(line, lines.Length);
            highlighted.Loaded += (_, _) => highlighted.StartBringIntoView();
        }
        var view = Scroll(document);
        view.MaxHeight = Math.Max(180, Root.ActualHeight - 290);
        var dialog = new ContentDialog
        {
            XamlRoot = Root.XamlRoot, Title = name, Content = view,
            PrimaryButtonText = "Copy answer", CloseButtonText = "Close", DefaultButton = ContentDialogButton.Close
        };
        hostDialog = true;
        try
        {
            if (await dialog.ShowAsync() == ContentDialogResult.Primary) CopyText(text);
        }
        finally { hostDialog = false; }
    }
}
