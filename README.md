# seere

A local, read-only desktop viewer for CSV, TSV, delimited TXT and XLSX files. Open several tables, inspect individual rows, count distinct values, and compare grouped totals across different layouts.

seere supports **English, Japanese, Simplified Chinese and Korean**. It follows your computer’s language at startup and uses English for other languages. Click the settings gear at the top right and choose **Language → English**. seere remembers your choice. Select **System default** to follow your computer’s language again. If you have tabs open, the change takes effect when you close all tabs or restart the app.

[Product site](https://seere.rights.tokyo/en) · [Releases](https://github.com/tokyo-rights-service/seere/releases) · [Wiki](https://github.com/tokyo-rights-service/seere/wiki)

![seere in English showing automatic totals for the sample right.csv](site/totals-en.png)

## Installation

**[Windows preview 0.1.5-preview.11](https://github.com/tokyo-rights-service/seere/releases/tag/v0.1.5-preview.11)** includes x64 and ARM64 installers and SHA-256 checksums. The app displays version 0.1.5.

Both Windows installers are unsigned. Windows may warn about an unknown publisher or block installation. Keep Windows protections enabled and test with copies of trusted, non-sensitive data.

**[Mac preview 0.1.5-preview.13](https://github.com/tokyo-rights-service/seere/releases/tag/v0.1.5-preview.13)** is signed with a Developer ID and notarized by Apple. Both previews require manual updates.

| Computer | Package | Checksum |
| --- | --- | --- |
| 64-bit Windows on Intel or AMD | [Download x64](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-x64-setup.exe) | [x64 SHA-256](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-x64-setup.exe.sha256) |
| Windows on Arm | [Download ARM64](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-arm64-setup.exe) | [ARM64 SHA-256](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-arm64-setup.exe.sha256) |
| Mac with Apple silicon | [Download DMG](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.13/seere-0.1.5-preview.13-macos-arm64.dmg) | [DMG SHA-256](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.13/seere-0.1.5-preview.13-macos-arm64.dmg.sha256) |

Install the Windows package for your processor and launch seere from the Start menu. On macOS, open the DMG and drag seere to Applications. Intel Macs are outside the supported target list.

In future update-enabled releases, open **About seere** → **Check for updates** to check manually. Automatic checks are opt-in. Table data stays local. Update-enabled packages ask before downloading and restarting. See the [update guide](wiki/Installation.md#updates) and [release procedure](packaging/updates.md).

## Menus and windows

Press **F10** to open the menus. Use the arrow keys to move, **Enter** to run a command and **Esc** to dismiss the menu. **Ctrl+Shift+P** opens the command palette. On macOS, use Command in place of Ctrl.

Use **Ctrl+B** to browse folders and **Ctrl+F** to focus the selected column’s filter. **Data** contains sorting, value lists and comparisons. **Window → Open table in another window** (**Ctrl+Shift+N**) starts with the same table and filters. Each window has its own selection, tabs and comparison inputs. If you close the main window first, the most recently created remaining window takes its place.

Click the **×** next to a tab’s name to close it without switching to it first. The **×** at the far right of the tab bar and **Ctrl+W** close the active tab. The table’s vertical and horizontal scrollbars are always visible along its right and bottom edges.

Click any total or count at the bottom of the table to [copy its numeric value](wiki/Copying-and-exporting.md#copy-a-summary-value).

Drop a folder onto seere or press **Ctrl+Shift+O** to add it. Click a file, or type in the folder filter, use **↑** or **↓** to select a file and press **Enter**. Selecting an open file returns to its tab in that window. **Reveal active file** clears the filter and expands the path to the current file.

Drag the right edge of the folder sidebar to resize it. The Windows preview restores each window’s sidebar width, size, position and maximized state when you reopen it. Documents and folders stay closed until you open them. On Wayland, the compositor controls window placement.

## Open a table in nisaba

Choose **Open in nisaba** in the toolbar or **File** menu to open a saved CSV, TSV or delimited TXT file at the selected source cell. Saving in nisaba updates the original file. The editor is optional. If seere cannot connect, choose **Locate nisaba** in the message or under **Settings**, select the executable and try **Open in nisaba** again. A path-only legacy launch cannot transfer the cursor or import settings.

**File → Copy selection to nisaba** creates an unsaved TSV from the current selection (up to 8 MiB). For workbooks, only the selected values are copied. Missing cells become blanks. Formulas use their saved values. When nisaba saves a linked file, choose **Reload in a new tab** to check the new data. The earlier tab keeps its existing view and filters.

## Work with several tables in one file

Open [multiple-tables.tsv](examples/multiple-tables.tsv) to try the table picker. Select **Table 1** or **Table 2** to work with a single table, **Metadata** to inspect surrounding records, or **Full view** to check the source order. For XLSX, choose the worksheet first. Check the proposed ranges before using totals. **Edit table range** creates a separate view with your choice of rows, columns and headers. See [Opening files](wiki/Opening-files.md) for details.

Column headings show the original position even in a custom range. Excel displays both the column number and letters, such as `C27 (AA)`. Delimited files display the number alone.

## Try the example tables

1. Drag [left.csv and right.csv](examples/README.md) onto the window or use **File → Open files**. Use **Import settings** to choose a sheet, encoding, delimiter or header row. Open tab-delimited `.txt` files directly without renaming them. The viewer detects tabs, commas, semicolons and pipes. Use **Import settings** to override the delimiter or resolve an ambiguous encoding.
2. Select a column. After import, columns containing only decimal numbers and optional empty cells default to numeric. Padded values such as `00123`, mixed text, empty columns and values beyond the supported decimal precision keep the column in text mode. Toggle **Treat as number** to override the type. Original values stay available. Numeric columns start with **Sum** enabled. The footer shows totals for all matching rows. Clear **Sum** to hide a column’s total. Choose **Distinct count** to count different nonblank values or **Data → List values** to see each value and its frequency.
3. Enter a filter condition and click **Apply** or press Enter. During Japanese input, Enter commits the conversion first. Use **Add with OR** to add another condition on the same column. A row must match at least one condition in each filtered column. **Replace** or Enter replaces the selected column’s conditions. Totals cover all matching records across pages. Hold Shift while choosing another sort column to add it to the sort order.
4. Use **Data → Compare totals** to match the left and right keys and metrics. Each table is grouped before comparison. Differences are right minus left. Select a result row and choose a side to inspect the source records.
5. Use **File → Export** to save all matching rows as UTF-8 CSV or TSV. Copy a selection with Ctrl+C or Command+C.

## Build from source

Use a current stable Rust toolchain, a C++ toolchain for the target platform and the native libraries required by eframe. The build uses the original brand sheet in `assets/seere.png`. On Windows, make the Windows SDK resource compiler (`rc.exe` for MSVC) or target-prefixed MinGW `windres` available on PATH. The default build compiles DuckDB from source. Allow extra time and disk space on the first build.

```sh
cargo run --locked -- examples/left.csv examples/right.csv
cargo test --locked
```

For a dynamically linked developer build, set `DUCKDB_LIB_DIR` to the directory containing the matching DuckDB 2.0.1 library and import library, then use `cargo build --locked --no-default-features`. Make the shared library available at runtime. For the optional synthetic million-row test, run `python3 tools/million.py` from the project root and then `cargo test --locked million_rows -- --ignored --nocapture`. The generator writes about 235 MB of synthetic input under `.local-tools/`.

## Current limits

The UI uses paged data and an embedded on-disk DuckDB session. Large comparisons and distinct counts need free temporary storage. Closing the app normally removes its working database. Crash recovery, global cache quotas and the full performance test matrix are still pending. An XLSX error cell or a formula without a cached result stops the import and reports its location. Excel display formats and formula recalculation are outside this build. Test with copies of non-sensitive data.

For a walkthrough, see the [English guide](wiki/Home.md). To prepare a package locally, see the [packaging notes](packaging/README.md).

## License

The source code is available under the [MIT License](LICENSE). The seere character, logo, icons and other [brand artwork](ARTWORK.md) are excluded. Dependencies retain their own licenses.
