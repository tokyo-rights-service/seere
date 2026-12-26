# Opening files

Drag one or more files into the window, choose **File → Open files** or use **File → Enter a path**. Each file opens in a separate tab. During **Preview**, the row count and column types are still provisional. Wait for import to finish before using totals, comparison or export. Use **Stop** to cancel a running job.

The vertical scrollbar on the right and the horizontal scrollbar at the bottom of the table stay visible even when all the data fits. Drag a scrollbar to see more rows or columns. If the table shows totals, the horizontal scrollbar sits just above them.

## Choose a file from a folder

Drop a folder into seere or choose **File → Add folder** (**Ctrl+Shift+O**). Press **Ctrl+B** to show or hide the sidebar. Click a folder to expand it and a file to open it.

Drag the divider between the sidebar and the table to make room for long filenames or more columns. seere restores the width you chose for each window after a restart. If the window is too narrow, widen it to bring the sidebar back to your chosen width.

Type part of a filename in **Filter** to narrow the list in expanded folders. Press **↓** to select the first matching file or **↑** for the last. Use the arrow keys to move through the list and press **Enter** to open the selected file. Press **Esc** to clear the filter.

Selecting an open file returns to its tab in the same window, preserving your filters and selection. To load a fresh copy from disk in a separate tab, use **File → Open files**. To find the current file in the sidebar, click **Reveal active file**. This clears the folder filter and expands the path to the file.

## Open a source cell in nisaba

Select a cell in a saved CSV, TSV or comma- or tab-delimited TXT file. Choose **File → Open in nisaba**. A compatible version of the optional editor can locate the original cell even after you filter or sort the table. Saving in nisaba updates the original file.

If seere cannot connect, click **Locate nisaba** in the message or under **Settings**. Select `nisaba.exe` and choose **Open in nisaba** again. For XLSX values, use **File → Copy selection to nisaba** to create an unsaved TSV.

## Find the tables in a file

**Detect tables** is on by default. Open a file once and choose a table inside its tab. In an XLSX workbook, use the sheet selector beside **Import settings** to change worksheets. Opening a new sheet reads it from disk. Previously opened sheets stay available in the tab.

- **Table 1**, **Table 2** and so on are suggested tables in source order. The largest suggested data table opens first. Each has its own filters, sorting, numeric settings, totals and page. Distinct counts, comparison and export use the current filters for that table.
- **Metadata** lists separate ranges such as a title block or control count. Check any **Review** ranges, especially when one record has fewer fields than its neighbors.
- **Full view** includes headings and surrounding rows. Automatic totals are off here. Empty lines may appear as gaps in the source row numbers. Quoted text can also span several lines. Select a cell in a table and click **Go to source row** to find it in the full view. This clears the full view's filters and ordering.

## Adjust a range

1. Check the suggested boundaries and row count. A subtotal with the same layout as ordinary records can be included in a total. A short table following a blank line can also be part of the preceding table.
2. Choose **Edit table range**. Name the new table, then enter the first and last source rows and columns, inclusive. Columns start at 1. For a quoted multiline record, use its starting line. For Excel, use the worksheet row numbers.
3. Set **Headers** to 0 for generated names, 1 for a single header or up to 32 for stacked headings. To omit a subtotal or repeated header, enable **Exclude data rows** and enter one continuous interval of source rows. The preview shows the first four records and up to eight columns. Check the included and excluded counts.
4. Choose **Add table**. The new table uses the cached rows and starts with fresh column settings. The original view remains available. To split a block, add a table for each range. Only span two blocks when their column meanings and order agree. **Reset to auto** removes the custom views on this sheet. Custom ranges last for the session.

## Change the import settings

Open **Import settings** on the source tab. Change the settings, then choose **Open in a new tab**. You can check the new interpretation alongside the old one.

| Setting | What to choose |
| --- | --- |
| **Auto encoding** | For CSV, TSV or TXT, choose UTF-8, CP932, UTF-16LE or UTF-16BE if detection is ambiguous. A byte order mark must agree with the selected encoding. |
| **Auto delimiter** | Choose **Comma**, **Tab**, **Semicolon** or **Vertical bar**. A tab-delimited `.txt` file can keep its name. |
| **Sheet** | For XLSX, pick a worksheet. The first readable worksheet opens by default. |
| **Detect tables** | Clear this for a single table. Delimited text then requires matching field counts. |
| **Has headers** | With detection off, the default header is row 1. Set a later row to skip introductory records, or clear the checkbox to include the first record as data and generate column names. |

In CSV, TSV and delimited TXT files, seere keeps double quotes in the middle or at the end of an unquoted field such as `12"`. Inside a quoted field, write each double quote twice. For example, `"12"""` displays as `12"`.

In a tab-separated file, seere keeps both quotes when a field starts with a quoted phrase followed by more text, as in `"A" B`. In a comma-separated CSV file, write `"""A"" B"` to get the same value.

For delimited text, the header number counts nonempty records. A quoted field can include a line break. The **Source row** gutter identifies the starting line of each record, or the worksheet row for XLSX.

## Fix an import error

- **Both UTF-8 and CP932 are possible** means the sample is valid in both encodings. Choose the encoding used by the sender. Check names and other non-ASCII text after reopening.
- **Column count mismatch** in single-table mode means a record has the wrong number of fields. Check the reported line, delimiter, header position and any double quotes. A trailing delimiter adds an empty field. If the file needs correction, work on a copy.
- If you see **No cached formula result**, recalculate and save a copy in a spreadsheet application. If a cell contains an Excel error, resolve it at the reported row and column before retrying.
- If you see **The file changed while loading**, wait for the writer to finish, then reopen the file.

seere reads stored XLSX values and cached formula results. It does not run formulas or apply Excel display formats. A numeric cell displayed as `00123` through formatting can appear as `123`. A text cell containing `00123` retains the zeros.

Next, [choose column types and filter rows](Working-with-columns.md).
