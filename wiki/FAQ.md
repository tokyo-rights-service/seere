# Frequently asked questions

## Why are totals or comparison unavailable?

A preview shows only part of a table. Wait for import to finish and check for errors on the tab. **Sum** is available for numeric columns. **Compare totals** needs two tables loaded in the same window. They can be in the same file. If the first attempt failed, adjust [import settings](Opening-files.md) and reopen the file in a new tab.

## Why did a column stay in text mode?

One padded code or nonnumeric entry anywhere in the column can change the final choice. For identifiers, leave the column as text. To locate unexpected values in a measurement column, enable **Treat as number** and apply the **Invalid** filter. Clear the filter afterward. **Overflow** means the result exceeds the supported decimal precision.

## Why do the total and the visible rows disagree?

The footer includes matches on every page. Check the matching row count and each filter above the grid. On a detail tab, **Selected group details** means the view is restricted to the chosen group. Return to the source tab for the whole table.

## Where does seere store working data?

seere reads local files into a temporary DuckDB database on your computer. Normal shutdown removes the session database. A crash may leave temporary data behind. Use non-sensitive sample files when trying the preview.

## What if a large operation fails?

Check free space on the drive holding the system temporary folder and, for exports, on the destination drive. Sorting, comparing and counting distinct values can need extra working space. Try a smaller filtered set for analysis, and check the resulting scope before interpreting the totals.

## Why did saving stop?

Choose a new writable destination separate from your source files. If the destination changed after you chose it, select it again. Close any program holding the output file open. A message reporting a failed temporary-file cleanup includes the affected path. Check that path carefully before removing a leftover file.

See [Copying and exporting](Copying-and-exporting.md) for output scope, headers and encoding.
