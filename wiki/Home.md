# seere user guide

Use seere to inspect local CSV, TSV, delimited TXT and XLSX files, total a filtered column or compare two tables. The viewer opens source files read-only.

This guide uses the **English** interface in [Windows preview 0.1.5-preview.3](https://github.com/tokyo-rights-service/seere/releases/tag/v0.1.5-preview.3). The sample files keep their original Japanese column names. See [Installation](Installation.md) to choose the x64 or ARM64 installer. Both installers are unsigned and require manual updates.

## Choose your language

seere follows your computer’s language by default. Open **Language** in the top toolbar and choose English, Japanese, Simplified Chinese or Korean. seere saves your preference. If you have tabs open, close them all or restart seere to apply the change. Select **System default** to follow your computer’s language again.

## Try a filtered total

1. Save [left.csv](https://github.com/tokyo-rights-service/seere/blob/main/examples/left.csv) using GitHub's **Download raw file** button. Drag the file into seere or use **Open files**. Choose UTF-8 if prompted.
2. Wait for all three rows to load. Under `数量` (units), the footer should show **Sum 9**. The `グループ` (group) column should still show `01`.
3. Select the `種別` (type) column. Choose **Equals**, enter `x` and press **Apply**. The two matching rows have quantities 2 and 3. The footer now shows **Sum 5**.
4. Select **Clear column filters** before [comparing both example files](Comparing-tables.md).

## Find a task

- [Open files and correct import errors](Opening-files.md)
- [Keep leading zeros, filter rows and inspect distinct values](Working-with-columns.md)
- [Compare groups and trace a difference back to its rows](Comparing-tables.md)
- [Copy a range or export all matches](Copying-and-exporting.md)
- [Troubleshoot a result or a storage problem](FAQ.md)

[Source repository](https://github.com/tokyo-rights-service/seere) · [Releases](https://github.com/tokyo-rights-service/seere/releases)
