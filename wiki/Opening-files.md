# Opening files

Drag one or more files into the window, choose **ファイルを開く** (Open files) or use **パス指定** (Enter a path). Each file opens in a separate tab. During **プレビュー** (Preview), the row count and column types are still provisional. Wait for import to finish before using totals, comparison or export. Use **中止** (Stop) to cancel a running job.

## Change the import settings

Open **読込設定** (Import settings) on the source tab. Change the settings, then choose **新しいタブで開く** (Open in a new tab). You can check the new interpretation alongside the old one.

| Setting | What to choose |
| --- | --- |
| **文字コード自動** (Auto encoding) | For CSV, TSV or TXT, choose UTF-8, CP932, UTF-16LE or UTF-16BE if detection is ambiguous. A byte order mark must agree with the selected encoding. |
| **区切り自動** (Auto delimiter) | Choose **カンマ** (comma), **タブ** (tab), **セミコロン** (semicolon) or **縦棒** (vertical bar). A tab-delimited `.txt` file can keep its name. |
| **シート** (Sheet) | For XLSX, pick a worksheet. The first readable worksheet opens by default. |
| **見出しあり** (Has headers) | The default header is row 1. Set a later row to skip introductory records, or clear the checkbox to include the first record as data and generate column names. |

For delimited text, the header number counts nonempty records. A quoted field can include a line break. The **元行** (Source row) gutter identifies the starting line of each record, or the worksheet row for XLSX.

## Fix an import error

- **UTF-8 と CP932 の両方で読み取れます** means the sample is valid in both encodings. Choose the encoding used by the sender. Check names and other non-ASCII text after reopening.
- **列数が一致しません** means a record has the wrong number of fields. Check the reported line, delimiter, header position and any double quotes. A trailing delimiter adds an empty field. If the file needs correction, work on a copy.
- **数式の保存結果がありません** means a formula has no saved result. Recalculate and save a copy in a spreadsheet application. If a cell contains an Excel error, resolve it at the reported row and column before retrying.
- **読み込み中にファイルが変更されました** means the source changed during import. Wait for the writer to finish, then reopen the file.

seere reads stored XLSX values and cached formula results. It does not run formulas or apply Excel display formats. A numeric cell displayed as `00123` through formatting can appear as `123`. A text cell containing `00123` retains the zeros.

Next, [choose column types and filter rows](Working-with-columns.md).
