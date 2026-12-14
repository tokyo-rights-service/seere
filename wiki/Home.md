# seere user guide

Use seere to inspect local CSV, TSV, delimited TXT and XLSX files, total a filtered column or compare two tables. The viewer opens source files read-only. The interface is in Japanese. This guide pairs English instructions with the labels you see in the app.

**[Windows preview](https://github.com/tokyo-rights-service/seere/releases/tag/v0.1.5-preview.2)** — Unsigned x64 and ARM64 installers are available for testing. Windows may block installation. See [Installation](Installation.md) for package selection and a way to try the source build.

## Try a filtered total

1. Save [left.csv](https://github.com/tokyo-rights-service/seere/blob/main/examples/left.csv) using GitHub's **Download raw file** button. Drag the file into seere or use **ファイルを開く** (Open files). Choose UTF-8 if prompted.
2. Wait for all three rows to load. Under **数量** (units), the footer should show **合計 9**. The **グループ** (group) column should still show `01`.
3. Select the **種別** (type) column. Choose **一致** (equals), enter `x` and press **適用** (Apply). The two matching rows have quantities 2 and 3. The footer now shows **合計 5**.
4. Select **列条件を解除** (Clear column filters) before [comparing both example files](Comparing-tables.md).

## Find a task

- [Open files and correct import errors](Opening-files.md)
- [Keep leading zeros, filter rows and inspect distinct values](Working-with-columns.md)
- [Compare groups and trace a difference back to its rows](Comparing-tables.md)
- [Copy a range or export all matches](Copying-and-exporting.md)
- [Troubleshoot a result or a storage problem](FAQ.md)

[Source repository](https://github.com/tokyo-rights-service/seere) · [Releases](https://github.com/tokyo-rights-service/seere/releases)
