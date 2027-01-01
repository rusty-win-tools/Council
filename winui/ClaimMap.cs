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
    private readonly Border columnTitles = new();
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
            SelectFilter(0);
            await GuardAsync(() => ReadMapAsync(0));
        };
        evidence.Content = details;
        evidence.Padding = new(0, 0, 8, 0);
        range.VerticalAlignment = VerticalAlignment.Center;
        var controls = Stack(Row(category, search, reset), Row(previous, range, next));
        controls.Spacing = 4;
        var table = Card(Stack(controls, columnTitles, claimList));
        table.VerticalAlignment = VerticalAlignment.Top;
        const double breakpoint = 860;
        var panes = RustyUi.Pair(table, evidence, breakpoint, 1.56);
        var page = Scroll(panes);
        void Fit()
        {
            bool stacked = panes.ActualWidth < breakpoint;
            double height = page.ActualHeight - 10;
            double available = height - controls.ActualHeight - columnTitles.ActualHeight - 52;
            claimList.MaxHeight = stacked ? Math.Clamp(available * .54, 154, 430) : Math.Max(186, available);
            evidence.MaxHeight = stacked ? double.PositiveInfinity : Math.Max(210, height);
        }
        page.SizeChanged += (_, _) => Fit();
        controls.SizeChanged += (_, _) => Fit();
        columnTitles.SizeChanged += (_, _) => Fit();
        return page;
    }

    private void SelectFilter(int index)
    {
        filtering = true;
        try
        {
            searchDelay.Stop();
            search.Text = "";
            if (index < category.Items.Count) category.SelectedIndex = index;
        }
        finally { filtering = false; }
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
            var header = RustyUi.Inset(MatrixRow(null));
            header.Padding = new(12, 7, 14, 7);
            columnTitles.Child = header;
        }
        finally { filtering = false; }
    }

    private Grid MatrixRow(JsonElement? row)
    {
        var title = RustyUi.Cell(row == null ? "Claim excerpt" :
            $"{row.Value.GetProperty("index").GetInt32() + 1}. {row.Value.GetProperty("title")}", muted: row == null);
        var hint = RustyUi.Cell(row?.GetProperty("finding").ToString() ?? "Review hint", muted: true);
        var positions = new List<(FrameworkElement, double)>();
        for (int i = 0; i < draft.Answers.Count; i++)
        {
            string text = ((char)('A' + i)).ToString();
            if (row is { } item)
            {
                var cell = item.GetProperty("cells")[i];
                text = cell.ValueKind == JsonValueKind.Null ? "—" : cell.ToString();
            }
            var ordinal = RustyUi.Cell(text, true, row == null || text == "—");
            ToolTipService.SetToolTip(ordinal, draft.Answers[i].Label);
            positions.Add((ordinal, 1));
        }
        var numbers = RustyUi.Cells(positions.ToArray());
        numbers.ColumnSpacing = 6;
        var line = RustyUi.Cells((title, 1), (hint, 1), (numbers, 1));
        line.ColumnSpacing = 8;
        for (int i = 0; i < 3; i++) line.RowDefinitions.Add(new() { Height = GridLength.Auto });
        double numericWidth = 36 * positions.Count;
        void Fit(double width)
        {
            bool compact = width < numericWidth + 328;
            bool narrow = width < numericWidth + 148;
            line.ColumnDefinitions[1].Width = new(compact ? 0 : 150);
            line.ColumnDefinitions[2].Width = new(narrow ? 0 : numericWidth);
            Grid.SetColumnSpan(title, compact ? 3 : 1);
            Grid.SetColumn(hint, compact ? 0 : 1);
            Grid.SetColumnSpan(hint, narrow ? 3 : compact ? 2 : 1);
            Grid.SetRow(hint, compact ? 1 : 0);
            Grid.SetColumn(numbers, narrow ? 0 : 2);
            Grid.SetColumnSpan(numbers, narrow ? 3 : 1);
            Grid.SetRow(numbers, narrow ? 2 : compact ? 1 : 0);
        }
        Fit(double.PositiveInfinity);
        line.SizeChanged += (_, e) => Fit(e.NewSize.Width);
        return line;
    }

    private async Task ShowMapAsync()
    {
        if (comparison.ValueKind != JsonValueKind.Object)
        {
            details.Children.Clear();
            details.Children.Add(RustyUi.Empty("\uE8A1", "Compare answers first",
                "Give each answer a unique label and text, then choose Compare or press Ctrl+Enter."));
            columnTitles.Visibility = claimList.Visibility = Visibility.Collapsed;
            previous.IsEnabled = next.IsEnabled = false;
            claimList.Items.Clear();
            category.Items.Clear();
            range.Text = "Council matches wording locally, not facts.";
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
                Style = StyleFor("ResultItem"), Tag = index, Content = MatrixRow(row)
            };
            var claims = row.GetProperty("cells").EnumerateArray().Select((value, i) =>
                $"{draft.Answers[i].Label}: {(value.ValueKind == JsonValueKind.Null ? "no match" : $"claim {value}")}");
            AutomationProperties.SetName(item, $"Row {index + 1}. {row.GetProperty("finding")}. {row.GetProperty("title")}. {string.Join("; ", claims)}");
            ToolTipService.SetToolTip(item, row.GetProperty("title").ToString());
            if (index == currentClaim) select = claimList.Items.Count;
            claimList.Items.Add(item);
        }
        columnTitles.Visibility = claimList.Visibility = ShowIf(claimList.Items.Count > 0);
        range.Text = total == 0 ? "0 matching claims" :
            $"{start + 1}–{start + claimList.Items.Count} of {total}  ·  Letters identify answers. Numbers are claim positions. A dash means no match.";
        if (claimList.Items.Count > 0)
        {
            claimList.SelectedIndex = select;
            claimList.ScrollIntoView(claimList.Items[select]);
        }
        else details.Children.Add(RustyUi.Empty("\uE721", "No matching claims",
            "Clear the search or choose another filter. Export still includes all rows."));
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
        details.Children.Add(WrappedLabel($"Row {index + 1}  ·  {detail.GetProperty("finding")}"));
        details.Children.Add(Note($"{detail.GetProperty("matched")} of {draft.Answers.Count} answers  ·  Check the originals. Matching wording is not a verdict."));
        string common = detail.GetProperty("common").ToString();
        if (common.Length > 0) details.Children.Add(Note("Common stems: " + common));
        int i = 0;
        var passages = new List<Border>();
        foreach (var source in detail.GetProperty("claims").EnumerateArray())
        {
            int answer = i++;
            string name = source.GetProperty("name").ToString();
            var match = source.GetProperty("match");
            var open = ActionButton("Read original", () => ShowSourceAsync(name, draft.Answers[answer].Text, match));
            AutomationProperties.SetName(open, $"Read original: {name}");
            var card = Stack(Row(new Grid(), WrappedLabel(name), open));
            if (match.ValueKind == JsonValueKind.Null) card.Children.Add(Note("No matching claim. This is not a denial."));
            else
            {
                card.Children.Add(Body(match.GetProperty("excerpt").ToString()));
                card.Children.Add(Note($"Line {match.GetProperty("line")}  ·  Claim {match.GetProperty("ordinal")}  ·  {match.GetProperty("cues")}"));
            }
            passages.Add(Card(card));
        }
        details.Children.Add(RustyUi.Tiles(passages, 292, 2));
        details.Children.Add(new Expander
        {
            Header = "How claims are matched", Content = Note(comparison.GetProperty("method").ToString()),
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch
        });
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
            XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme, Title = name, Content = view,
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
