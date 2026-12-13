# Opening files

Drag one or more files into the window, choose **ファイルを開く** (Open files) or use **パス指定** (Enter a path). Each file opens in a separate tab. During **プレビュー** (Preview), the row count and column types are still provisional. Wait for import to finish before using totals, comparison or export. Use **中止** (Stop) to cancel a running job.

## Find the tables in a file

**表を自動判定** (Detect tables) is on by default. Open a file once and choose a table inside its tab. In an XLSX workbook, use the sheet selector beside **読込設定** to change worksheets. Opening a new sheet reads it from disk. Previously opened sheets stay available in the tab.

- **表1**, **表2** and so on are suggested tables in source order. The largest suggested data table opens first. Each has its own filters, sorting, numeric settings, totals and page. Distinct counts, comparison and export use the current filters for that table.
- **付帯情報** (Other records) lists separate ranges such as a title block or control count. Check any **要確認** (Review) ranges, especially when one record has fewer fields than its neighbors.
- **全体** (All records) includes headings and surrounding rows. Automatic totals are off here. Empty lines may appear as gaps in the source row numbers. Quoted text can also span several lines. Select a cell in a table and click **元の…行目へ** to find it in the full view. This clears the full view's filters and ordering.

## Adjust a range

1. Check the suggested boundaries and row count. A subtotal with the same layout as ordinary records can be included in a total. A short table following a blank line can also be part of the preceding table.
2. Choose **表の範囲を編集** (Edit table range). Name the new table, then enter the first and last source rows and columns, inclusive. Columns start at 1. For a quoted multiline record, use its starting line. For Excel, use the worksheet row numbers.
3. Set **見出し** to 0 for generated names, 1 for a single header or up to 32 for stacked headings. To omit a subtotal or repeated header, enable **明細の一部を除外** and enter one continuous interval of source rows. The preview shows the first four records and up to eight columns. Check the included and excluded counts.
4. Choose **表を追加**. The new table uses the cached rows and starts with fresh column settings. The original view remains available. To split a block, add a table for each range. Only span two blocks when their column meanings and order agree. **自動判定に戻す** removes the custom views on this sheet. Custom ranges last for the session.

## Change the import settings

Open **読込設定** (Import settings) on the source tab. Change the settings, then choose **新しいタブで開く** (Open in a new tab). You can check the new interpretation alongside the old one.

| Setting | What to choose |
| --- | --- |
| **文字コード自動** (Auto encoding) | For CSV, TSV or TXT, choose UTF-8, CP932, UTF-16LE or UTF-16BE if detection is ambiguous. A byte order mark must agree with the selected encoding. |
| **区切り自動** (Auto delimiter) | Choose **カンマ** (comma), **タブ** (tab), **セミコロン** (semicolon) or **縦棒** (vertical bar). A tab-delimited `.txt` file can keep its name. |
| **シート** (Sheet) | For XLSX, pick a worksheet. The first readable worksheet opens by default. |
| **表を自動判定** (Detect tables) | Clear this for a single table. Delimited text then requires matching field counts. |
| **見出しあり** (Has headers) | With detection off, the default header is row 1. Set a later row to skip introductory records, or clear the checkbox to include the first record as data and generate column names. |

For delimited text, the header number counts nonempty records. A quoted field can include a line break. The **元行** (Source row) gutter identifies the starting line of each record, or the worksheet row for XLSX.

## Fix an import error

- **UTF-8 と CP932 の両方で読み取れます** means the sample is valid in both encodings. Choose the encoding used by the sender. Check names and other non-ASCII text after reopening.
- **列数が一致しません** in single-table mode means a record has the wrong number of fields. Check the reported line, delimiter, header position and any double quotes. A trailing delimiter adds an empty field. If the file needs correction, work on a copy.
- **数式の保存結果がありません** means a formula has no saved result. Recalculate and save a copy in a spreadsheet application. If a cell contains an Excel error, resolve it at the reported row and column before retrying.
- **読み込み中にファイルが変更されました** means the source changed during import. Wait for the writer to finish, then reopen the file.

seere reads stored XLSX values and cached formula results. It does not run formulas or apply Excel display formats. A numeric cell displayed as `00123` through formatting can appear as `123`. A text cell containing `00123` retains the zeros.

Next, [choose column types and filter rows](Working-with-columns.md).
