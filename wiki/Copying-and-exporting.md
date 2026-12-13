# Copying and exporting

## Copy a range from the current page

Drag across cells, or select a cell and hold Shift while extending the selection. Press **Ctrl+C** on Windows or **Command+C** on macOS. Hold Shift with the copy shortcut to include headers. Press Escape to clear the selection.

A selection larger than 16 MiB cannot be copied. Select a smaller range or export the matching rows.

## Save all matching rows

1. Activate the tab you want to save. This can be an imported table, a distinct-value list, a comparison or a detail tab.
2. Check the filters and sort order. Choose **出力** (Export) and verify the row and column counts. Export includes all columns and every matching row across pages in the current order, even when you have selected only a few cells.
3. Choose **見出しを含める** (Include headers) and **UTF-8 BOM 付き** (Add a UTF-8 byte order mark) as needed. A BOM can help applications that otherwise misread Japanese text.
4. Select **CSV を保存** or **TSV を保存**. Choose a separate destination. seere protects source files and asks before replacing an existing output file.
5. Wait for **行を出力しました** (Rows exported) and check the reported count. Use **中止** to request cancellation while saving.

The output is UTF-8 text. Exporting an imported table preserves the original cell text, including padded codes. A comparison or distinct-value list contains calculated results. Spreadsheet programs may reinterpret text as a number, date or formula. Use their text import controls to keep identifier columns as text and inspect unfamiliar values before opening an export in a spreadsheet.
