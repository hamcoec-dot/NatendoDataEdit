# Natendo Data Edit

A Windows desktop editor for table files: CSV, TSV and files split by any
other character, plus fixed-width text, log files, spreadsheets and SQLite
tables. It opens a 10-million-row file in about a second, lets you edit it
like a spreadsheet, and saves it back without disturbing the rows you did not
touch.

- **No row limits, no ads, no editions, no account.**
- **Works offline.** The app never connects to the internet.
- **Fast on huge files.** 96 speed checks on a 10-million-row file all pass
  (see [Speed](#speed)).
- Built with a Rust engine and a web-style screen on Tauri 2. All code, names,
  icons and wording are original.

![Natendo Data Edit showing a customer list with data bars and the column summary panel](docs/screenshots/main-window.png)
*A 5,000-row customer list with data bars on Monthly spend and the column summary beside it. All screenshots use made-up sample data.*

## Contents

- [Install](#install)
- [Speed](#speed)
- [Features](#features)
  - [Opening and saving](#opening-and-saving)
  - [The grid](#the-grid)
  - [Sessions](#sessions)
  - [Editing](#editing)
  - [Find, sort and filter](#find-sort-and-filter)
  - [Seeing what is in the data](#seeing-what-is-in-the-data)
  - [Checking data](#checking-data)
  - [Import and export](#import-and-export)
  - [Joining two lists](#joining-two-lists)
  - [Matching people and addresses](#matching-people-and-addresses)
  - [Reshaping tables](#reshaping-tables)
  - [Pivot tables](#pivot-tables)
  - [Cleaning tools](#cleaning-tools)
  - [Repeating your work](#repeating-your-work)
  - [Printing, PDF and labels](#printing-pdf-and-labels)
  - [Working with files and folders](#working-with-files-and-folders)
- [Privacy-safe defaults](#privacy-safe-defaults)
- [Build from source](#build-from-source)
- [Command line (`natendo-cli`)](#command-line-natendo-cli)
- [Agent link](#agent-link)
- [Known limits](#known-limits)

## Install

1. Download `Natendo.Data.Edit_0.9.7_x64-setup.exe` from the
   [Releases page](https://github.com/hamcoec-dot/NatendoDataEdit/releases).
2. Run it. It installs for your Windows account only, so it does not need
   administrator rights.
3. Setup asks whether table files (`.csv`, `.tsv`, `.tab`, `.psv`, `.dat` and
   similar) should open in Natendo Data Edit, whether plain `.txt` files should,
   and whether to add **Edit with Natendo Data Edit** to the File Explorer
   right-click menu for all files. You can change these later in File > Options.

The installer is not code-signed yet, so Windows SmartScreen shows "Windows
protected your PC" the first time. Click **More info**, then **Run anyway**.

Needs 64-bit Windows 10 or 11. The screen uses Microsoft Edge WebView2, which
Windows 11 already has; setup fetches it on older systems if it is missing.

## Speed

Every build is timed against a generated test file of **10 million rows,
1.59 GB**, with a time limit for each job. Results measured on 13 November
2026, on a PC with an AMD Ryzen 9 9955HX (16 cores)
and 32 GB of memory: **96 of 96 checks passed.**

Opening and moving around

| Job (10 million rows) | Time |
|---|---|
| First rows on screen | 0.03 s |
| Whole file indexed and ready | 1.3 s |
| Scrolling: fetching a screenful of cells | 0.1 ms (slowest 1 in 100) |
| Memory for the index | 40 MB (2.5% of the file) |
| Jump to the end of a column (Ctrl+Down) | 0.07 s |

Sorting, filtering, finding

| Job (10 million rows) | Time |
|---|---|
| Sort by a number column | 0.24 s |
| Sort by a text column (natural order, so 2 before 10) | 1.3 s |
| Filter one column | 0.13 s |
| Find every match of a pattern in a column | 0.10 s |
| Replace all in a column | 0.57 s |
| Find duplicate rows by one column | 0.61 s |
| Remove those duplicates | 0.93 s |
| Shuffle every row | 0.11 s |
| Totals of a whole column | 0.14 s |

Saving

| Job (10 million rows) | Time |
|---|---|
| Save after editing 1,000 rows | 3.2 s |
| Save after sorting and Replace All | 3.7 s |
| Save after adding and moving columns | 6.0 s |
| Save after a 3-column join | 8.2 s |
| Save As with every value quoted | 9.2 s |

Bigger jobs

| Job | Time |
|---|---|
| Compare two 10M-row files by key | 10.0 s |
| Join a 10M-row file to another 10M-row file, 3 columns: plan and apply | 12.4 s |
| Join 1M rows to a 100,000-row list by one key | 0.12 s |
| Find near-duplicate people within 10M rows | 29.1 s |
| Match 1M people against a 10,000-person list | 0.96 s |
| Street range lookup for 10M addresses (31,100 ranges) | 3.0 s |
| Take changes from a newer copy, 10M rows | 4.7 s |
| Pivot 10M rows: city and flag by month, sum + row count + distinct count | 1.5 s |
| Pivot quick preview (first 200,000 rows) | 0.05 s |
| Pivot: change sorting, totals, show-as or formats | 0.01 s |
| Pivot with 3 million items (name by city), sum + median | 4.6 s |
| Pivot drill-down to one city's 32,000 rows | 0.26 s |
| Counts tab of a 311-value column, 10M rows | 0.12 s |
| Column profile of a number column, 10M rows | 0.35 s |
| Filter panel, 4 cards on 10M rows: first count / each click after | 0.80 s / 0.006 s |
| Column insight strip, every column (100,000-row sample) | 0.33 s |
| Computed column on every one of 10M rows | 6.2 s |
| Share-safe copy of 10M rows (mask, scramble, age band) | 2.5 s |
| Search a folder holding the 10M- and 1M-row files | 10.3 s |
| Recipe of 3 column steps on 10M rows | 1.1 s |
| Export 1M rows to Excel / read them back | 0.7 s / 10.6 s |
| Export all 10M rows to Excel (10 files of parts, 2 GB) | 6.9 s |
| Audit sample: 10 rows from each of 311 groups of 10M rows | 0.33 s |
| Save 1M rows to SQLite and open them again | 3.0 s |
| Encrypt 1M rows and open them again | 1.3 s |
| PDF of 100,000 rows | 1.8 s |
| Mailing labels for 1M rows (30 per page) | 7.5 s |

The speed checks live in `crates/engine/examples/perf.rs`; run them with
`cargo run --release -p natendo-engine --example perf`. A busy computer can make one
check miss by a few percent, so `pwsh scripts/perf-gate.ps1 [rows]` runs them as a gate: a
check that misses is timed again (the whole suite, up to two more times), and only a check
that misses all three runs fails ("missed once, passed on retry" is printed for the others).
A run of 1,000,000 rows is a quick smoke test; the 10,000,000-row run is the real gate.

## Features

A look at three of the menus: almost every tool is one click away, and
everything is also in command search.

<table>
<tr>
<td width="33%"><img src="docs/screenshots/menu-data.png" alt="The Data menu: sorting, filters, duplicates, split and merge, pivot, joins, match people, street range lookup and more"></td>
<td width="33%"><img src="docs/screenshots/menu-clean.png" alt="The Clean menu: dozens of cleaning steps from replace text to phone, ZIP and e-mail tidy"></td>
<td width="33%"><img src="docs/screenshots/menu-tools.png" alt="The Tools menu: fill blanks, compare files, newer-file changes, split and combine files, folder search, recipes, watched folder, private data"></td>
</tr>
<tr><td align="center"><b>Data</b></td><td align="center"><b>Clean</b></td><td align="center"><b>Tools</b></td></tr>
</table>

### Opening and saving

- **Works out the file on its own:** the separator (comma, tab, semicolon,
  pipe, runs of spaces, control characters, even several-character
  separators), the quoting style, the text encoding (UTF-7, UTF-8, UTF-16,
  UTF-32 and older Windows code pages) and the line breaks (Windows, Unix,
  old Mac, mixed). It skips notes and `sep=` lines at the top, and when it is
  unsure it shows its confidence and the runner-up choices with a preview.
- **Text-safe saving:** rows you did not edit are written back byte for byte,
  so a save never quietly changes dates, leading zeros or quoting elsewhere in
  the file.
- **Repairs broken files:** stray or unclosed quotes and rows with too many or
  too few fields are fixed, and each repair is listed.
- **Title row or not:** the app guesses whether the first row holds titles
  (sure of it when text names sit over numbers or dates, or every name is
  a column word like "id" or "first_name"), and the first time a file
  opens a small box floating over the bottom of the table asks whether
  that's right: answer Yes or No (Alt+Shift+Y, Alt+Shift+N), or ignore or
  close it and keep the guess, which is then kept for that file when it
  closes. Once answered it fades away; it never takes room, so the table
  doesn't move when it comes or goes. One switch changes it
  any time, and files without titles get column numbers. Files in private
  mode are not asked. Format > Ask about the title row when a file opens
  (also in Options) turns the question off; Format > Ask about the title
  row again (also on the heading and corner right-click menus) brings it
  back for the file open.
  A file opened again keeps the choice you made for it (or had when you
  saved it); a title row added and then closed with Don't save is not
  kept, and a file opened again with another layout is guessed afresh.
  Only a salted fingerprint of the file's path and the choice are kept, on
  this PC, for the 1,000 files used last; nothing is kept for files in
  private mode. Format > Forget this file's title-row choice (also on the
  tab's right-click menu) or Forget remembered title rows clears them.
  Rename a column by double-clicking its heading, right-clicking it, or
  Format > Rename column (a file without titles gets a title row). Data
  check rules that name the column ([first_name]) follow the new name (or
  its number, [#2], when another column has that name too), and undo puts
  both back. A saved pivot layout or view that names a column this file no
  longer has asks before using the column in the same place, and the view's
  rules follow. A rename is a recipe step, so recipes replay it.
- **Copy column names:** Edit > Copy column names (also on the heading and
  corner right-click menus) copies the names of all shown columns, or of
  the whole columns selected, as one row split by tabs, ready to paste into
  a spreadsheet row or another tab: a plain Paste fills one column per
  name, adding columns. Copy column names as a text line (for text files)
  uses the file's own delimiter instead; pasted into a tab here it still
  fills one column per name. Copy with column names (Ctrl+Shift+C, also on
  the cell right-click menu) copies the selection with its columns' names
  on top. Paste as column names (also on the cell right-click menu) makes
  copied names (a row, a line of text, or a list with one name per line)
  the title row of the file open, from the active cell's column (the first
  after Select all), as one undo step; a file without a title row gets one
  (then it is two steps). Names that run past the last column ask before
  columns are added, except in a new, empty file, where the names simply
  become its title row. A line from another program that lands in one
  cell (a comma line from Notepad, say) gets a Split into columns button
  in the status bar.

![The box asking whether the first row holds the column names](docs/screenshots/header-ask.png)
*A file opened the first time asks about its title row; the guess is already applied.*

![Renaming the first_name column after double-clicking its heading](docs/screenshots/rename-column.png)
*Double-click a heading to rename the column.*

- **Copy as a table, and insert copied rows or columns:** Copy (and Copy
  with column names) also puts the cells on the clipboard as a table, so
  pasting into an e-mail, Word or a web page gives a ruled table, not
  text with tabs. Values show as the grid shows them (dates, numbers and
  currency in their display formats; highlights and colour scales don't
  travel). Excel and Google Sheets keep what they get: only plain numbers
  stay numbers (a number such as 12.50 with no display format is text, so
  its zero stays), and every other cell is marked as text, so leading zeros,
  long IDs, 1-2 and values starting with = + - @ arrive as they are (the
  same as pasting the text). The table is left out, and only the text goes
  on the clipboard, for more than 20,000 cells (the message says so), a
  cell longer than 32,767 characters, and any private or encrypted tab;
  untick Options > Editing > Copy also puts a table on the clipboard to
  turn it off. After copying
  whole rows or whole columns, Ctrl+Shift++ (Ctrl++ on keyboards with a
  "+" key of its own, such as German, Nordic and Swiss ones; or Ctrl and
  the number pad's +, or Insert > Copied rows or columns, also on the
  right-click menus)
  puts them in above the selected row, or before the selected column, as
  one Ctrl+Z step, instead of pasting over the cells there. Hidden columns
  inside a copy are left out, with their titles (inserted rows keep those
  columns empty, and a paste of copied rows leaves them as they are). Copied columns
  bring their title (into the title row, only when this file has one; the
  message says when it was left out), width and display format; rows
  inserted into a filtered file show even if the filter would hide them,
  and columns are refused there with why. The values are always what was
  copied; if the file they came from changed or closed since, they go in
  as copied, without its widths and formats, and the message says so.
  Once another program puts something on the clipboard the entry is greyed
  ("the clipboard holds something from another program") and Ctrl+Shift++
  opens the Insert box as before. After a Cut of whole rows or columns,
  the same key moves them here (as Paste does); a cut from another file is
  never moved this way: it is refused with words and stays where it was
  (drag it onto this tab, or Edit > Move selection to another file, to
  move it). Cells from a private or encrypted file go only into another
  private or encrypted one.
  **Windows clipboard history:** copies and cuts of cells or tables from a
  private or encrypted tab are marked so Windows clipboard history (Win+V) and
  cloud clipboard skip them (browser text-box copies inside dialogs and cell
  editors still use the browser clipboard).

  ![Two copied rows pasted into an e-mail as a ruled table: leading zeros and dollar amounts kept as shown](docs/screenshots/copy-as-table.png)

  ![Two whole rows copied (dashed outline) and the right-click menu offering Insert 2 copied rows above](docs/screenshots/insert-copied.png)
- **Save As options** with a live preview: separator, quoting (as is, only
  where needed, every value, text but not numbers), quote character, encoding
  and line breaks.
- **Never lose work:** automatic recovery copies after a crash, a list of
  earlier saves to go back to, Revert, and saves written to a temporary file
  first and then moved into place. Big files get recovery copies too, up to
  4 GB each (12 GB in all). Copies of 250 MB or more are made at most every
  10 minutes. A copy is only made when the drive has room for its estimated
  size plus 5 GB free; if not, the status bar says so.
- **Recovery files:** File > Recovery files (also in the command search and
  Alt+Q) shows every recovery copy and every earlier save in one window, with
  the space they take and the free space on the drive. Each row shows a name,
  the end of its folder, when it was kept, its rows and its size; search by
  name or folder (with the same power search as Open recent, including
  `size:>10mb` and `saved:`), and sort by time, size or name. **Open** brings a copy back
  as a new tab, **Compare** opens a kept copy and what it changed in the file
  on disk (the file is only read, never written), and **Delete** removes
  ticked copies, or **Delete older than** a number of days, after asking and
  saying how many files and how much space. Deleting is permanent (nothing
  goes to the Recycle Bin), and a copy a tab is using right now cannot be
  deleted. Right-click a row for Open, Compare and Delete. **Show folder**
  warns that the copies are not encrypted before it opens File Explorer.
  Leftovers of files in private file mode show as "private file" and can only
  be deleted. The window opens at once and fills in from the small
  description files (up to 10,000 rows); the start-up "Recover unsaved work"
  list has a **Manage** button to it.
- **Outside changes:** when another program saves, deletes or moves an open
  file, a banner under the tabs says so (the app looks when you come back to
  it, switch tabs, and every 20 seconds). **Reload** reads the file again and
  keeps column widths, filter and sort (settings for columns that are gone are
  dropped), asking first if you have unsaved changes. **Compare with disk**
  opens the file as it is now and the differences from what you opened, so
  your unsaved edits stay out of it; Tools > Take changes from a newer file
  brings chosen ones into your tab. **Ignore** hides the banner until the file
  changes again, and "Don't warn for this file" for as long as the tab is open.
  The app never warns about its own saves, and a network share that stops
  answering is left alone without freezing anything. Large files on a local
  drive are locked while open, so other programs cannot change them.

  ![A banner under the tab of a made-up list: changed on disk, with Reload, Compare with disk, Ignore](docs/screenshots/outside-change.png)
- **Big files:** opens files of several gigabytes; every long job shows
  progress and can be stopped.
- **Zipped and gzipped files:** open `voters.csv.gz` or `export.zip` without
  unpacking them first. A zip holding several tables lists them to pick from
  (or open them all, one tab each). Everything is unpacked in memory only, so
  no unpacked copy of the data is left on disk (as with any file, unsaved
  changes are kept in a recovery copy until you save or close; private file
  mode turns that off). A `.gz` file saves back gzipped, fast, using every
  core; a table from a zip opens as a new tab and Save asks where to save
  it (the zip itself is never changed). Sizes are capped, and a file that
  would unpack to hundreds of times its size is refused.
- **Pick up where you left off:** at start, the app offers to reopen the
  files that were open last time, each at the same cell with its hidden
  columns, widths and protected columns. A file changed since opens fresh
  and says so. Only where each file is and how it was laid out are kept,
  never anything from the cells (so filters and highlight rules, which can
  hold names from the file, are not kept either); files in private file mode, encrypted files
  and tabs never saved are not remembered. File > Options sets it to offer
  (the default), reopen without asking, or never remember. The question
  comes only when you start the app on its own: when it starts to open a
  file (a double-click in File Explorer, Open with, a path on the command
  line), it just opens that file and asks nothing; last time's other files
  stay remembered, so the next time you start the app on its own it still
  offers them (a path that is not there counts as a plain start). With
  reopen without asking, last time's other files open too and that file
  stays in front.

### The grid

![The grid in the dark theme with value types shown in colour](docs/screenshots/dark-theme.png)
*Dark theme with a violet accent; numbers show in blue and dates in green (Ctrl+F8).*

- A spreadsheet-style grid that stays smooth at millions of rows, with
  **Excel's usual keyboard shortcuts** (F2, F4 to repeat, Ctrl+arrows,
  Ctrl+Shift+L for filters, Alt menu keys and the rest).
- **The active cell stays put**, as in Excel and Google Sheets: after
  Shift+arrows, Ctrl+Shift+arrows, Shift+click, Shift+Space or Ctrl+Space
  the cell you started from stays active (typing goes there), and a plain
  arrow key then moves on from it. Ctrl+Shift+Down then Down lands one row
  below where you started, not at the bottom.

![A block of cells selected with Shift+arrows; the active cell is still the one it started from](docs/screenshots/active-cell-stays.png)
*Shift+Down three times and Shift+Right twice: Jo, where it started, is still the active cell (R11 C2).*

- **Looks like a spreadsheet:** numbers and dates sit on the right (View >
  Numbers on the right), and Format > Align left, center, right or
  automatically sets any column. Long text spills into the empty cells beside
  it instead of being cut off; Format > Cut off long text keeps a column's text
  inside it, and Wrap text wraps it. View > Column letters adds A, B, C to the
  headings. A small arrow marks the column the rows are sorted by (until the
  sort is undone); with the filter buttons off, pointing at a heading shows an
  arrow that opens the column's menu; pointing at a link shows its address.

![Numbers lined up on the right, and a long note spilling across the empty cells beside it](docs/screenshots/text-spill.png)
*Amounts and dates on the right; a long note in row 4 runs on over the empty cells next to it.*

- **Status bar totals:** select cells and the status bar shows Sum and Count
  side by side (just Count when there are no numbers). Click it to tick
  Average, Min, Max, Numbers, Distinct or Characters as well, or to copy any
  one of them.

![The status bar showing Sum, Average and Count of a selection](docs/screenshots/status-totals.png)
*Some amounts selected (one cell is empty), with Average ticked as well as Sum and Count.*

- **Go To and the name box** take a row ("250"), a row and column ("R250 C3"
  or "250, 3"), Excel's letters ("F250") or a column title with or without a
  row ("city 250"). While a filter is on, rows are found by the numbers shown
  on screen (the whole file's), and the name box shows them too.
- **More Excel and Google Sheets keys:** Shift+F10 or the Menu key opens the
  right-click menu; Ctrl+1 opens Display format; Ctrl+Shift+1, 2, 3, 4 and 5
  show columns as number, time, date, currency or percent (by the key's
  place, so they work on UK and German keyboards too; an AltGr key press is
  never taken for them), and Ctrl+\ removes the format; Ctrl+' starts an edit with the value of the cell above; Ctrl+; and
  Ctrl+Shift+; start an edit with today's date or the time (add to it, or Esc);
  Ctrl+A selects the block of data around the cell first and everything on
  the second press (Ctrl+Shift+* selects the block); Ctrl+Backspace scrolls
  back to the active cell, Shift+Backspace selects just it, and Ctrl+. moves it
  round the corners of the selection; F8 turns on extend mode (arrows grow the
  selection); Alt+PageDown and Alt+PageUp move a screen sideways (when the
  grid follows the cursor it scrolls by whole columns and rows, so the first
  column and row on screen are never cut in half; the mouse wheel and the
  scrollbars still scroll smoothly); Space ticks
  or unticks a tick box; Esc keeps the selection; Alt+/ opens command search
  as well as Alt+Q. Home, End and Ctrl+arrows skip hidden columns, and
  double-clicking the edge of the selection jumps that way like Ctrl+arrow.
- **Right-click menus say how many** ("Insert 3 rows above", "Delete rows
  5–7"). The cell menu also has Edit cell, Pick from a list, Note and flag,
  Hide rows and columns, Show my edits and List of my changes; the column
  menu has Set column width… and Column summary. In every menu, the item
  under the pointer (or picked with the arrow keys) is lightly highlighted.

- Tabs for each open file, frozen rows and columns, insert, delete, move,
  hide, resize and auto-fit columns, hide and show rows (Ctrl+9,
  Ctrl+Shift+9).
- **Row heights:** drag the line under a row number to make that row taller or shorter (14 to 400 pixels); with several rows selected, dragging the line of one sets them all. Double-click the line to fit the row to its wrapped text (rows you can see; scroll to others and fit again). Format > Height of the selected rows… types an exact height, Fit the selected rows to their text and Reset the height of the selected rows do the other two, and the same three are in the row-number right-click menu. Wrapped text fills the row's own height. Ctrl+Z undoes each change in one step. A row you resize keeps its height as rows are inserted, deleted or moved around it (and Undo and Redo keep it on the same data row); inserting and deleting rows while a filter is on or rows are hidden keeps them on their rows too. If rows change in a way the grid cannot follow (a tool that adds or removes rows, or deleting or moving more than 100,000 rows at once while filtered) the heights are cleared with a message and Ctrl+Z brings them back; moving rows while filtered keeps them on their rows too. Sorting leaves each height where it is (the row position), as in Excel. While a filter is on or rows are hidden, each shown row keeps its own height (as in Excel), and the drag, Height of the selected rows, Fit and Reset work on the rows you see; a hidden row keeps its height for when it shows again. Views and "Pick up where you left off" keep row heights, and Excel export writes them (for the shown rows while filtered); PDF and print draw every row at the same height. **Opening an Excel or OpenDocument workbook keeps its row heights:** each row the workbook gives a height of its own (a row set to a fixed height in Excel or LibreOffice) opens at that height, in pixels at 96 per inch (from 14 to 400), as part of opening: Ctrl+Z right after has nothing to undo. The status line says for how many rows; at most 100,000 rows keep one. Heights Excel set by itself (fitting the text), the sheet's default height, a height on the title row while "First row is header" is on (turning it off later leaves that row at the plain height) and a height equal to the plain one are not taken, and rows hidden in the workbook open shown. "Row height of every row (lines)" is still there for the plain height; a row's own height wins over it, and Reset takes the row back to it.

![Rows of different heights: one fitted to its wrapped note, others dragged taller, the rest plain](docs/screenshots/row-heights.png)

- **Select several blocks at once:** Ctrl+click adds a cell, Ctrl+drag adds a block, and Ctrl+click on a column heading or row number adds the whole column or row. Every block is tinted and outlined, and the active cell is the last one you picked. The status bar totals (Sum, Count and the others) cover all blocks, each cell once even where blocks overlap. Shift+click moves the corner of the last block only; a plain click, Esc, or any move that picks a new place (arrow keys, Go To, Find) goes back to one block. Up to 10,000 blocks. What works on several blocks: Delete (one Ctrl+Z puts them all back), Ctrl+Enter to put what you typed into every block, pasting one value into every block, Copy when the blocks line up (all with the same rows, side by side, or all with the same columns, one under the other), alignment, wrap, clip and number formats on the columns they touch, and Undo and Redo. Typing alone writes the active cell only, as in Excel. Find, Replace and the Find row actions search all the blocks (see below), and Enter and Tab walk the blocks in the order you picked them (below). Everything else (sort, fill, insert and delete, cut, pasting more than one value, dragging the blocks and so on) says "That works on one block. Click once to select a single block." and changes nothing; this is built in, so a command added later is safe too.

![Find searching three selected blocks: the matches inside them are lit and the box names the blocks and their cells](docs/screenshots/find-blocks.png)

- **Find in several blocks:** with two or more blocks selected (Ctrl+click), Ctrl+F or Ctrl+H opens Find on "Selection (3 blocks, 33 cells)" and looks in all of them, nowhere else. Find next and Find previous (F3, Shift+F3) go through the matches in reading order, row by row across the blocks (down each column with "By columns"), wrap round, and keep every block selected: the block holding the match becomes the active one. The count, the lit-up matches, Find all and its row actions, Replace (the match you are on) and Replace all work on the same cells; a cell that is in two blocks is searched, counted and replaced once, and one Ctrl+Z undoes a Replace all. "Selected columns" searches the columns the blocks touch. Blocks you pick after Find is open are not searched until you press Ctrl+F again (the box says so); if the rows shown change while Find is open (a filter, hidden rows, a sort, rows added or taken away) the blocks are let go with a message and the whole file is searched. Up to 10,000 blocks. "Replace in column titles", "Replace from a list" and "All open tabs" do not use the blocks.
- **Enter and Tab between blocks:** with several blocks selected, Tab moves along each row of the active block and Enter down each column, then on to the next block in the order you picked them (the first one again after the last), as in Excel; Shift goes back. A cell that is in two blocks is visited in each. All the blocks stay selected.

![Three separate blocks of cells selected with Ctrl+click, all tinted and outlined, with the totals of all of them in the status bar](docs/screenshots/multi-area.png)

- **Selection to a new file:** Tools > Selection to a new tab (or drag the selection onto an empty new tab)
  makes a new untitled file from the selected cells, with no cell limit: the shown rows, the selected shown
  columns and the titles. Rows a filter or hiding leaves out are not copied.
- **Drag cells onto another tab:** select a block, drag its outline onto the tab of another open file and let go: the block is copied there, with its top-left at that tab's selected cell (the file grows if it needs more rows). Hold Shift when you let go to move it instead (copied there first, then cleared here; each file has its own Ctrl+Z, and the message says so). The tab under the pointer is outlined, Esc stops the drag, and you stay on the file you dragged from (a Go to link takes you to the other one). No mouse? Edit > Copy selection to another file / Move selection to another file (or Alt+Q) lists the open files. Cells from a private or encrypted file are never put into a file that is not private; with hidden rows, the copy and the clear skip the same rows. **The other window too:** drag the block out of this window onto a tab of the other window (Move tab to a new window) and let go: the cells go in at that tab's selected cell the same way, Shift moves them, and each window says its half ("Put 4 cells from data.csv …" there; "Copied" or "Moved" here, with a Go to button that brings the other window to the front). A minimised or hidden window is never dropped on, and neither is any part of the other window that lies under this one. The program itself checks privacy and reads and pastes the cells, so they never pass between the windows, and nothing about them is logged. If the other window does not take the cells within 10 seconds (it is busy or not responding), nothing is put there and nothing is cleared here, and the message says so; if this file changed before the other one took them, a move becomes "Copied, not moved" and these cells stay. **Several blocks:** blocks that line up as for Copy (all with the same rows, side by side, or all with the same columns, one under the other) can be dragged by the active block's outline onto another file's tab, in this window or the other one; they go in packed, as Copy and Paste would put them, and Shift clears all of them here in one Ctrl+Z step, or none if any changed. Blocks that don't line up, and several blocks dropped within the same file, are refused with why (as in Excel and Google Sheets). Edit > Copy selection to another file / Move selection to another file list the other window's files too, marked "(other window)": the way to the other window without dragging, or if a drag out of the window does not reach it.
- **Drag whole columns or rows onto another tab:** drag selected column headings (up, onto the tab bar) or row numbers onto another open file's tab. While you drag, the status bar says what will happen and where, for example "Drop to copy 2 columns into March.csv, after its column 3 (state) (Shift: move)", and it changes as you press or let go of Shift.
  - **Columns** are inserted to the right of that file's selected column, with their titles (left out when that file has no title row), their widths and their number or date display formats (Undo there takes those out with the columns). Highlights, colour scales and data checks stay in the file they came from, and the message says so. They carry every row, hidden ones too, and the message counts the hidden rows carried. They are lined up **by position**, and when the two files have different numbers of rows, or either is sorted, the message says so and points to Data › Join for lining them up by a key. A file with a filter on or rows hidden refuses them until every row is shown there, so you can see where the values go. If they are longer, that file grows.
  - **Rows** are inserted below that file's selected row. When both files have the same titles in another order (exactly, or ignoring capitals, none twice), each value goes under its own title; otherwise they go by position, and the message says which. Rows wider than that file ask whether to add the columns or cut the rows. When that file has a filter on or rows hidden, the new rows are shown even if its filter would hide them (as rows typed in are), and the message says so.
  - Refused, with the reason in the status bar: dropping on the file's own tab ("That is this file's tab"), and copying or moving out of a private or encrypted file into one that is not private (make that file private first). Columns are also refused by a file with a filter on or rows hidden, as above.
  - Copy is the default. Hold **Shift** to move, the same as for cells: the copy is made first, and only then is the original taken out, and only if nothing changed here meanwhile. Each file undoes its own half with one Ctrl+Z.
  - Edit › Copy/Move selection to another file (also on the right-click menus of headings and row numbers) does the same from the keyboard. It is greyed, with the reason, when the selection has hidden columns; whole columns and rows go to a file in this window, and several blocks (cells only) must line up.
  - Moving a whole column with a mouse onto another file copies by default (unlike Excel's drag, which moves), so a slip never takes data out of a file.

![A block of cells being dragged from one file onto the tab of another, which is outlined](docs/screenshots/tab-drag.png)
- **A tab in its own window:** right-click a tab (or File menu, or Alt+Q) and
  choose Move tab to a new window to see two files side by side, on two
  screens if you like. The tab keeps its cell, selection, scroll position,
  column widths, frozen panes, filter, sort and split, and the file is not
  read again. Both windows share the open files and their undo history, so
  Ctrl+Z in either window steps the same history. In the new window, Move tab
  back to the main window (the same menus) returns it; closing the new window
  (or its last tab) brings every tab back to the main window with unsaved edits
  intact, even if that window stops responding (the app takes them back itself
  after a few seconds). Closing the main window ends the app and asks first
  about unsaved changes in both windows; if something is edited while the
  question is open, the app asks again instead of losing it. A file you
  double-click in Windows always opens in the main window. Open files in the
  main window, then move the tab: the new window does not open files, does not
  change settings (Options is greyed out there) and does not remember tabs on
  its own; the files it held are remembered as ordinary tabs and reopen in the
  main window next time. Each extra window uses about 250 MB more memory;
  there is one extra window. A window you minimise keeps its tabs.

![Two windows side by side: the main window with one file and a second window holding a tab moved out of it](docs/screenshots/two-windows.png)
- **Drag to move and arrange**, as in Google Sheets: reorder or rearrange
  columns by dragging their selected headings, or rows by their selected
  numbers; drag a selected block of cells by its outline to move it (Ctrl+drag
  copies it, Esc stops a drag). Resize or double-click-fit several selected
  columns at once, click the small arrow beside hidden columns to show them
  again, drag the edges of the top-left corner to freeze rows or columns, and
  drag file tabs into another order (the tab follows the pointer and the
  others slide aside to show where it will land; Esc puts it back;
  Ctrl+Alt+Shift+PageUp/PageDown moves the shown tab from the keyboard). While
  a filter is on or rows are hidden, moving rows (by their numbers or with
  Alt+Shift+Up/Down) moves only the shown rows, gathered in their order next
  to the shown row they were moved past (straight below it moving down,
  straight above it moving up), and every hidden row stays where it is; the status line says when hidden rows
  between them, above them or below them stayed in place. Each move is one undo step, and colour
  scales, highlight rules and checks move with their columns. Help > Mouse
  and drag moves lists them all.
- **Split view** (View > Split top and bottom, Alt+Shift+W, or Split side by
  side): two panes of the same tab, each scrolling on its own, to copy from
  row 3 to row 1,800,000 or compare rows far apart. Drag the bar to resize
  it, or to the edge to close it.

![Split view: rows 1 to 13 above, rows 26 to 37 below](docs/screenshots/split-view.png)
*Two panes of one tab, each scrolled on its own.*
- **Name your tabs.** Tabs made by a tool are named after what made them,
  for example "Pivot – city by party (voters)", "Subtotals (voters)" or
  "Compare voters with voters-2024" (a drill-down tab is named after the
  fields, such as "Rows for one city (voters)", never a value). Double-click a
  tab that is not saved yet (or right-click › Rename, or F2 on it) to give it
  your own name; Save then suggests that name for the file.
- **File tabs** have a right-click menu (Save, Rename, Make a copy of this
  tab, Tab colour, Copy path, Show in File Explorer, move left or right, Close, Close
  other tabs, Close tabs to the right, Close unchanged tabs). Double-click the
  empty part of the tab bar for a new file, and Ctrl+Shift+T opens the last
  closed file again.
- **Duplicate tab** (right-click a tab › Make a copy of this tab, or the File
  menu): an unsaved copy of the
  file as it is now, edits included, in a new tab beside it, called
  "voters.csv (copy)" (then "(copy 2)" and so on). Its sort, filter, hidden
  rows, column widths, formats and the rest of the look come too; its undo
  history starts empty, and Ctrl+S asks where to save it, so the original is
  never written over by mistake. The copy is made in memory (refused, with
  the memory it needs, when there is not enough free) and can be cancelled. A
  copy of a private file is private, and a copy of a tab from an encrypted
  file is private and offers to save encrypted. It is refused while the file
  loads, is busy, or shows an earlier step.
- **Shown cells only and hidden cells only**: right-click a tab (or the File
  menu) › Make a copy of this tab: shown cells only, or hidden cells only.
  Row filters and hand-hidden rows, Filter columns and hand-hidden columns all
  count. Hidden cells only gives one new tab: the hidden rows, the hidden
  columns, or (with both) where they cross; with nothing hidden it copies what
  is shown and says so. The same is there for a selection (Tools › Hidden
  cells in the selection to a new tab, or Copy selection to another file ›
  New file from the hidden cells) and for the clipboard (Edit › Copy hidden
  cells). The column names come along and your tab is not changed.
  Export (file or clipboard), Split into files, Save as a table in a database,
  Save an encrypted copy and Save a share-safe copy have a **Which cells**
  choice: Shown rows, all columns (the default), Shown cells only, or Hidden
  cells only. An encrypted copy of shown or hidden cells never replaces a file
  a tab was opened from, and Save is not changed. A share-safe copy applies
  your choice for each column to the columns that are in it. Several tabs as
  one workbook always takes shown rows, all columns.
- **Tab colour** (right-click a tab › Tab colour…, or File menu): eight
  colours and none, drawn as a thick line under the tab (a line Windows high
  contrast keeps), and said by screen readers ("march.csv, tab colour
  green"). It comes back with the remembered session; a private tab's colour
  is never written down.

  ![File tabs with a green and a blue colour line under them, beside two copies of a made-up file](docs/screenshots/tab-colours.png)
  Ctrl+PageDown and Ctrl+PageUp switch tabs (Ctrl+Shift+PageDown and
  Ctrl+Shift+PageUp too, as in Google Sheets).
- Set column width… types an exact width; AutoFit (or a double-click on a
  column's edge) also measures the first and last 2,000 rows of the file, so
  a long value off screen fits too. Ctrl+Shift+0 shows the hidden columns
  inside the selection (Unhide all columns shows every one).
- Light, dark or system theme with an accent colour, font and font size, zoom.
- Alternating row colours, wrapped text, row height in lines.
- **Display formats** per column (numbers, percent, currency, dates, times,
  dates with times, custom codes, tick boxes) that change only how cells look,
  never the file: copying, saving, export, print, sorting, filtering and the
  cell editor all use the text as it is in the file. Each change is one Ctrl+Z
  step. Format > Write the display format into the cells writes what you see
  into the file instead (one undo step), for every kind. A custom code
  that hides or replaces values (such as `0;0`, which drops the minus sign,
  or `""`) asks first, with a count and an example; Cancel is the default.
  - **Day first or month first:** in a column set to Date (day first),
    `03/12/2026` shows and is written as 3 December; elsewhere it is 12
    March. A date that can only be read the other way round stays as typed,
    on screen and in the file, and the message counts those with an example.
  - **Time** (Ctrl+Shift+2) and **date and time** show a time written as
    `14:30`, `2:30 PM`, `14:30:15` or `2026-03-14T14:30:00Z` in the style you
    pick (2:30 PM, 14:30, with or without seconds). The clock time shows as
    written: a time zone (`Z`, `+05:30`) is not shown and not converted.
    Seconds are cut, never rounded, so 14:30:59.9 shows 14:30:59. A minute
    needs two digits (`1:2` stays as it is). Under a time, a date with no time
    shows as it is; under date and time, a date alone shows the date and a
    time alone the time. Numbers such as Excel's 45000.5 are not read as dates
    or times.
  - **Custom codes** (Format > Custom display code…, or Custom code in Ctrl+1)
    use a part of Excel's code language, with a live preview and starter codes:
    `0` a digit (leading zeros kept: `00000` shows ZIP 1234 as 01234), `#` a
    digit if there is one, `?` a digit or a space; `.` and `,` as in
    `#,##0.00`, and a comma at the end divides by 1,000; `%` times 100; text in
    quotes or after `\`, and `$ - + ( ) : / '` and space as written, so
    `000-000-0000` and `(000) 000-0000` show phone numbers; up to four parts
    split by `;` for positive, negative, zero and text (`@` stands for the
    text); `[Red]`, `[Blue]`, `[Green]`, `[Black]`, `[White]`, `[Yellow]`,
    `[Magenta]` and `[Cyan]` colours; up to two conditions like `[>100]`,
    in the first two parts, read as Excel reads them (checked against Excel:
    a part whose condition holds only below zero shows no minus, the others
    add one, and a number no part takes shows as it is); and `y m d h s
    AM/PM` for dates and times (`m` after `h` or before `s` is minutes).
    Rounding is half away from zero, on the digits as written (0.125 with two
    decimals shows 0.13). A number of more than 15 digits shows as it is. A
    code the app cannot show is refused with the character it stops at:
    locale tags (`[$-409]`), fill (`*`), spacing (`_`), scientific notation
    (`E+`), fractions (`?/?`), elapsed time (`[h]`), number and date parts in
    one part, more than 30 digits on either side of the point, and codes over
    200 characters. Colours are drawn in a shade that reads on the light and
    the dark theme, and not at all in Windows high contrast; a minus sign or
    brackets always say a number is negative, never the colour alone.
    Views keep custom codes; a view file holding a code that cannot be shown
    opens without that column's format.

    ![The display format box with the custom code 000-000-0000 and a preview showing 6155551234 as 615-555-1234](docs/screenshots/custom-code.png)

- **Copy a column's look** (Format > Copy column look, Ctrl+Alt+Shift+C, and
  Paste column look, Ctrl+Alt+Shift+V, also on the column heading's
  right-click menu, and Paste column look on the cell menu once a look is
  copied): gives other columns the display format, alignment, wrapping, "cut
  off long text" and width of the selected ones. One copied column goes onto
  every selected column; several repeat across them in order. It works across
  tabs in the same window. Hidden state, column type, protection, totals,
  highlight rules, colour scales and data checks are not carried, nor any
  cell text. One Ctrl+Z takes the whole paste back; the file does not change.

  ![Phone numbers shown as 615-555-1234, red negative amounts and ZIP codes with leading zeros, with the format brush on](docs/screenshots/format-painter.png)

  The **format brush** on the toolbar copies the selection's look; the next
  columns you pick (a heading click or drag) take it. Double-click the brush
  to keep it on for several picks; Esc or another click turns it off.
- Value types shown in colour (Ctrl+F8), colour scales and data bars.
- **X-ray gremlins** (View > X-ray gremlins, Ctrl+Shift+X): everything "Show
  invisible characters" shows, plus smart quotes, tabs and line breaks inside
  a cell, and **look-alike letters** (a Cyrillic or Greek letter hiding in a
  Latin word, like the Cyrillic "а" in "Smаrt"). Flagged characters glow; the
  cell bar names them ("Cyrillic а (U+0430) inside a Latin word") and the
  status bar says how many cells and columns on the screen have one. A word
  that is all Cyrillic or all Greek, and a hyphenated name like
  "Smith-Иванова", are never flagged: the look-alike check works on one
  unbroken run of letters at a time. Click the status text (or View > X-ray
  report) for the whole file or the selected columns: counts per kind and per
  column, and "Show only these rows". **Sanitize selection** (Edit menu, the cell right-click menu, or
  Clean > Sanitize look-alike characters) fixes the ticked kinds, and its
  preview lists every changed cell, a page at a time, with exact counts and
  how many cells have a look-alike letter fixed; one undo step, and it is
  recorded in recipes. The character table follows the idea of Unicode TR39
  (confusables) and is built in; nothing is logged.
- **What a column holds** (Format > Treat this column as, or right-click a
  heading, or click the small badge in its title): Text, Number, Date (the
  file's date order, day first or month first) or Id. An Id is a code such as
  a ZIP code, account number or phone number: it is never added up, sorted as
  a number, given a colour scale or compared loosely (`007` is not `7`), and
  an Excel export writes it as text. Text columns are the same. Nothing in the
  file changes and the saved bytes are identical; Ctrl+Z puts the type back,
  a saved view keeps it, and the program remembers it for the file next time
  (a fingerprint of the path and the types only, never values; nothing for a
  file in private mode). If the file's columns changed since, the types are
  not applied (one click applies them anyway), and a Number or Date type is
  only put back on a column where most of the first 1,000 rows really read
  that way. Auto (the default) guesses from the cells, as before.

  ![A ZIP column typed Id: the ID badge in its title, and "Text column: count only"](docs/screenshots/column-types.png)
- Ctrl+click opens web and e-mail addresses.
- **Command search** (Alt+Q, the same key as Excel's search box; change it
  under Help > Customize shortcuts): type a few letters or words and every
  matching tool shows at once, with the menu it lives in and a line from this
  page saying what it does. Everyday words work too ("dedupe", "vlookup",
  "trim", "mail merge"), and small typing slips are forgiven. Arrows and Enter
  or a click open the tool; Esc or Alt+Q again closes.
- Custom shortcuts, Ctrl+/ for the list of shortcuts (with a Mouse section:
  every drag and click move), a file browser panel, an activity panel, and a
  start page with recent files. File > Open recent (Ctrl+Shift+O) shows the
  same list at any time: tick two or three files and each opens in its own
  tab, or middle-click files one after another to open each in a new tab
  while the list stays open (middle-clicking a file on the start page works
  the same way). Up and Down move through the list and Enter opens. Files
  that are already open are marked "open" and switched to, never opened
  twice; two files with the same name show enough of their folders to tell
  them apart (2024\Data, 2025\Data), in the list and on their tabs.

- **Recent files**: the app remembers your last 1,000 files. The start page
  and Open recent show the newest 15; type in the search box to find the
  rest by words from the file name or folder, in any order (capitals and
  accents do not matter), and narrow by file type or by when it was last
  opened. Up to 200 matches show at once. Right-click a file (or press the
  Menu key) for Remove from list, tick several and press Remove from list,
  or use File > Clear recent files, which asks first. Only the list changes:
  no file is touched, and Windows' own list of recent files is not changed.
  Opening a file that has been moved or deleted says so and offers to remove
  it. Private and encrypted files are never listed, and what you search for
  is not saved.
- **Power search (Open recent and Recovery files):** the two search boxes
  understand more than words. A **?** button next to each box lists examples.
  Capitals and accents never matter.
  - Words must all be found (`turnout 2024`); `OR` or `|` means either
    (`roster OR ballots`); `NOT` or a dash at the start of a word leaves
    files out (`turnout NOT draft`, `turnout -draft`); brackets group
    (`(roster OR ballots) NOT old`); quotes search an exact phrase
    (`"precinct list"`). `AND`, `OR` and `NOT` work only in capitals: in
    lower case they are ordinary words. A dash inside a word (`2024-05`,
    `a-b.csv`) is just a dash. A search of only `NOT` words means
    everything except those.
  - `*` stands for any run of letters and `?` for one letter (`turn*out`,
    `20?4`). A lone `*` matches everything.
  - Fields: `name:`, `folder:` (the whole folder path), `ext:csv` or
    `ext:csv,tsv`, `opened:` and `saved:` (the same field in both boxes), and
    `size:` (Recovery files only).
  - Dates are in your local time: `opened:2026-12-01` or `opened:12/1/2026`
    means that whole day; `>` is after that day, `<` before it, `>=` and
    `<=` include it; `opened:7d`, `2w` or `3m` (30 days) look back from now
    (`opened:>7d` is within the last 7 days, `opened:<7d` is older). Two
    date words together make a range
    (`opened:>=2026-11-01 opened:<=2026-11-30`). A recent file saved in the
    old format with no opened time never matches a date word.
  - Sizes: `size:>10mb`, `size:<=500kb`, `size:>1gb` (B, KB, MB, GB, 1 KB =
    1,024 bytes, as shown); a bare number is bytes.
  - The file type and "opened" drop-downs still narrow the typed search. With
    nothing typed Open recent shows the newest 15; with anything typed it
    shows up to 200 matches.
  - If a search cannot be read (an unclosed quote or bracket, an unknown
    field, a date or size that is not one, a word like `OR` at the end, more
    than 20 words or 5 brackets inside brackets), a one-line note says why
    and the whole text is searched as plain words, every symbol as typed.
  - Private files never match by name, folder or type: a private leftover
    in Recovery files has only the label "Private file" (and its date and
    size) to find, and private and encrypted files are not in Open recent at
    all. What you type is never logged or saved. Searches are numbered and
    an older answer never replaces a newer one.

![The Open recent list with three files open and two voters.csv files told apart by folder](docs/screenshots/open-recent.png)
*File > Open recent after a few middle-clicks: each opened in its own tab and is marked "open".*

![Dragging the city column by its heading to a new place](docs/screenshots/drag-column.png)
*Dragging "city" by its heading: a see-through band follows the pointer and the bar shows where it will land.*

- **Show invisible characters** (View > Show invisible characters,
  Ctrl+Shift+H): spaces show as a faint `·`, tabs as `→` and line breaks as
  `⏎`; non-breaking, zero-width and other odd spaces show in orange
  (`°`, `¦`), the usual reason two names that look the same won't match.
  Under the cell bar a line says what the cell holds that can't be seen
  ("2 spaces at the end, 1 non-breaking space"). Display only: nothing in the
  file changes.

![Show invisible characters: dots for spaces and an orange mark for a non-breaking space](docs/screenshots/invisible.png)
*Show invisible characters: a double space, a space at the end and a non-breaking space, which the line under the cell bar names.*

- **Protect columns** (right-click a heading > Protect column, or Format >
  Protect column): typing, paste, fill, Replace, Go to special, cleaning
  tools and other changes pass a protected column over, and the status bar
  says how many cells were left as they were; a change of only protected
  cells is refused. Sorting, filtering and renaming still work. A small
  padlock shows in the heading; protection follows the column when columns
  move and is saved with views.

### Sessions

- **Saved sessions**: File > Save session (Ctrl+Alt+Shift+S) keeps the open
  tabs as a small `.ndsession` file you can open again later, on this or
  another PC: which files were open, in what order and which was in front,
  and how each tab looked (column widths, hidden columns, frozen panes, sort,
  filter, highlight rules, data checks, formats, hand-hidden rows, row
  heights, selection and scroll place), the layout you chose in the file
  layout and encoding screens, and which tabs were in a second window. The
  save box is a name and Save (sessions go in Documents\Natendo Sessions);
  File > Save session as… saves under a new name, and "Save somewhere else…"
  under More options uses the system's Save box. An existing name asks before
  it is replaced. File > Open session… (Ctrl+Alt+O) opens one. Saving first asks about files with unsaved changes: **Save the
  files first** (the normal save, so Undo still works afterwards), **Save the
  session anyway** (they reopen as last saved) or Cancel. Under More options
  in the save box: **Leave out filters and rules (layout only)**, for sessions
  you share, and **Update this session when I quit** (tabs you close are left
  out next time). File > Close session stops using it; the tabs stay open, and
  the status bar shows "Session: name" while one is in use.
- **Ask on quit**: quitting with 4 or more tabs open asks "Save these tabs as a session?" (Save session, Don't save, Cancel; with a session in use the button is Update ‘name’). It does not ask when the session in use updates itself at quit or already holds the same files in the same order. Tick "Don't ask again" or turn it off in Options > Private data ("When closing with 4 or more tabs, ask to save a session").
- **Opening a session** always shows its list first, and nothing opens until
  you press Open: each file with its state (changed since, missing, already
  open, encrypted, network), tick boxes to skip some, **Find it…** for a
  missing file, and **Replace open tabs** or **Add to open tabs** when tabs
  are open (remembered). A file unchanged since the save comes back exactly;
  one changed since gets its view by column title and says so (rows hidden by
  hand, row heights and selection are not put back). The zoom and look come
  back only when you tick "Also put back the zoom and look". Esc stops after
  the current tab. A double-clicked, dropped or second-launched `.ndsession`
  file only shows this list.
- **Recent sessions** (File > Recent sessions…, and the Sessions list on the
  start page): the newest 15, with a search over the last 1,000 using the
  same power search as Open recent (words, `OR`, `NOT`, brackets, quotes,
  `*` and `?`, `name:`, `folder:`, `opened:`, `saved:`), plus `has:turnout.csv`
  (a session holding a file of that name) and `tabs:>5`. Click the arrow to
  see a session's files. Enter or a double-click shows its list; right-click
  for Pin to top, Rename, Show in folder and Remove from list; Forget all asks
  first and takes pinned ones too. The list is local only and never reads a
  session file or the network while you browse.
- **What a session keeps and what it does not**: file paths (and the path
  from the session's folder, so a folder of files and its session can move
  together) and settings only, never cell data. Filters, highlight rules and
  data checks keep the text you typed in them unless you tick layout only.
  Private tabs are left out. Encrypted tabs keep their layout only, never a
  password. Network files are never touched until you tick them and press
  Open; device paths are refused. A session from someone else is read as
  data, with its size and tab count capped. It never changes a privacy or
  safety setting; only the zoom, theme and other looks can come back, and
  only if you tick it. Undo history is not in the session file; see Undo
  history kept after closing below.
- **Undo history kept after closing**: when you close a saved file (or quit),
  its undo history is kept, encrypted, for up to 30 days, and comes back when
  the file opens again from a saved session or when the app reopens last
  time's files, so Ctrl+Z still works. It comes back only if the file is
  exactly as the app left it; if another program changed it, the history is
  not used and you are told. It holds earlier values of cells you changed or deleted. Files
  in private file mode and encrypted files keep none. Options > Private data
  turns it off (which deletes what was kept) and has Delete all undo history;
  File > Recovery files lists what is kept, with Delete for each; Clear undo
  history (tab right-click, or Alt+Q) clears one tab's. If the app could not
  keep some at quit, the next start says so.

### Editing

![The first_name column cut (dashed outline) and the right-click menu offering Move what was cut here](docs/screenshots/cut-move.png)
*first_name is cut (dashed outline); right-clicking city offers "Move what was cut here", which puts it before city in one step.*

- **Cut and paste that moves**, as in Excel and Google Sheets: Ctrl+X marks
  whole columns, whole rows or a block of cells with a moving dotted outline and
  changes nothing yet; pick a column (or row, or cell) and Ctrl+V moves them
  there in one undo step. Cut columns go in before the column picked and cut
  rows above the row picked, and the gap they leave closes up, so there is no
  empty column to insert or delete by hand. Esc cancels. The right-click menus
  of cells, row numbers and column headings have Cut, Copy, Paste, Move what
  was cut here and Cancel cut.
- **Go to special** (Edit > Go to special, Ctrl+Shift+G, or right-click a
  cell): pick the blank cells, the cells with numbers or text, the cells that
  differ from the active cell's column in each row ("row differences"), the
  cells changed since the file was opened or saved, or the cells that fail a
  data check, in the selection or the whole table. Then light them up (and go
  to the first), fill them all with one value ("fill every blank in these
  three columns with UNKNOWN"), or clear them, in one undo step.

![Go to special picking the blank cells of the selection to fill them with UNKNOWN](docs/screenshots/go-to-special.png)
*Go to special: every blank cell in the selection gets UNKNOWN, as one undo step.*

- **Formulas in cells**: type `=B2*C2`, `=SUM(C2:C40)`, `=SUM(C:C)` or
  `=[Price]*[Qty]` in a cell and press Enter; the formula runs once and the
  cell keeps the result (a CSV file holds values, not formulas). Columns go
  by letter and rows by the number in the row heading. Select a block and
  press Ctrl+Enter to fill the formula into every cell, with references
  moving row by row as in a spreadsheet (`$C$2` stays put, so
  `=SUM($C$2:C2)` fills a running total); a long fill shows its progress and
  can be cancelled. Ranges go inside SUM, AVERAGE, MIN, MAX, COUNT or COUNTA,
  and are worked out at once (a million cells in a blink). F2 and the cell
  bar show the formula again until the cell changes. A formula that doesn't
  work is refused with the reason; start with an apostrophe (`'=`) to keep
  text that begins with "=". While you type, a helper suggests functions
  (Tab puts one in) and shows how the one you are in is used.

![Typing a formula in a cell: the helper suggests AVERAGE and shows how ROUND is used](docs/screenshots/cell-formula.png)
*A formula in a cell: AVERAGE is suggested (Tab puts it in) and the line above says how ROUND is used.*

- **Tidy column titles** (Format > Tidy column titles, or right-click a
  heading): trim and collapse spaces, one case style (Title Case,
  lower_with_underscores, UPPER, lower), remove odd characters, and make
  repeated titles unique (Phone, Phone 2) and empty ones named. A preview
  lists every title that changes; data check rules follow the new names; one
  undo step, and a recipe step.
- **Sorting with rows hidden**: while a filter is on or rows are hidden, Sort,
  the quick A to Z and Z to A commands and **Put failing rows first** order the
  shown rows among their own places, and hidden rows stay where they are. Tick
  **Sort all rows, including hidden ones** to move every row. A tool that
  changes hidden rows anyway (Split column, Merge columns, Split name, Extract)
  says how many before and after it runs, and one that adds a column for the
  shown rows says how many are left empty. Recipes saved by earlier versions
  still act on every row.
- **Which rows edits act on**: while rows are hidden, a dotted line in the row
  numbers marks each place they are missing (point at it for how many; click it
  to show rows hidden by hand), and the status bar says how many rows edits act
  on. It turns amber while an open screen includes hidden rows.
  ![A made-up member list with rows 4 to 6 hidden: a dotted line under row 3 in the row numbers, and the status bar saying edits act on 13 shown rows (3 hidden, untouched)](docs/screenshots/hidden-rows-marked.png)
- **Paste into filtered rows**: while a filter is on or rows are hidden,
  Paste, Paste Special, fill, Ctrl+Enter, Delete and Copy work on the rows you
  can see, and hidden rows are left as they were (the status line says how
  many). A paste taller than the rows showing from there down asks first:
  fill the shown rows and stop, add the rest as new rows at the end, or
  cancel. No choice ever writes over a hidden row. Hidden columns are passed
  over the same way: a paste skips them, clear and fill leave them alone, and
  Copy leaves them out, so a hidden ID or birth date column never reaches the
  clipboard.

![The question when pasting 5 rows with only 3 rows showing: fill the shown rows and stop, add the rest at the end, or cancel](docs/screenshots/paste-taller-than-filter.png)
*Pasting more rows than are showing asks first, with the real numbers.*

- Edit in the cell or in a larger, multi-line edit box; a cell bar with a
  "Go to" box. Enter in the cell bar puts the value in and moves down, as in
  Excel's formula bar (Ctrl+Enter puts it into every selected cell).
- **Where Enter goes:** File > Options > Editing chooses down, right, up,
  left or stay put after Enter (Shift+Enter goes the other way).
- **Typing moves like Excel:** after typing in a cell, an arrow key keeps
  what you typed and moves on (F2, or a double-click, edits inside the text
  instead, and F2 switches between the two). Enter and Tab move through a
  selected block without losing it, wrapping at its edges, and Tab, Tab,
  Enter goes to the next row in the column you started from.

![A block of cells selected; Enter moved the active cell down inside it](docs/screenshots/enter-in-block.png)
*Typing into a selected block: Enter moves to the next cell of the block, which stays selected.*

- **Insert and delete cells** as in Excel: Ctrl+Plus or Ctrl+Minus on part
  of a row asks whether to shift the other cells (right or down when
  inserting, left or up when deleting) or take the entire rows or columns;
  whole rows or columns selected go straight away. The cell right-click menu
  has Insert cells… and Delete cells… too.

![The Delete box offering Shift cells left, Shift cells up, Entire rows and Entire columns, with a warning under Shift cells up](docs/screenshots/delete-cells.png)
*Ctrl+Minus on two rows of two columns, with Shift cells up picked: the box warns that values move into other rows.*

- **Clear or fill big selections:** Delete clears and Ctrl+Enter fills a
  selection of up to 5 million cells, or whole columns of any length, as one
  undo step with a progress bar; whole columns down to the last row (with no
  filter on) clear at once however many rows there are, and List of my
  changes shows them as cleared.
- **Copy and paste like Excel:** Copy and Cut mark the cells with a moving
  dotted outline ("marching ants"), drawn just outside the cells so it stands
  apart from the selection. It stays until Esc, typing in a cell (or F2 or a
  double-click), another copy or cut, the paste of a cut, or any other change.
  While it shows, the copy can be pasted again and again: a paste of your own
  copy keeps the outline (unless the paste adds rows; Undo clears it). With
  Windows' animation effects turned off the outline stays still, and in high
  contrast it uses your system colours. The outline is drawn on its own
  layer, so it never slows the grid. A copied block pasted into a
  bigger selection that it fits a whole number of times repeats to fill it
  (two cells into ten, a 2×2 block into 4×4).

  ![Cell x2 copied: a dotted outline runs just outside the cell, around the green selection frame](docs/screenshots/copy-outline.png)
- **Paste values (Ctrl+Shift+V)**, the key Excel and Google Sheets use for
  pasting values only, pastes into the grid exactly as Ctrl+V does: a paste
  here is always plain values (no formats or formulas come with it), with the
  same questions for a tall paste, hidden rows and columns, and a cut waiting
  to move. In a text box (Find, a filter, a dialog, the cell bar) it is that
  box's own paste, and no cell changes.
- Fill handle, fill series, Ctrl+Enter to fill a whole selection, Paste
  Special (values only, swap rows and columns), special characters. Dragging
  the fill handle back inside the selection clears the cells it passes over.
  The fill handle follows your custom orders too (Data > Custom sort >
  Manage custom orders): from one cell only an order ticked "Fill handle
  follows this order from one cell" (typed orders of up to 100 values are
  ticked to start with); two or more cells that step evenly along a typed
  order follow it. An order made from cells is followed only when ticked
  ("Fill handle follows this order"), so dragging names copies them.
  The status line names the order used; Ctrl while dragging copies instead.
- **Type-ahead suggestions** from the column's own values, **pick lists**
  (Alt+Down) of the values already in a column, as Excel's "Pick from
  drop-down list" (columns with a list check offer their list instead; View >
  List arrows on every cell shows its arrow on each cell), a calendar pop-up
  for dates, spell check.

![Alt+Down on a city: a list of the cities already in the column](docs/screenshots/pick-values.png)
*Alt+Down in the city column lists the cities already in it; arrows and Enter pick one.*
- Undo and redo for everything, including big jobs on millions of rows,
  in the order you did things: edits and every tool, sorts, **filters**
  (Filter, Show duplicates, show rows with problems or notes, Clear filter),
  hiding rows and columns, column widths and AutoFit, display formats and
  wrapping, row height, highlight rules, colour scales, banding, the group
  line and data checks. Applying a saved view is one step. A deleted column
  comes back with its width. Filters
  and the look of the table do not count as unsaved changes. Undo and Redo
  select the cells that changed and say what was undone or redone ("Undid
  typing in R9 C3", "Undid “Paste”").
- One-row-per-page form view.
- **List of my changes** (Edit menu): every cell that differs from the saved
  file (was / now), rows and columns added, deleted or moved; click to jump
  there, or save the list as a report. View > Show my edits marks changed
  cells.
- **Notes and coloured flags on rows** (Shift+F2). They are kept in a small
  file beside the table, so the table itself never changes, and they follow
  their rows through sorts, filters and newer copies of the file. Filter to
  rows with a note or one flag colour. Notes belong to a row, not to one cell
  (a CSV file has no place for cell notes).
- Every dialog answers Enter with its main button and Esc with Cancel.
- Read-only lock for a file you only want to look at.

### Find, sort and filter

![The filter menu on the City column, listing each city with its count](docs/screenshots/filter.png)
*Filter by value: every city with how many rows it has, plus sorting and conditions.*

- Find and replace with plain text, wildcards or patterns (regular
  expressions); next change, largest and smallest jumps. With several cells
  selected, Find and Replace keep to that block (Find next moves inside it and
  Replace all changes only it), as in Excel. The Search in box names the
  block (for example "Selection A3:C7"); select another block and press
  Ctrl+F or Ctrl+H again to search that one.
- **Whole word, ignore accents and special characters** in Find: "Ann" can
  find "Ann Lee" but not "Annette", "Jose" can find "José", and with `	 
`
  ticked a tab or line break can be found or put in by Replace. Hidden
  columns are skipped unless "Include hidden" is ticked. Alt+C, Alt+W, Alt+R
  and Alt+L switch match case, whole word, regular expression and selection
  while the find bar has focus.
- **Match count and matches lit up**: as you type, the find bar says how many
  cells match ("3 of 1,204" once you are on one) and every match on screen is
  lit up in the grid.
- **Find all list** (Alt+Enter) of up to 10,000 matches with arrow keys and
  Enter, matches per column ("Last name: 812") to show one column at a time,
  and order by row or by column. Line breaks and tabs show as ⏎ and →.
- **Replace all preview of every change**, a page at a time, with what is
  taken out and put in marked inside each cell (Ctrl+Alt+Enter); a regular
  expression replacement that names a group the pattern lacks (`$2`, or
  `$1a` for `${1}a`) is caught before anything changes.
- **Ghost diff: see the replacement before you press Replace all.** As soon as
  the Replace box has text, the cells on screen that Replace all would change
  show their new text in green (on a tall row the old text sits above it, struck
  out; point at a cell to read both in full). It uses the very same routine as
  Replace all, so the cells and the new text are exactly what the replace would
  make, and every Find option counts: the selection, several blocks, a column,
  hidden rows and columns and protected columns. The Find bar says "Would change
  18 of the cells you can see; Replace all would change about… cells" and gives
  the exact figure when the whole-file count (which stops the moment you type
  again) has finished. Changes you untick in the Replace all preview stay plain.
  It is display only, and it is off while a change runs on the file; turn it off
  with Find > Show changes in the grid (also on the cell menu while Find is open).
![Cells Replace all would change show their new text in green while the replacement is typed](docs/screenshots/ghost-diff.png)
*Lisbon becomes Porto: the cells on screen show it before anything changes.*
- **Right-click a cell to find its value**: Find this value, Replace this
  value, or Find all like this in the column.
- **Filter by formula** (Data > Filter by formula, or right-click a heading):
  show only the rows where an expression is TRUE, like
  `AND([Total] > 100, ISBLANK([Notes]))` or `IN([State], "TN", "GA")`. The
  first results show as you type; it works on the rows already shown, so it
  narrows a filter, and Data > Clear filter shows every row again.

![Filter by formula: the rows where Price is over 2, with the first results](docs/screenshots/filter-formula.png)
*Filter by formula: TRUE rows stay shown.*
- **Find blanks, special characters, column titles and notes**: pick "Blank
  cells" to find empty cells; Special… puts in characters that are hard to
  type or see (a non-breaking space, a zero-width space, curly quotes, any
  digit or letter in a regular expression); "Column titles" searches the
  first row too, and replacing there renames the column so views and checks
  follow; "In row notes" searches the notes on rows. In a regular
  expression's replacement, `\U$1` and `\L$1` change case until `\E`, and
  `\u$1` makes just the first letter a capital.
- **Search all open tabs or chosen columns**: Search in "All open tabs" finds
  in every open file at once (each match says its tab) and Replace all shows
  every tab's part before changing anything, one undo step per tab.
  "Columns…" picks columns by name, with Select all and Unselect all. While
  the find bar is open the status bar shows "Find: 1,204".
- **Act on the rows Find all found**: show only those rows, copy them to a
  new tab, flag them with a coloured note flag, or delete them (it asks
  first, and Ctrl+Z puts them back).
- **Replace from a list** (Find › Replace from a list…, or "From a list…" in
  the find bar): paste two columns (what to find, what to put instead) or
  take them from two columns of another open tab, up to 100,000 pairs.
  Whole cells only (fast, for codes like TN → Tennessee) or text inside
  cells, where the longest match wins. Every pair applies at once, so "A to
  B" and "B to C" never chain, and you see what changes before anything
  does.
- **Untick changes and show changed rows**: in the Replace all preview, untick
  any change to leave that cell as it is. After Replace all, "Show changed
  rows" shows only the rows that changed.
- **Find numbers, dates and similar spellings by value**: "Numbers by value"
  finds `5` as 5, 5.00 or $5 (not 15), and takes ranges and comparisons
  (`10..20`, `>5`, `<=100`); "Dates by value" finds `1/5/2024` as 2024-01-05
  or Jan 5 2024, with ranges such as `1/1/2024..3/31/2024` (tick Day first
  for day-first dates); "Similar
  spelling" finds whole cells a letter or two apart ("Jon Smyth" finds "John
  Smith"), case, accents and punctuation aside (one or two letters must
  match exactly; blank cells never match). Replace puts the replacement
  in the whole cell.
- **Preserve case, hidden rows and search by columns**: with Preserve case,
  replacing "smith" with "jones" turns SMITH into JONES and Smith into Jones.
  "Include hidden" also counts, lists and replaces in rows a filter or you
  hid (Find next stays on shown rows), and the Replace all preview says how
  many hidden cells change. "By columns" makes Find next go down each column
  before moving right.
- **Copy the list and saved searches**: Copy list puts Find all's matches
  (row, column, cell) on the clipboard as tab-separated text (after the
  privacy check). Saved ▾ keeps a search, its replacement and its options by
  name on this computer, until you delete it.
- **Find tips and recent searches**: the ? button lists wildcard and pattern
  examples and the keys; Up and Down in the boxes bring back earlier searches,
  kept only until the app closes (Clear search history forgets them).

![The find bar: "1 of 142,857" next to the search, every match on screen lit up in yellow](docs/screenshots/find-count.png)
*Find counts as you type and lights up every match on screen.*

![Find all: matches per column as buttons and a list of matches to move through with the arrow keys](docs/screenshots/find-all-list.png)
*Find all: matches per column, and a list to move through with the arrow keys.*

![Replace all preview: every change a page at a time, with the added text marked in green](docs/screenshots/find-replace-preview.png)
*Replace all shows every change first, with what it adds and removes marked in each cell.*

![Find all with buttons for the rows it found: show only these, copy to a new tab, flag, delete](docs/screenshots/find-row-actions.png)
*Find all can show only the rows with a match, copy them to a new tab, flag them or delete them.*

![Replace from a list: pasted pairs, whole cells only, and a preview of the two cells that change](docs/screenshots/replace-from-list.png)
*Replace from a list: many pairs at once, shown before anything changes.*

![Numbers by value: 10..21 finds 15 and 20.5 in the amount column](docs/screenshots/find-numbers.png)
*Numbers by value: a range finds every amount in it, however it is written.*

![Similar spelling: Jon Smyth finds John Smith and Jon Smyth](docs/screenshots/find-similar.png)
*Similar spelling finds names a letter or two apart.*
- **Search a whole folder** of table files (Ctrl+Shift+F), including Excel and
  JSON files and subfolders; click a hit to open that file at that cell.
- Sort by several columns, numbers and dates in the right order, natural text
  order, by length, by last word, or in your own custom order. Flip or shuffle
  rows. Sort the columns themselves by their titles. Custom orders: Low,
  Medium, High, weekdays and months are built in; add your own in the Sort
  dialog (Compare as > New custom order…), or make one from a column's values
  with Data > New custom order from the selected cells (shown cells only, row
  by row, each value once; from a private file it warns that the values are
  kept in the app's settings). Manage custom orders… renames, edits, reorders
  and deletes them (up to 60); a sort level keeps its order through a rename or
  move. A recipe or saved view that sorts by a custom order holds its values.
- Quick filter, a filter builder for more complex rules, and largest or
  smallest N (rows or percent).
- **Filter columns:** a dropdown that works like the row filter, from the ▼
  button in the grid's top-left corner (also Data > Filter columns…, a column
  heading's right-click menu and command search). The **Columns** tab lists
  every column with a tick box (ticked means showing) and, on the right, how
  many shown rows have something in it. Columns with the same name show their
  letter, "City (C)". Search by name or letter; with a search, OK keeps only
  the ticked matches. **(Select all)**, **Untick empty** and **Untick
  one-value columns** tick or untick many at once. Over 2,000 columns, the
  first 2,000 are listed and a search finds the rest. The **Condition** tab
  takes one or two of the row filter's conditions and looks at the column
  **name** (the letter when there is no title row), at **any value** in the
  column, or at **every value** (rows showing now, title row left out; empty
  cells count for "every value"). Nothing in the file changes.
  The status bar then says "Columns filtered: 12 of 40" (click it to open the
  dropdown again), with **Clear**, and **Run again** after a condition (it
  does not re-run by itself). Clear shows only what the column filter hid:
  columns you hid yourself are marked "hidden" in the list and stay hidden
  unless you tick them. Hiding is **not an Undo step** (Ctrl+Z skips it) and
  recipes do not keep it; a saved view keeps whatever is hidden when it is
  saved. Filtered columns are hidden columns: Copy leaves them out and
  **Delete hidden columns** removes them along with the ones you hid.
- **Saved views:** filters, column layout, highlight rules and checks saved
  under a name and applied to other files (columns are matched by title; one
  not found is offered from the same place, and the view asks first).
- Find duplicate rows, and remove them keeping the first, last, newest,
  oldest or most complete copy, filling blanks from the other copies.
- **Column lists start empty:** wherever you tick columns (duplicates, merge
  rows, subtotals, joins, group figures, charts and the rest), nothing is
  ticked until you choose, and Select all / Unselect all tick or clear them
  all at once.

![Remove duplicates with Select all and Unselect all above the column list](docs/screenshots/select-all-columns.png)
*Select all ticks every column; Unselect all clears them.*


### Seeing what is in the data

![A bar chart counting customers on each plan, in the side panel](docs/screenshots/chart.png)
*Count of values on the Plan column, drawn in the side panel.*

- **Summary of each column:** type, count, blanks, distinct values, smallest,
  largest, average, total and the most common values.
- **Counts tab** (Data > Count values in a new tab, Alt+Shift+F, or
  right-click a heading): every value of a column, or of several columns
  together, with its count and percent, most common first, as a tab of its
  own you can sort, filter and save. Double-click a line (or press Enter) to
  show its rows in the original tab.

![A counts tab: each party with its count and percent](docs/screenshots/counts-tab.png)
*Counting the party column: D, R, I and blanks, with their share.*
- **Column profile** (Data > Column profile, or right-click a heading): what a
  column holds at a glance. The shapes of its values (`99999` 98%,
  `99999-9999` 1.5%, with digits as 9 and letters as A), a small chart of its
  numbers, dates or lengths, the shortest and longest values, and odd ones:
  rare shapes and numbers far from the rest. Click any line to show its rows.

![The column profile of a ZIP column: two shapes, one of them rare](docs/screenshots/column-profile.png)
*The zip column's profile: almost every value is five digits; the odd ones are a click away.*
- **Filter panel** (View > Filter panel, Alt+Shift+L): a card per column with
  each value and its count, or a chart of the numbers or dates (click a bar,
  or type a From and To range). Counts update as you pick: each card shows what picking in it
  would leave, given the picks on the other cards, as in a shop's search
  filters. Every pick is a normal filter, so Undo and Data > Clear filter
  work as usual. On a column where nearly every value differs (an ID or a
  phone number) the card lists only what you search for, so every pick
  stays quick.

![The filter panel with cards for party and precinct](docs/screenshots/filter-panel.png)
*Picking D on the party card: the precinct card's counts follow.*
- **Filter chips** (View > Filter chips, on at first): while a filter is on,
  a bar above the grid shows one chip per column rule, and one chip per tool
  that showed rows (Show duplicates, Show only rows with problems, Filter by
  formula, a pattern, gaps, ragged rows and the others). Click a chip to
  switch it off and on, × to take it out. Its right-click menu (or Shift+F10)
  can invert it ("not"), edit its rule, rename it (F2), show a formula's
  error rows, or run its tool again. Match all or Match any says how the
  chips join; Invert all shows the rows they hide. The bar counts the rows
  shown and says when every chip is off or no row matches. A tool's chip
  keeps the rows it picked: it never shows a row that was hidden when it was
  made, and after an edit it is marked as made before your last edit (Run
  again reads the table again). Each change is one undo step and changes no
  data. Switching a chip reads only that rule, so it stays quick on big files.

  ![The filter chips bar: a party rule, a town rule and the duplicates a tool found, with Match all and the row count](docs/screenshots/filter-chips.png)
- **Column insights** (View > Column insights, off at first): a thin strip
  under each heading with how full the column is, how many different values
  it holds and a tiny chart (the spread of its numbers, or its most common
  values). On a big file it reads a sample from the start, middle and end, so
  it never slows anything down. Click a strip for the column profile.

![The column insight strip under four headings](docs/screenshots/column-insights.png)
*voter_id is all different, party is 90% filled with 3 values, zip has 32.*
- **Pattern pill** (in the column insight strip): when one shape makes up at
  least 90% of a column's filled cells and some cells differ, the strip shows it,
  like `~99.4% 999-9999 · 0.6% differ` (9 stands for a digit, A for a letter;
  the `~` means the share is from the sample). Click the "0.6% differ" part and
  the table is filtered to the rows that break the pattern (blank cells left out;
  right-click the pill for "and blank ones"); the filter reads every row shown
  now, not the sample, so it is exact, and with a filter already on it narrows
  that filter ("within the current filter"). Click the shape, or right-click the
  pill, for Show rows that match, Show rows that break the pattern, and Copy
  pattern; the same commands are in Alt+Q. Like any filter, "Filtered ✕" shows
  every row again. The pill appears only when it fits beside the figures (a
  column about 260 pixels wide or more) and goes away the moment the data
  changes, until the strip is worked out again.

![The joined column's strip with the pattern pill: 99.4% 9999-99-99 and 0.6% differ](docs/screenshots/pattern-pill.png)
*Thirty cells of the joined column say n/a: the pill shows the date shape and the share that differs.*
- **Quick totals** of the selection (sum, average, count, numbers, smallest,
  largest, different values, characters), with one click to copy a total.
- **Totals row** (View > Totals row, or right-click a cell): a row pinned
  under the table with one total for every column over the rows shown, so a
  filter or hidden rows change it at once. Click a total to choose Sum,
  Average, Count, Count blank, Minimum, Maximum or None; right-click copies
  one total or all of them as a row. A column starts as a Sum only when nearly
  all its filled cells are numbers; columns of IDs, ZIP codes, phone numbers,
  precincts and the like (by their title, by the shape of their values, or set
  as Text or Id) start as a Count; a title that names an amount or a count
  (Votes, Total, Amount) is added even when every value has five digits or
  more, unless values start with a zero. Sums are compensated, accurate to about 15
  digits. The row is only on screen: it is never saved into the file,
  exported or printed, and copying all totals leaves out hidden columns. The
  choices are kept with saved views.

  ![The totals row under a filtered made-up voter list: IDs and ZIP codes counted, votes added](docs/screenshots/totals-row.png)
- **AutoSum (Alt+=)**, as in Excel: turns on the totals row with Sum under
  the selected columns that hold numbers (every selected area). A column set
  as Number gets Sum straight away; a column set as Text, Id or Date, or one
  with no numbers in it, keeps its count and the status bar says so. Nothing
  is read again for this: the column's type, or the totals row's own count,
  decides. Press it again to hide the row, unless a chosen column shows
  something else (Average, say), which it sets to Sum instead. Right-click a
  column heading › Sum this column in the totals row does it for one column.
  Excel types =SUM into a cell; this app writes values, not formulas, so the
  totals row is the honest equivalent and nothing goes into the file.

  ![AutoSum: the totals row with Sum under the made-up amount and votes columns](docs/screenshots/autosum.png)
- Charts (line, bar, pie, counts), subtotals and groups, highlight rules.
- **Compare two open files**, by a key column or by whole rows: what was
  added, removed and changed (a diff of the two files).
- **Find gaps in a sequence** (Data > Find gaps in a sequence, or right-click
  a column or cell): which numbers or IDs are missing from a column, such as
  `INV-00123`. Missing numbers are listed as ranges, never one line each, with
  repeated numbers, rows out of order (checked in file order), blanks and rows
  of a different shape counted. Audit each prefix on its own, split by up to
  two columns, type a start or end, then show the rows next to each gap, copy
  the list, or open it as a tab and save it as CSV. Shown rows only. **Dates**
  are audited by day, business day (Monday to Friday, no holidays), week, month
  or every so many days; a date with a time counts on its day. Dates that could
  be read two ways are never guessed (set the column's date order to read
  them), two-digit years are counted, and dates on a weekend or between steps
  are listed, never rounded. Row numbers are places in the file, counting the title line
  as 1 and a record that spans several lines once; they follow the file as last
  saved, so rows you add get a file number after Save (until then they are
  "added by hand"). With more than 10,000 different shapes the rest count as a
  different shape, and the report says to pick the digit run.
  ![Gap audit: missing invoice numbers listed as ranges](docs/screenshots/gaps.png)
- **Compare lists** (Data > Compare lists, or right-click a tab or column
  heading): pick 2 to 5 open tabs, say whether each has a title row, and pick
  the key column or columns of each. Every
  combination is counted exactly (in A only, in A and B but not C, and so on)
  with its distinct keys and its rows in each list; blank keys are counted
  apart. One set of rules for all lists: ignore capitals, trim spaces, and the
  loose keys of Join. Open any slice as a tab (all columns of the list you
  pick, or just the keys), copy the counts, or save them as CSV. Once any list
  is edited, sorted or filtered, you run it again. A slice involving a private
  tab is private.
  ![Compare lists: three lists of made-up voters, counted slice by slice](docs/screenshots/compare-lists.png)
- **Find relationships** (Data > Find relationships, or right-click a column
  heading): pick up to 40 columns and see which settle which (ZIP -> State
  holds in 99.7% of rows), which pairs are one to one, and which are blank
  together. Only rows whose first value appears twice or more count, and each
  line says how many that is; a pair that holds only because a column is mostly
  one value is set aside. Big tables are scanned from a sample and the best 25
  lines counted again over every row. The time limit covers
  the search for pairs, not that final exact count. Show the exceptions filters to the rows
  that break a line. Values are compared exactly, so TN and tn differ: clean
  first if capitals should not count. Make this a check turns a line into a
  data check that marks the rows breaking it (a "Same for each value of
  another column" rule; both ways for one to one; a row rule for blank
  together), runs it and says how many rows break it.
  ![Find relationships: ZIP settles State, with its exceptions](docs/screenshots/relations.png)
- **Compare two columns** (Data > Compare two columns, or right-click a
  heading): for each row, are the two cells the same, different, or filled in
  only one? Light up the rows that differ, show only them, or add a column
  saying Same, Different, Only in first or Only in second. Case, extra spaces
  and numbers of equal value (5, 5.00, $5) count as the same unless you say
  otherwise. "Did the mailing address change from the residence address?"
  in one step.

![Compare two columns: the mailing and residence addresses with a result column](docs/screenshots/compare-columns.png)
*Comparing mail_address with res_address: the added column says which rows differ.*
- **Random and audit samples** (Tools > Random sample): a number or a
  percent of the rows, or every nth row, into a new tab. For an audit, draw
  from each group of a column ("10 ballots per precinct"), with a seed
  number shown and kept: the same seed draws the same rows of the same table
  again, so anyone can check the sample. A record opens beside it with the
  seed, the method (a published one, so others can reproduce it), the file's
  SHA-256 fingerprint (left out, with the reason, when the tab has unsaved
  changes or another program changed the file since it was opened) and the
  rows in and taken per group. A Row column gives
  each row's number in the table. The method, to draw the same sample with
  any tool: number a group's rows 0 up in table order (all shown rows when
  there are no groups); seed SplitMix64 with the seed, or for a group with
  the seed XOR the FNV-1a 64-bit hash of the group's value (its UTF-8
  bytes); for each draw i, take the next 64-bit number z and swap row i with
  row i + floor(z × (n − i) / 2^64); the first k rows are the sample.

![The record of an audit sample: seed, method and rows taken per precinct](docs/screenshots/sample-record.png)
*Two rows from each precinct with seed 2024: the record beside the sample.*
- **Value editor:** every value in a column with its count; rename or merge
  values, group look-alikes ("Main St" / "Main Street"), or apply a
  translation list. The Look-alikes choice **Abbreviations and full names**
  groups St / Street (the last word of a value only, so "St Louis" stays),
  NY / New York and the other states and territories, and USA / U.S.A. /
  United States (a whole cell only), each group led by its full form. Where
  most of the column is not states, groups made only by a state code (OK,
  OR, IN) or a country code are listed apart as "Maybe states or countries"
  and are never put in the list all at once.
- **Merge values by dragging:** in the value editor, drag a value (by its
  grip) onto another and it becomes that value; tick several (Shift+click
  for a run) to drag them together. The chip shows how many values and
  cells; Esc cancels a drag. Without a mouse: tick values, then Merge into…
  (Ctrl+M) and pick or type the value they become. Undo merge (Ctrl+Z in the
  list) steps back one merge at a time; nothing changes in the file until
  Change, which is one undo step.
- **Value dictionaries:** Save as dictionary keeps the merges as a small
  file (.ndmap) in the app's Dictionaries folder, or anywhere you choose;
  Load puts a dictionary's merges in the list (where you had merged a value
  differently, yours is kept and listed), and Show only values not in the
  dictionary lists what is new since last time, to drag into place. A
  dictionary from a private or encrypted file asks before it is saved, and is
  never saved by itself. Files with a value merged two ways, a chain (A to B
  and B to C) or a circle are refused with what to fix. A recipe keeps its
  pairs in itself, so it never needs the dictionary file.

  ![Edit values with a dictionary loaded: one value being dragged onto another, and the values not in the dictionary](docs/screenshots/value-dictionary.png)
- **Explode cells:** Data > Explode cells (also in the column heading's
  right-click menu) takes a column whose cells pack several fields and
  spreads them out: a JSON object such as `{"plan":"gold","seats":3}`
  becomes one column per key (`details.plan`, `details.seats`), with nested
  objects flattened with dots down to the depth you choose; key=value pairs
  such as `a=1;b=2` work the same way. A list (a JSON list, or items with a
  separator such as `vip|beta`) becomes one row per item (the other cells
  repeated, optionally with the whole cell kept in an added column), one
  column per position, or one flag column per distinct item marked where
  present. The dialog says what the column looks like ("JSON objects (97 of
  100 sampled)", or "mixed" when it is not sure), lists the keys with how
  often each is used (the 1,000 most common when there are more), shows the
  first 20 rows before and after (a missing key, a JSON null and an empty
  text are told apart), and says how many columns or rows it adds. Text is
  never changed on the way: `1.50` stays `1.50`. Cells that do not parse
  stay exactly as they are, are counted, and Show those rows filters to
  them. Columns are made for every row, hidden ones too; one row per item
  acts on shown rows only. One undo step. A recipe keeps the keys you ticked,
  so next month's file gets the same columns; a key that is new then is
  named in the run report (or added, if you ticked that).

  ![Explode cells with JSON objects: the keys with counts, the preview of the first rows before and after, and the cells that did not parse](docs/screenshots/explode-cells.png)
- **Group look-alikes by sound or spelling:** Data > Group look-alike values
  by sound or spelling (also in the column heading's right-click menu, or
  the Look-alikes choice in the value editor) finds names that sound alike
  (Smith, Smyth, Smythe; Catherine, Kathryn) or are spelled almost alike
  (Jonson, Johnson), or either. Each group shows its values with counts,
  suggests the most common one (the properly capitalised form wins a tie),
  and lets you pick another, or untick a value to leave it alone; Put in list
  adds the group to the value editor's list of changes (Put all groups in
  the list says how many groups and values it will add, and asks first),
  which is applied as one undo step on the shown rows. Groups are only
  suggestions: look them over. It looks only at the distinct values, so it is
  quick on a million rows; the 100,000 most common values are looked at.
  What it will not join: two values that look like two names of similar
  size (both seen 20 or more times, or the rarer seen 3 or more times and at
  least a quarter as often as the other: Michael 13 and Michelle 10 are two
  people, while Smith 19 and Smyth 2, or Philip 29,871 and Phillip 4, are one
  name and a typo), values that differ only in digits, sounds under 3
  consonant sounds ("Moore", "Mary"), values under 3 letters, and values that
  start with another sound (Garcia and Karisha, Jean and Sean, Zack and
  Sack, Allen and Ellen; Catherine and Kathryn, Philip and Fillip and
  George and Jorge, known respellings of the first sound, do join). Names
  written with the same letters (case, spaces, accents) are always one name.
  Spelling groups need 4 to 32 letters; one slip (a letter changed, added,
  left out, or two neighbours swapped counts as one)
  is allowed for values of 4 to 7 letters, two for longer ones. A group is
  the most common value and what is near it, so a chain of near-misses does
  not merge unrelated names. A nickname method (Bob, Robert) is not included.
  Nothing leaves your PC.

![Group look-alikes by sound in the value editor](docs/screenshots/lookalikes.png)
*Smith, Smyth and Smythe sound alike; each group suggests its most common value.*

### Checking data

- **Ambiguous dates** (Data menu or the right-click menu, **Check dates in this
  column**): the dates that could be read two ways, such as `03/04/2026`, turn
  amber with a corner mark, a note says what the column tells about its order
  (dates only month-first, only day-first, mixed, or nothing at all), and a pill
  in the status bar counts them and steps through them. Eight-digit values count
  as dates only in a column that is mostly dates and whose title does not say it
  holds IDs or numbers. Checking changes nothing in the file.

  **Review and convert dates** (Data menu, right-click menu, or **Review…** in
  the pill) counts the whole column and writes the dates as `2026-04-25`. You
  choose what happens to the ambiguous ones: leave them, read them all month
  first or day first, or type each one (the first 500 are listed). When the
  column gives no clue about the order, nothing is picked for you. Eight-digit
  values and two-digit years change only when ticked. A preview shows how many
  cells change and how many stay as typed. The conversion, with the cells you
  typed yourself, is one undo step; a recorded recipe says what it does with
  ambiguous dates, and running it reports how many it left.

  ![The date review screen: the choices for ambiguous dates and a preview](docs/screenshots/date-review.png)

  ![The date radar: two dates that can be read two ways lit amber with a corner mark](docs/screenshots/date-radar.png)
- **Shifted and ragged rows:** when a file has rows with a different number of
  fields than most (a stray comma in a name, a line broken in two), a note says
  how many and what the usual number is; **Review** shows only those rows.
  Data menu, command search and the row right-click menu show all of them, only
  the short ones or only the long ones, and Go to special picks them. Editing a
  cell never adds empty fields to a short row: it keeps its own width until you
  give it a value past its end. After columns are added, removed or moved,
  saving writes every row at the same width, so the commands are greyed until
  that change is undone.
  ![A made-up visits file whose rows have 3 fields: a bar says 2 rows have a different number of fields than most (usual: 3), with Review and Repair; row 4 is one field short and row 6 has an extra field](docs/screenshots/shifted-rows.png)
- **Repair bar** (Data menu or the right-click menu on a ragged row, **Repair
  this row**, or **Repair…** on the note): the row's text as it is in the file,
  its fields with a mark between each two, and what the row will be. Click marks
  to join fields (the file's separator stays in the cell), join the row with the
  next or the previous row of the file with a space, a line break or nothing
  between (the previous one for a line broken inside its last field), or read a
  stray quote mark as ordinary text. A warning says when a row's note is matched
  on a column the repair changes. Each repair is one undo step; Up and Down
  walk the ragged rows. The text shown is cut at 64 KB, and nothing about it is
  stored. After a join, when other rows have the same number of fields, **Fix
  all like this** lists them (hidden ones are counted; the first 20 can be
  unticked) and joins the same fields in all, in one undo step, after an
  automatic checkpoint; recipes record only the counts and places, and run only
  on files with the same usual number of fields. Which rows you unticked is not
  recorded (the step says how many): running it fixes every row of that width,
  and says how many it changed. When the extra column is then
  empty and untitled, **Remove the empty last column** takes it away.

  ![The repair bar: a name with an unescaped comma, two fields marked to be joined](docs/screenshots/repair-bar.png)
- **Report notes** (lines above and below the table that are not rows of it: a
  report's title, its date, a total line): right-click the row that holds the
  column titles › **Headers start here** sets the rows above it aside and makes
  that row the header, in one undo step. Select the last rows › **Set aside rows
  as footer notes** does the same below the table. When a file opens with title
  lines above its column titles, the title-row bar offers **Headers start at row
  N**. Only the first or last rows of the file can be set aside, and not while
  rows are hidden or filtered; while a sort is on, the menu says which rows of
  the file are its first or last rows. Saving writes the notes back where they
  were: the lines above, the table, then the lines below, whatever the sort. A
  row you did not edit keeps its exact bytes; an edited one is written in the
  file's separator, quoting and line break. **View › Report notes** (the Notes
  tab of the side panel) shows them read-only with Copy, lists `Label: value`
  lines as report info, has the switch **Save report notes with the file**
  (turning it off asks first and loses nothing) and **Put back into the table**
  (one undo step; lines with another number of fields come back as ragged
  rows). Recovery copies and checkpoints keep them. A recipe records only how
  many rows were set aside, never their text; its dry run lists the lines, and
  it stops when a row to set aside has more fields than the title row. Export,
  Append, Join and Combine use only the table and say that the notes are not
  included. When a file opens with a total line among its last 5 rows (its
  first filled cell is Total, Grand total, Subtotal or Sum, and it has a
  number), a bar says so and whether the rows above add up to it, naming any
  column that does not, with both figures. **Set aside** keeps it below the
  table; **Delete** is offered only when the numbers add up; **Keep** leaves it.
  Nothing happens without a click, each is one undo step, the bar is not shown
  while rows are hidden, and it asks once per file per session (Data › **Look
  for a total row at the end** asks again).

  ![The Report notes panel: a report title and date set aside above the table, a total line below](docs/screenshots/report-notes.png)
- **Data checks** per column or row: required, number (with limits, whole
  numbers), date (with limits), length, from a list, pattern, no repeats, or
  your own expression. Cells that fail are marked; show only the rows with
  problems. Checks are saved with views and can run from the command line.
- **No repeats across several columns:** a "No repeats" rule can also be unique
  together with up to 7 more columns (Also unique together with, in the Data
  checks dialog), so first name + last name + date of birth may not repeat
  while each alone may. Two rows are repeats only when every key column
  matches; a row blank in all of them passes. A repeated row marks every key
  cell. Select the columns and use Data > No repeats across these columns
  together (also on the column right-click menu) to make one in a step.
- **Values that must exist in another file:** a "Value must exist in another
  file" rule checks each value against a column of another open file (a
  precinct code must be on the precinct list), or of the same file (a manager
  ID must be an ID). Choose whether case matters, spaces at the ends count and
  blank cells are fine. The other file is read once (its rows shown now; rows
  hidden there by a filter are not read and are counted) and kept while it is
  unchanged; the results say when it has changed since. When the file is not
  open, or two open files have that name, the rule does not run and says so,
  and Show only rows with problems, Sort, the check column, Go To Special and
  F7 wait until it can run instead of looking clean. Data > Check that values
  exist in another file (also on the column right-click menu) starts one.
- **Same for each value of another column:** a data check that rows with the
  same value in one column (Precinct) have the same value in this one (Ward).
  It is counted as Find relationships counts a line: values compared with the
  spaces at the ends left out, blank cells pass, and among the rows shown (in
  the order shown) with one Precinct, the commonest Ward is right (a tie goes
  to the one met first) and every other Ward is a problem. The problem list
  says what it was compared with ("W3; most rows with 12 have W2"). A table
  with more than 4,000,000 different pairs of the two values does not run the
  rule and says so. Rules files holding it are saved as version 3, which older
  releases turn away; other rules files are written as before.
- **Table checks:** rules about the table as a whole, run with the other rules
  by Run checks and Check now, over the rows shown: how many rows there are
  (exactly, at least, at most), as many rows as another open file, no blank
  cell in a column, how many different values a column holds, and totals
  that must add up, written as a formula over whole-column figures such as
  `SUM([Early]) + SUM([Election day]) = SUM([Total])` or `MAX([Age]) <= 120`
  (SUM, COUNT, COUNTA, COUNTBLANK, DISTINCT, MIN, MAX and AVERAGE, each of one
  column; a `]` in a title is written twice, as in `[Votes]]]`). An `=` or `<>`
  compares within a tolerance you pick: an amount (half a cent, 0.005, unless
  you change it) or a percent of the larger figure (a percent of 0 is 0, so a
  relative tolerance allows no difference when both figures are 0 or one is). Each shows passed or
  failed with what the table has and what was wanted; one whose other file is
  not open does not run and says so. Data > Table checks (also on the column
  right-click menu) opens them; they are kept with the tab and in the rules
  file beside the table (Keep these rules with the file), not in views.
- **Rules with names, a wavy underline and Jump to next problem:** the Data
  checks dialog takes several rules per column, each with an optional name
  ("5-digit ZIP"), ready-made rules for the column you are in (5 digits, no
  spaces at the start or end, a real date written YYYY-MM-DD, whole number, one
  of a list, no repeats, not blank) and **Suggest rules from this data**, a list
  with a tick on each rule and the reason ("all 1,200 values are written
  999-9999"), added only when you click. A rule is only suggested when it would
  pass at least 99% of the values it looked at. **F7** goes to the next cell
  that breaks a rule, **Shift+F7** to the previous one, in the order the table
  is shown, wrapping round ("back at the top"); problems in hidden columns are
  passed over and counted in the message. The status bar names the rule the
  active cell breaks, says "3 rules, 412 problems" for the last full check
  ("(not current)" once the data changed) and has a **Check now** button; hover
  a marked cell to read the rule. View > Show problems as picks a red fill (the
  default), a wavy underline, or both. **Keep these rules with the file**
  writes a small `voters.csv.ndchecks` file beside the table (only the names,
  patterns and lists you typed, never cells; not for private or encrypted files
  or a read-only folder); when the file opens again the rules load and the
  status bar says so. A rules file found beside a file is shown but never run
  until you click Check now (so a file someone else sent cannot start a long
  run, and its rules can be removed with Forget these rules).
  **Forget these rules** clears them. On the pattern pill, **Check this
  pattern** turns the column's shape into a rule.

![Cells that break the rules have a wavy red underline; the status bar names the rule](docs/screenshots/rule-underline.png)
*A real-date rule on joined and a not-blank rule on first_name: F7 stops on each problem.*
- **Compare two files by key** (Tools > Compare with another open file, leave
  "Compare whole rows" unticked): tick the key columns (an ID, or a name and a
  birth date); rows are paired by key and columns by their **titles**, so a
  re-sorted file, or one with columns in another order, compares the same.
  **Choose another file…** opens the second file as a tab right there. Before
  the result it warns about keys that appear more than once (it names the
  first ones and pairs them in order), rows with an empty key (never paired
  with each other), and columns that are only in one file (or moved). The
  result opens as a new tab: Change (changed, added, removed), the row numbers
  in both files (each file's own, counting its title row), every column of both files, and "What changed" (`city:
  Lisbon → Osaka`). The same colours mark the differences in the first file,
  the second file and the result: amber cells for changed values, green rows
  that are only in the second file, red rows that are not in it. **Alt+F7**
  jumps to the next difference and **Alt+Shift+F7** to the previous one;
  **Clear** (or Data > Clear the differences) takes the colours off. The
  colours are found again from each row's key whenever the rows are drawn, so
  they stay on the right people after a sort, a filter or hiding rows; edit
  one of the tabs and they say "out of date: compare again". Up to 1,000,000
  differing rows are listed (the counts are always exact). Comparing a tab
  with itself gives all rows the same. The result of a private file is private.
- **Save changes as a patch** (Data > Save changes as a patch, or right-click one of the compared tabs): writes what changed from the
  first file to the second, found by the key columns, as a `.ndpatch` file.
  **A patch contains your data** (old and new values, and whole added and
  removed rows), so the screen offers to protect it with a phrase every time,
  ticked when a table is private or came from an encrypted file. Every row
  counts, hidden ones too. Each key must be there once in each table, and a
  column only one table has stops the patch unless you tick to leave such
  columns out. A patch is **tamper-evident, not signed**: its checksum catches
  damage and edits, but not someone who rewrites the checksum too.
- **Apply a patch** (Data > Apply a patch): a dry run first shows what would
  change and what would be left alone, and the list can be saved as CSV. A
  value changes only if it still holds the patch's old value; one that already
  holds the new value counts as applied, and anything else is a conflict and
  stays. A row is removed only if it still equals the removed row, and added
  only if its key is not there. Keys follow the patch's own capitals and spaces
  rules. Columns are found by title; columns the patch does not know are not
  compared, and added rows get them blank. Protected columns are left alone.
  Apply is one undo step, refused if the table changed since the dry run.
  Applying a protected or private patch turns private file mode on for the
  tab. Patches are never written on their own, logged or put into recipes.
- **File contracts** (Data > Make a contract from this file): for a file you
  get again and again (a monthly voter list, a weekly export), say once what
  it should look like: its columns in order, other titles a column may come
  under, each column's type, the tab's data checks, the values a column may
  hold (ticked by you; none to begin with), each column's share of blank
  cells and, if you like, the row count expected. A contract is recognised by
  a file-name pattern (`voters_*.csv`), by the same column titles (at least
  80% of them), or both. When a file like it opens, a bar above the table
  says what differs ("Looks like Monthly voters: 1 renamed column, 2 new
  values in party, blanks in phone up 14 points"); the check runs after the
  file is open, never blocks, and any edit stops it (Check again). **Review**
  lists renamed (a single unknown column where a known one was is "probably
  renamed", never a guess between two), missing, new and moved columns, cells
  not of their type, broken rules, new values, blank shares that moved more
  than 5 points (you can change that) and the row count; each count shows its
  rows as a filter chip. **Fix what I can** renames the columns to the
  contract's titles, puts them in its order (new columns at the end), sets its
  types and adds its checks, all one Ctrl+Z; it never changes a value or
  deletes a column. Accept these new values, Update the baseline and Add this
  title as an alias change the contract and save it only when pressed. Data >
  File contracts lists them (change or rename, delete, export, import, check
  this tab against one). Contracts live in the app's data folder and are
  written only when you save one. **A contract keeps** titles, types, blank
  shares, its checks and the allowed values you ticked, and those are values
  from the file: a column that looks like personal data asks first. A
  contract is never made or changed from a private tab or one opened from an
  encrypted file, and such a tab is never checked by itself. Limits: at most
  500 allowed values a column (200 columns), 20 other titles a column, a 4 MB
  contract file; a rule that names a column the file does not have is listed
  as not run. `natendo-cli drift` checks a file from the command line.
  ![A new month's file of made-up voters: a bar says it looks like the Monthly voters contract, with a renamed, a new and a moved column, and a Review button](docs/screenshots/contract-banner.png)
- **Check fields with patterns:** one simple screen with a pattern box next to
  each column and ready-made patterns (e-mail, ZIP, phone, web address,
  letters, digits). Then show the rows that fail or pass, put failing rows
  first, or add a column saying `OK` or what failed.
- **Clean-up suggestions:** spots extra spaces, mixed case, stray characters
  and similar problems and offers a one-click fix.

### Import and export

- **Open:** Excel (`.xlsx`) and LibreOffice (`.ods`) sheets, JSON, XML, HTML
  tables, Markdown tables, fixed-width files (`.prn`, `.fwf`, and `.txt`/`.dat`
  files detected as fixed-width automatically open with a ruler you can click
  or type column positions into; column edges are guessed from space gaps,
  letter/number boundaries, embedded dates and packed numeric fields, and
  **Ctrl+S** saves edits back in the exact same fixed-width layout, keeping
  untouched rows byte-for-byte, matching each column's padding style, and
  refusing edits wider than the column), and log files (by a line pattern
  with presets; stack traces join the line above). From a file or from the
  clipboard, with a preview.
  A converted table has every column on every row (short rows are filled out
  with empty cells); a delimited file you open and save keeps its rows as they are. All-empty rows at the
  end of a spreadsheet are not kept; all-empty records in JSON and XML are.
- **Numbers stay exactly as written:** a whole number of more than 15 digits
  in an Excel or LibreOffice sheet (an account or ID number) is kept in full
  instead of being rounded to the 15 digits a spreadsheet shows; JSON numbers
  such as `1.50` or `12345678901234567890123` come in as the text they are
  written with; and a number a sheet shows with leading zeros (`00123`,
  `000-00-0000`) is brought in as the number, with one checkbox on the import
  screen to write it padded as the sheet shows it (the answer is remembered
  per file, never for a file in private mode, and only as yes or no). A
  number the file itself stored with fewer digits (exponent form, or a
  fraction rounded to 15 digits) cannot be restored; the line under the
  options and in the status bar says how many of each, with column names and
  counts only, never cell values. A SQLite column declared NUMERIC or DECIMAL
  holds binary numbers, so a `1.50` was already `1.5` inside the database;
  text columns come through exactly. In an `.ods` sheet a number is padded
  only when the result is the same text the file shows for that cell.

  ![The import screen: long numbers kept exactly, one question about leading zeros](docs/screenshots/import-exact.png)
- **SQLite:** open a table or view from a SQLite database (read-only), or
  save the table into a new or existing database.
- **Shapefile attribute tables:** open a `.dbf` file (dBase III, IV or 7, or
  Visual FoxPro), or a shapefile's `.shp`, `.shx`, `.prj` or `.cpg`, which
  opens the `.dbf` beside it; the shapes are not shown. The import screen
  picks the text encoding (from the `.cpg` file, the table's own code, or a
  guess), says which of those it used, and lets you change it. A record number
  column, **FID**, counted from 0 as GIS programs number shapes (or from 1, or
  left out), lets you join your edits back to the shapes. Records marked as
  deleted are left out unless you ask for them. Numbers come through as the
  text in the file, memo text is read from the `.dbt` file, and the `.dbf`
  itself is never written: edit here, export a CSV, and join it on FID in your
  GIS program.

  ![The import screen of a made-up .dbf: why it opened, the encoding and the rule that chose it, the record number column](docs/screenshots/import-dbf.png)
- **GeoPackage:** open a `.gpkg` file to pick one of its layers or attribute
  tables. Shapes (geometry columns) are not read; a note names the ones left
  out. The file is only read, and nothing is created beside it.
- **JSON Lines** (`.jsonl`, `.ndjson`): open them (one record per line, read
  as it streams) and export to them, the format web tools and databases use
  for logs and records.
- **Save JSON back to its file:** a `.jsonl`, `.ndjson` or `.json` file of
  records opened from Import saves back to that file with Ctrl+S, in its own
  format. Records you did not change come back the same: the same keys and
  values, numbers exactly as written (`1.50` and 20-digit IDs are not
  rounded, nested ones too), `true`/`false`, `null`, empty text and missing
  keys as they were, nested objects and arrays still nested, and the file's
  line endings, indent and byte-order mark. An edited value keeps its kind
  when it still fits (a number column takes a plain JSON number, so `012`,
  `1,234` or `NaN` are written as text, and the status line counts them).
  The first save with a newly blank cell asks once per file whether to leave
  the key out (the default), write `""` or write `null`. Save As offers JSON
  Lines and JSON (over several lines or one) beside delimited text; from a CSV
  tab every value is written as text. A save stops if another program changed
  the file, and goes through a temporary file like every save. Limits: keys
  are written in column order, blank lines between records and escapes such
  as `\u00e9` are not kept (a line or paragraph separator, U+2028 or U+2029,
  inside a string is written as it is: valid JSON, though some JavaScript
  readers stumble on it), and a file whose record has the same key twice,
  or whose records sit inside an object, can only be saved as another file
  (Save says why).
- **Export:** Excel, JSON, JSON Lines, XML, HTML, Markdown, fixed width, PDF, SQL
  statements (standard SQL, MySQL, or SQL Server/Access style) or a template
  of your own; to a file or the clipboard, with a preview. Markdown output
  is plain text only: HTML, links and styling marks in a cell are escaped
  (`<` becomes `&lt;`, `*` becomes `\*`), and Markdown import reads them back.
- **Excel files made for Excel users:** a bold title row that stays in view,
  with filter buttons; columns as wide as their values (or as you set them on
  screen); dates, money and percents as real Excel values with their formats;
  IDs, ZIP codes and phone numbers kept as text, so leading zeros stay and
  Excel shows no "number stored as text" warnings. No author or other
  personal details go in the file.
- **More rows than Excel holds:** a table longer than an Excel sheet
  (1,048,575 rows under the titles) is cut into parts, each with the title
  row, as separate files ("voters (1 of 10).xlsx") or as sheets of one
  workbook; the choice is remembered. Choose your own rows per part too.
  Part files already in the folder are replaced only after you say so, and
  nothing in the folder changes if the export fails or is cancelled.
- **Several open tabs as one workbook:** tick the tabs; each goes on a sheet
  named after it, with its own column widths. Private tabs, tabs from an
  encrypted file and audit records start unticked.

![Exporting to Excel: made for Excel users, in four parts as separate files](docs/screenshots/excel-export.png)
*A table cut into parts of 10 rows, each part a file of its own with the title row.*
- **Split one file into many** (by a column's value or a row count) and
  **combine many files into one**, matching columns by title or by position.
  By title, no column is lost when a file repeats a title: the repeats pair in
  order as `Note`, `Note (2)`.
- **Combine with a column map:** combining by title first shows how the
  files' columns line up (only their first rows are read for it): one row per
  combined column, one drop-down per file, a preview of each file's first rows
  as they will land, and the columns that go nowhere. Titles that are probably
  one column (`Cust_ID`, `cust id`, `CustID`, or `CustomerID` in about the same
  place) are suggested with a few values from each side, and merged only when
  you choose (titles whose numbers differ never are: `Address Line 1` and
  `Address Line 2`, `Votes 2023` and `Vote 2024`). **Reset to automatic** goes back to plain Combine by
  title. **Save map** writes a `.ndcombine` file of column titles only (no
  folder, file name or value) for next month's files, and **Use a saved map**
  fits it to new files, asking where it cannot decide. Before combining, each
  file is checked again: if it changed since it was picked, or has a row wider
  than its first rows showed, nothing is combined and the map is shown again.
- **Append** the rows of another file.
- **CSV export safety** (File > Options, or command search): a spreadsheet
  can run a CSV cell that starts with `=`, `+`, `-` or `@` as a formula. With
  the setting on (it is, to start with), the list of changes, the report of
  what changed since a checkpoint and the share-safe copy put one apostrophe
  in front of such a cell, so Excel shows it as text (`'=1+1`); plain numbers
  such as `-5`, `+1.5` or `-1,234.50` stay as they are, and the message says
  how many cells were changed. Split into files has its own tick, off to start
  with. A file read back into this app or another program keeps the
  apostrophe, which is why saving your own file never adds one. Excel files
  are not affected: their cells are written as text, never as formulas.
- **Encrypted copies** (`.ndenc`): a password-protected copy that opens only
  in this app, straight into memory, never to disk.

### Joining two lists

<p align="center"><img src="docs/screenshots/join.png" width="520" alt="The Join screen bringing Customer ID, Plan and Monthly spend into a sign-up list by e-mail, with a live preview"></p>

*The Join screen: bring a customer number, plan and spend into a sign-up list by e-mail, loosely matched, with a live preview of every row.*

Bring in columns from another file or tab by a shared key, with a live
preview:

- Add new columns, or **update existing ones** (overwrite, or fill blanks only).
- Keep every row, **only matched rows, or only unmatched rows**; check rows
  against a list of keys pasted in or from another tab.
- **Repeated keys:** take the first, last, every match, all in one cell, a
  count, sum, smallest or largest.
- **Loose keys:** ignore leading zeros, punctuation and `1.0` versus `1`.
- **Nearest key:** the nearest smaller or larger key, for tiers, bands and
  date periods.
- Text for rows not found, where new columns go, and a prefix for their names.
- `LOOKUP` inside computed columns, and `natendo-cli join` for scripts.
- **Put the result in a new tab:** tick the columns you want from this file and
  from the other (each list has a search box, Select all and Unselect all). The
  new tab holds this file's ticked columns, then the other's; a name both have
  is kept apart as "City (other)", and the order is shown before you press
  Join. Neither file changes. A join into a new tab adds columns only (it does
  not overwrite, fill blanks, or add rows only the other file has). When this
  file has no header row and the other file does, an optional checkbox lets you
  add a header row to the new tab using "Column N" and the brought-in column
  names.

**Put the result in a new tab** is also on Append, Remove duplicates, Merge
rows, Split into rows, Explode cells, Choose and order columns and Run a
recipe. It is off unless ticked. The command works on the same rows as it would
in place (filtered and hidden rows included in the new tab), the tab you started
from is not touched, and the new tab is unsaved with nothing to undo. It is
private when any file it came from is. Cancel, an error or nothing to do leaves
no extra tab, and it is refused, in plain words, when memory is too low.

### Matching people and addresses

![The Match people screen listing scored pairs between two lists](docs/screenshots/match-people.png)
*Matching a sign-up list against the customer list: Leonard is paired with Leo, Myles with Miles, typos and capitals are forgiven. Tick the pairs to keep.*

- **Match people** across two lists, or find **near-duplicates** in one list,
  even when names are written differently: nicknames (Bill / William),
  initials, word order, titles, accents and typing slips; dates in any layout
  (with day and month swapped counting partly); ZIPs, phones and IDs by their
  digits. Jr, Sr, II and III are kept apart. Each pair gets a score; review
  them best first and accept each one, or every pair above a score.
- **Golden records** (Match people with the table itself, accept pairs, then
  **Merge accepted into golden records**): a new table with one row for each
  person, and your table unchanged. Choose per column how the value is picked:
  the main row's, first or last non-blank, longest, most common, from the
  newest or oldest date, all different values joined (exact text, so `Tag` and
  `tag` are both kept), or an exact sum, smallest or largest. A blank never
  replaces a value unless you tick that a newer blank does. On equal dates the
  first row in the table wins; if any date in a cluster can be read two ways or
  not at all, the first value is kept. That, and a value that is not an exact
  number (money signs and exponents included), is **highlighted in the
  preview**. The main row of a cluster is the one with the most accepted pairs;
  the others were each accepted with it, so a chain of look-alikes never pulls
  in a stranger. A row paired into two clusters, a cluster over the size limit,
  and every other paired row that ends up merged nowhere are **listed for you
  to review**. Clusters joined through the main row only are marked, and
  **Only merge clusters where every pair was accepted** (off to start) leaves
  them for review too. Match people lists one pair for each later row, so with
  that ticked only clusters of two rows merge. `Merged_IDs` (the main row
  first, then in the table's order) and `Merged_Count` say what became what.
  The names come from your ID column, else `row N`, the line in the file with
  the title row counted as row 1; `Merged_IDs` is only as sensitive as the ID
  column you choose, and an ID that itself holds `; ` reads ambiguously there.
  Hidden rows are not matched and are kept as they are. The folded rows can
  open in a second tab. Refused if the table changed since the match.
- **Street range lookup:** find the precinct, district or ward for each
  address from a street index of house number ranges, with odd and even sides
  and ZIP or city to tell same-named streets apart. `North Main Street`,
  `N. Main St., Apt 4` and `N MAIN ST` all count as the same street. A note
  column explains any address it could not place.
- **Take changes from a newer file:** pairs rows by key columns and lists
  every changed cell, new row and missing row; tick which to take, and they
  go in as one undo step.

### Reshaping tables

- Split and merge columns and rows, unpivot, column to a table, columns to
  one column. (Pivot tables have their own section below.)
- **Smarter split:** at the last separator, at any of several, at fixed
  positions, or between letters and digits.
- **Extract** a number, e-mail, ZIP, phone number, text in brackets, words or
  a unit into a new column.
- **Choose and order columns:** keep, delete, reorder and rename in one step.
- **Computed columns** with Excel-like expressions (values saved as text),
  with a helper that suggests functions and columns as you type. Date
  functions (AGE, DATEDIF, EDATE, EOMONTH, NETWORKDAYS, WEEKNUM, DATEVALUE),
  text functions (TEXT, TEXTBEFORE, TEXTAFTER, SPLITPART, PADLEFT, CLEAN,
  COUNTCHAR), choices (SWITCH, CHOOSE, IN, BETWEEN), counts (COUNT, COUNTA)
  and the rows around (PREV and NEXT: the value in the row above or below as
  shown, for a change from the last row or a running check). While rows are
  hidden a new computed column fills the shown rows only, unless you tick **Also
  fill the hidden rows** (then PREV and NEXT read the rows above and below in
  the file).
- **Change a column with a formula** (Data > Change column with a formula, or
  right-click a heading): rewrite a column in place, like `UPPER([Name])` or
  `PADLEFT([ZIP], 5)`, with the first results shown first; one undo step.
  Only shown rows change, and a cell where the formula gives an error keeps
  its value (the count is shown).
- **Build a column without a formula:** from a template, or from if-then rules.
- **Group figures** in a new column: count, sum, average, smallest, largest,
  first, last, rank, running count, percent of group.
- Remove blank rows and columns, delete hidden rows and columns, blank rows
  between groups, a line at each change. Delete hidden rows includes rows a
  filter hides; the title row always stays. It asks first, and one undo puts
  the rows back.
- Fill blank cells (from above, below, or a text), count repeats, blank out
  repeats.
- **Fill down by group**: Fill blank cells can stop at group edges, at rows
  where a chosen column (an ID, say) is blank and at blank rows (every cell
  empty, hidden columns included), so a label never bleeds into spacer rows
  or the next group. Before Run the dialog counts how many cells it will fill
  and how many the stops leave blank; afterwards those are marked amber (F7
  visits them, Esc or Ctrl+Z takes the marks away). A recipe finds the
  stopping column by its title.

  ![Fill blank cells stopped at a subtotal row, a blank row and a row with no ID; the cells left blank are marked amber](docs/screenshots/fill-stops.png)
- **Stop fill at subtotal**: the fill can also stop at total rows (the first
  filled cell, looked for in the first 16 columns as the total-row bar does,
  says Total, Subtotal, Grand total or Sum, with a number in the row;
  a person called Total is not one), whose own text is never carried on.

### Pivot tables

![The pivot table builder: Region and Rep in Rows, Product in Columns, a sum of Amount in dollars and a distinct count of orders, filtered to 2026](docs/screenshots/pivot-builder.png)
*Sales by region, rep and product for 2026, built by dragging fields. North is collapsed; double-clicking a number lists the orders behind it.*

- **Pivot table builder:** drag fields into Rows, Columns, Values and Filters
  (or click R, C, Σ or F next to a field) and the result updates as you go,
  like Excel. On a big file a quick preview from the first 200,000 rows shows
  first, clearly marked, then the full result.
- **Count or add up any combination:** as many row, column and value fields as
  you like. Count (cells not blank, every row, numbers only, blanks), distinct
  count (different values; like row items, "Ann" and "ann " count once
  unless case or spaces are set to matter), sum, average, smallest, largest, median, standard
  deviation, variance, product, first, last, or a list of the values. Number
  columns start as Sum and text columns as Count.
- **Group dates and numbers:** years, quarters, months, year and month, days,
  days of the week, hours, or number ranges of any size.
- **Filter and sort items:** tick the items to use, add report filters, filter
  by label (begins with, contains, between...) or by value (more than,
  between...), keep the top or bottom N, and sort by name or by any value.
  Totals leave filtered-out items out.
- **Totals and show values as:** grand totals and subtotals on or off, on the
  group's row or on a Total row below; show values as a % of the grand,
  column, row or parent total, running total, difference from the previous
  item, rank or index; decimals, 1,000 separators, currency signs.
- **Expand, collapse and drill down:** open or shut any group, or all of them;
  double-click a number to get the rows behind it in a new tab.
- **Refresh** (Data > Refresh pivot table, Alt+F5, or right-click the pivot's
  tab): build the pivot again from its source after edits there, in the same
  tab. It follows the source's columns by their titles, so moving, adding or
  deleting other columns is fine; if a column it uses is gone (or two now
  share its title), it says so instead.

![Right-click on a pivot's tab: Refresh pivot table](docs/screenshots/pivot-refresh.png)
- **Use the result:** open it as a new tab (save or export it like any file)
  or copy it; save the layout and reuse it on next month's file (columns are
  found by their titles; a title not found, after a rename say, is offered
  from the column in the same place, and you choose), or run it with
  `natendo-cli pivot`. Data > Pivot table on a pivot tab reopens its layout.
  Sums are compensated (no drift from adding many numbers; accurate to about
  15 digits) and a pivot never changes the file.

![Opening a pivot layout after a column was renamed: it asks to use the column in the same place](docs/screenshots/pivot-by-place.png)
*A layout saved when column 4 was "city" asks before using it now that it is "town".*

### Cleaning tools

![The Cleaning tools screen tidying phone numbers with a before-and-after preview](docs/screenshots/cleaning-tools.png)
*Every cleaning step shows a before-and-after preview before anything changes.*

Dozens of cleaning steps, each with a live preview on a sample, for a cell
selection, a column or the whole table:

- **Clean matrix** (Clean > Clean matrix, or right-click cells or a heading):
  many columns at once. Tick columns, then tick what each needs: fix
  look-alikes, strip non-printing characters, remove line breaks, trim,
  collapse spaces, a saved cleaner, digits only, and a case. The steps always
  run in that order. Preview counts what would change in each column with
  three examples, then Apply cleans everything in one pass and one undo step.
  Protected columns are greyed and left alone; hidden columns are listed apart
  and never picked by Select all. A recorded recipe finds the columns by title
  and keeps its own copy of a saved cleaner's steps, so later changes to the
  cleaner file do not change the recipe. **Dates as yyyy-mm-dd** changes only
  dates that read one way: those readable two ways, two-digit years and eight
  bare digits stay as typed and are counted (use Check dates for them).
  ![Clean matrix: columns down the side, cleaners across](docs/screenshots/clean-matrix.png)
- Replace text, dates and times, or numbers; add, pad, remove, reverse or
  random text; add or remove spaces, numbers, dates and times.
- Change case, including proper name case (McDonald, O'Brien) and titles with
  small words kept lower case; split names into parts.
- Remove accents, invisible characters and odd spaces; HTML encode and
  extract; web address encode and decode.
- Fix numbers stored as text, calculate inside cells, sort inside a cell,
  numbers written in words, unique random numbers, write display formats into
  cells.
- Dates read in a layout you give, two-digit years, Julian dates.
- **Address, ZIP, phone and e-mail tidy:** USPS-style abbreviations (or
  written out), ZIP+4 and lost leading zeros, phones in the style you choose
  with extensions kept, and e-mails lower case with stray brackets removed.
- **Fill by example** (Ctrl+E): type a few results and the app fills the rest
  of the column in the same pattern. Afterwards the status line gives the rule
  in words and how many results look odd (a piece that came out empty, a shape
  or length unlike the examples), with **Show the rule**.
- **Show me the rule** (Data menu, Ctrl+Shift+E): the rule fill by example
  learned, as a form you can change piece by piece (which column, which part,
  first letter, capitals), with the first cells it would fill (from the first
  1,000 rows), how many it fills and the odd results, each with a link to its
  row. When one example disagrees with the rest, the card names it: **Leave it
  out** (that cell stays as you typed it) or **Go to row**. **Apply** (Enter
  away from the boxes, or Ctrl+Enter) fills with exactly this rule as one undo
  step, and a recipe keeps the rule. **Save as formula** adds a computed column
  instead, to the right; it is greyed with the reason when the rule has no
  formula form (a column read as numbers or dates, two columns with the same
  title). Learning stops after 2 seconds; a rule has at most 32 pieces.
  ![The rule fill by example learned for a short-name column, as a form: the first letter of first, a dot, then last, with what it would write and three results that look odd](docs/screenshots/rule-card.png)
- **Masking:** mask all but the last few characters, turn dates into a year or
  an age band, or scramble with a secret phrase (the same value always gives
  the same scramble, so joins and counts still work).

### Repeating your work

- **Cleaners:** save a list of cleaning steps and run it on any file, in the
  app or from the command line.
- **Recipes:** the app notes the steps you take on a tab (sorts, filters,
  column changes, Replace All, cleaning, computed columns and more). Save them
  as a recipe and run it on next month's file in one go; it warns you if the
  columns are different. Also from the command line.
- **Recipe steps panel** (View > Recipe steps, Alt+Shift+R): the steps you
  have taken on a tab, listed as you work, as in Power Query's applied steps.
  Click a step to see the table as it was after it, then go back to the
  latest; while you look back, changes and saving are off, so the later
  steps are never lost. Turn a step off or on, move it up or down, take it
  out or change its settings (buttons, or right-click a step), and the steps
  after it run again. If a step then fails, or you cancel, everything is put
  back as it was. If going back would undo something a recipe can't repeat
  (a paste, changes typed by hand), it asks first. Save the steps as a
  recipe from the panel, or right-click the tab.

![The recipe steps panel looking at the table after step 1](docs/screenshots/steps-panel.png)
*Looking back at the table after step 1; step 4, a paste, can't be part of a recipe.*
- **Change encoding** (Tools > Change encoding, or click the encoding in the status bar): read the
  file as another encoding. The list offers UTF-8, Windows-1252 / Latin-1, UTF-16 and UTF-32
  (either byte order), Shift_JIS, GBK and Big5; the arrow keys scrub, showing the first rows of
  the file as the highlighted encoding reads them (a throwaway read of the start of the file;
  nothing changes until Apply). Apply switches UTF-8 and the single-byte encodings in place, as
  one undo step, with no re-read; the others reopen the file from disk (a new tab replaces this
  one, and Cancel or an error keeps the old one). Both are refused with unsaved changes, and
  both are refused with "The file changed on disk" when the file is no longer what was opened.
  Apply changes how the file is read, not how it is saved: Save keeps the bytes as they are, and
  Save As has its own encoding choice, which converts every row when it differs from the
  encoding the file is read as. **Look for rows in another encoding** scans the raw bytes (one
  pass, with progress and Cancel) and counts plain ASCII rows, valid UTF-8 rows with accents,
  rows that are not valid UTF-8 (probably Windows-1252) and rows that look double-encoded; it can
  show only the rows that are not valid or double-encoded. **Fix mojibake** (a Clean-up tool, also
  a recipe step) turns text that was UTF-8 but read as Windows-1252 back into text (`cafÃ©`
  becomes `café`, `â€™` becomes a curly quote), only when every character maps back to one
  Windows-1252 byte, those bytes are valid UTF-8, and the result has fewer odd characters;
  real text such as `café` is never touched. The five bytes Windows-1252 leaves undefined read as
  Latin-1 controls.
- **Record panel** (View > Record panel, Alt+R): the row of the active cell as a
  list of fields, beside the table. It follows the selection (Page Up and Page
  Down in the panel, or Ctrl+Alt+Up and Ctrl+Alt+Down anywhere, flip to the
  previous or next row), has a search box over titles and values, a star to
  pin a field to the top (kept with the view, by title), hidden columns shown
  dimmed on request, a click on a title to jump the grid to that cell, and
  editing in place: Enter or leaving a field saves it as one undo step, Esc
  puts it back. Protected columns and locked files show the field disabled
  with the reason; a long value opens in a bigger editor. The panel reads one
  row at a time, so it costs nothing on a big file. A value with a line break
  edits in a multi-line box (Enter adds a line, Ctrl+Enter saves). Page Up, Page
  Down and the buttons always flip rows; on some PCs the graphics driver turns
  the screen round on Ctrl+Alt+arrows, so use those instead.

![The Record panel beside a table of made-up names](docs/screenshots/record-panel.png)
- **Checkpoints** (Edit > Name this moment, Ctrl+Alt+K; the list is at the top of
  the Steps panel): name how the table looks now and come back to it later in
  one jump, forward or back. A checkpoint is a name and a mark in the undo
  history, a few bytes: nothing of the table is copied, so it costs nothing on a
  10,000,000-row file. The app also names a moment before risky changes (Replace
  all, batch replace, remove duplicates, blank rows or columns, Split into rows,
  Merge rows, a clean-up, Delete hidden rows, deleting several rows, a paste of
  1,000 cells or more, a join, an append, matching people, taking changes from a
  newer file) as "Before ...": 20 at most per tab, the oldest goes first, yours
  stay. Going to a checkpoint keeps the moment you left as "Before restoring ...",
  so the way back is one click. **Limits:** a checkpoint is greyed ("no longer
  reachable") when the undo history is trimmed past it (10,000 steps or 512 MB),
  when a new change replaces what you had undone, and when a save cannot keep
  it (it then says "let go at the save of 14:02" with the reason). Checkpoints are not saved to disk
  and go when the tab closes.
- **Undo after save:** saving keeps the undo history, redo and checkpoints, so
  Ctrl+Z after Ctrl+S takes back what you did before the save (the table then
  reads as changed again). **Limits:** steps before a column, encoding or file-width
  change (inserting, deleting or moving columns) are let go at the save, and so
  is redo past such a change (and past setting rows aside as report notes); when
  the steps together changed more rows than the file has, or would not fit in the
  history's memory budget (512 MB), the oldest steps are let go first. The status
  line says so once, at that save. The save itself stays about as fast: the
  history is moved onto the saved rows while the file is written, and each step
  keeps only the cells it changed. A save holds a little extra memory while it carries the undo
  history over (the cells the kept steps changed, and a number per row), freed
  when the save is done. Row notes follow their rows by key and the
  differences of a comparison go out of date after a save, as before. **What changed since this checkpoint** (Edit > What changed
  since a checkpoint, command search, the tab and cell right-click menus, which
  compare with the newest checkpoint they can; or the Δ button on any
  checkpoint): the counts first (cells changed and in how many rows, rows added
  or taken out, the names of the columns added, taken out or moved, rows sorted
  or moved), then the list, 50 lines at a time: the changed cells with their old
  and new values, the rows taken out with the values they had, the new rows, and
  the cells of every column taken out. A click goes to the row, and the report
  saves the whole list as a CSV file (columns are named by the first row only
  when it holds titles). It is worked out from the undo steps the app already
  keeps, so a checkpoint still costs nothing while it sits, and it runs only
  when you ask: a Replace all over a million rows takes about half a second,
  with progress and Stop. Rows are followed by their identity through sorts and
  deletes, columns through inserts, deletes and moves. It is greyed, with the
  reason, for the checkpoint that is the table now, for one ahead of the table
  (you went back past it) and for one that is no longer reachable.

![Checkpoints at the top of the Steps panel](docs/screenshots/checkpoints.png)

![What changed since a checkpoint](docs/screenshots/since-checkpoint.png)

- **Recipe questions:** in the steps panel, press ? on a step to have the
  recipe ask for one of its values each time it runs ("Which county?",
  "Election date?"), with the last answer filled in. One recipe then serves
  every county or every election. On the command line, answer with
  `--set county=Knox`. The last answers are remembered in the app's own
  settings on this computer (never for a private file), and a saved recipe
  keeps the answer its step had as the one filled in first.
- **Run recipe on files** (Tools > Run recipe on files): pick files or a
  folder, a recipe and a results folder, and every file is run through the
  recipe now and written to the results folder under its own name, with a
  line for each file (rows in, rows out, or why it was not done) and a total.
  The files picked are never changed. When the results folder already holds
  files of those names, it asks first: replace them, or keep them and add
  (2) to the new names.

![Running a recipe on three files: two done, one with other columns](docs/screenshots/recipe-files.png)
*A monthly recipe run on three county files; the third has other columns, so it is listed as not done.*
- **Watched folder:** while the app is open, files dropped into a folder are
  run through a recipe and written to a results folder. The files dropped in
  are never changed.
- **Processing receipts:** tick "Write a processing receipt" in Save As, Run a
  recipe on files or Watch a folder (or `--receipt` on `natendo-cli run` and
  `convert`) and a small `name.ndreceipt.json` is written beside each file
  written: the names, sizes and SHA-256 hashes of the file read and the file
  written, row and column counts, start and end times (UTC), the app's
  version, and for recipe runs the kinds of steps, the column titles they use
  and a hash of the steps. It never holds cell values; folder paths and the
  steps' settings only when you tick those too (settings can hold data, such
  as a name being replaced). The input is hashed over the bytes that were
  read; if it changed meanwhile, the receipt says so and claims no hash for
  it. A receipt beside the input is chained in by its own hash. For a
  private file the receipt keeps file names only. Note that the hash of the
  steps lets someone who has the receipt confirm a guessed setting (a short
  replaced name, say), so it is left out for private files. Tools > Verify a
  processing receipt (or `natendo-cli receipt verify`) checks a receipt and
  the files you pick against it, and the receipt beside each input; it never
  opens a path written inside a receipt. This shows tampering, **not a
  signature**: whoever can edit a receipt can also redo its hashes. The
  receipt is written after the file itself; if it cannot be written, the
  save still stands and you are told.

### Printing, PDF and labels

- Print with page setup and print preview (Ctrl+P); landscape, margins,
  repeating title row. **Print the selection** prints just the selected
  block, its rows and its columns (right-click a cell, or the File menu).
  Fit **all columns to the page width** or **fit everything on one page**:
  Print and Save as PDF shrink the text by the same rule, never below 4 pt,
  and the dialog says the size it will print at. A value too long for its
  column is cut with "…" in the PDF and on a one-page print, and wraps onto
  more lines in other prints.
- **Save as PDF** at any size, written by the app itself. Chinese, Japanese and
  Korean text prints with the Windows font for it (Microsoft YaHei, Yu Gothic,
  Malgun Gothic and their stand-ins): a cell with kana uses the Japanese font,
  one with Hangul the Korean font, and Chinese characters alone the font for
  the Windows display language (Traditional for Taiwan, Hong Kong and Macau,
  Simplified otherwise). Only the characters the PDF uses are put in it, so a
  page of names stays small. A character no installed font has prints as an
  empty box, and the message says how many there were (never which).
- **Mailing labels** on six common sheet sizes, starting part-way through the
  first sheet, and **one letter per row**, from a template with
  `{Column title}` fields. Empty lines are left out and text shrinks to fit.

### Working with files and folders

- Opens files from double-click, "Open with", drag and drop, or the command
  line, each in a new tab of the running window.
- Can be the default app for table files (chosen during setup or later).
- **Explorer right-click menu:** adds **Edit with Natendo Data Edit** to the
  File Explorer right-click menu for all files (per user, no admin rights;
  under **Show more options** or Shift+right-click on Windows 11). Choose it
  during setup or toggle it anytime in File > Options. It stays independent of
  file-type associations and is removed on uninstall.
- Save all, revert, rename, show in Explorer, copy the path, close unchanged
  tabs.
- **Open as a new tab:** a button on these reports puts the list in a new tab of
  its own, to sort, filter or save: Search a folder of files, Find all, Data
  checks, Check against a contract, Column profile, List of my changes, What
  changed since a checkpoint, Find relationships, X-ray report, Apply a patch
  (the dry run), Take changes from a newer file and Match people. It holds the
  whole list, not only the part on screen (up to a million lines; the tab's name
  says "first N of M" if there are more). Values are text, never formulas. The
  report and your files stay as they were, the tab is private when any file
  behind it is, and it is unsaved until you save it.

## Privacy-safe defaults

![The share-safe copy screen with private columns already set to leave out or mask](docs/screenshots/share-safe-copy.png)
*The app spots e-mail, phone and street columns and starts them on safe choices for a share-safe copy.*

- **No internet.** No update checks, no usage reports, no account.
- **Agent link is off.** When switched on, it listens only on this computer,
  needs a random key, and can read but never change data.
- **Log files never hold cell contents**, only what was opened, saved or went
  wrong. Five files of at most 1 MB (Help > Open the log folder).
- **Private data warnings are on.** Tools > Find private data spots columns
  that look like Social Security numbers, birth dates, phone numbers, e-mail
  addresses, street addresses or licence numbers. Before you export, print,
  save as PDF, Save As or copy a large block that touches such a column, the
  app warns you and offers a share-safe copy.
- **Share-safe copy** (File > Save a share-safe copy): per column, keep, leave
  out, mask (`***-**-6789`), year only, age band, or scramble with a secret
  phrase. Likely private columns start on safe choices. The phrase is never
  saved.
- **Private file mode** (File > Private file mode, for a file or a whole
  folder): no recovery copies, no earlier saves, not in recent files, hidden
  from the agent link, and the clipboard is cleared when the tab closes. Tabs
  made from a private tab are private too.
- **Security fixes are listed in the release notes.** 0.8.3 fixed a crash a specially made JSON file could cause
  (serde_json RUSTSEC-2026-0650) in the command-line tool's checks, recipe, cleaner and safe-spec files and in the
  agent link while it is on; the app's own files were not affected. Update to 0.8.3 or later.
- **Encrypted files** use ChaCha20-Poly1305 with a password stretched by
  PBKDF2 (600,000 rounds); they are decrypted in memory only.

## Build from source

You need, on Windows:

- Node 22 or newer
- Visual Studio 2022 Build Tools with "Desktop development with C++"
- Rust via rustup (`stable-msvc`)

```
npm ci                 # install JavaScript packages
npm run dev            # run the app with live reload
npm run build          # build the app, the command line and the installer
npm test               # screen tests
cargo test --workspace # engine, command line and app tests
pwsh scripts/ci.ps1    # every check (add -UiOnly to skip Rust)
cargo run --release -p natendo-engine --example perf   # the 10-million-row speed checks
pwsh scripts/perf-gate.ps1 10000000   # the same, re-timing a missed check twice
```

The installer lands in `target/release/bundle/nsis/`.

| Folder | What is in it |
|---|---|
| `crates/engine` | The data engine: load, parse, edit, save, import, export, PDF. No screen code. |
| `crates/cli` | `natendo-cli`, the command line. |
| `src-tauri` | The desktop app shell: commands, window, file types, agent link, logs, installer. |
| `ui` | The screen (Vite, Svelte 5, TypeScript). |
| `docs/screenshots` | The screenshots in this README (made-up sample data). |
| `scripts` | Helper scripts: the CI check (`ci.ps1`), browser UI tests for the command search and pivot builder, and `build-icons.py` for the icon files. |
| `assets/icon.svg` | Source for the app icon (a grid with the active cell highlighted). `assets/icon-small/` holds hand-drawn 16, 20 and 24 px versions that stay sharp in the taskbar; if the design changes, redraw them to match (or delete them, and the build script falls back to shrinking the big image). To rebuild the icon files after changing the SVG: render it to a 1024 px PNG, run `npx tauri icon <png> -o src-tauri/icons`, delete the `android` and `ios` folders it makes, then run `python scripts/build-icons.py <png>` (needs Pillow) to add the 20 and 40 px Windows sizes and the hand-drawn small frames. Also copy the SVG to `ui/public/favicon.svg`. |

## Command line (`natendo-cli`)

Installed next to the app, for scripts and scheduled jobs. Add `--json` to any
command to get one JSON value on standard output; a failure is then
`{"error": "..."}`. `validate` exits with 1 when it finds problems; every
command exits with 2 on failure. Output cut short (piped into `head`, say) ends
quietly, with no error message: a file the command writes is still written whole,
and the exit code is still the command's result. Any other failure to write the
output (a full disk) is reported and exits with 2.

```
natendo-cli info data.csv --json
natendo-cli view data.csv 0 20 --json
natendo-cli convert data.xlsx -o data.csv        # to csv, tsv, psv, json, xml, html, md, xlsx, pdf, sql, fixed (.prn)
natendo-cli convert data.csv -o data.pdf --landscape
natendo-cli compute data.csv -o out.csv --expr "[Price] * [Qty]" --title Total
natendo-cli validate data.csv --checks checks.json --json
natendo-cli drift voters_feb.csv --contract "Monthly voters.ndcontract"   # exit 0 nothing drifted, 1 drifted, 2 error; --json
natendo-cli join data.csv other.csv -o out.csv --key ID --columns Phone,Email
natendo-cli clean cleaner.ndclean data.csv -o out.csv
natendo-cli run monthly.recipe.json data.csv -o out.csv   # --dry-run lists the steps
natendo-cli run monthly.recipe.json data.csv -o out.csv --set county=Knox   # answer its questions
natendo-cli run monthly.recipe.json data.csv -o out.csv --receipt  # + out.csv.ndreceipt.json (--receipt-paths, --receipt-full-steps)
natendo-cli receipt verify out.csv.ndreceipt.json --input data.csv --output out.csv --chain   # exit 0 ok, 1 mismatch
natendo-cli pivot by-city.ndpivot data.csv -o summary.csv # a layout saved in the pivot builder
natendo-cli app tabs                              # needs the agent link
```

The toolkit, for scripts. Columns go by title or by number from 1, and each
takes `--no-header`, `--sheet N`, `--to <format>`, `--overwrite` and `--json`:

```
natendo-cli headers data.csv                               # column numbers and titles
natendo-cli select data.csv -o out.csv --columns name,3    # keep and order columns
natendo-cli filter data.csv -o out.csv --expr "[Total] > 100"
natendo-cli sort data.csv -o out.csv --by "last name,amount:desc"
natendo-cli sort data.csv -o out.csv --by "priority:order=Urgent|High|Low,day:weekdays"   # custom orders
natendo-cli dedupe data.csv -o out.csv --columns email     # the first copy stays
natendo-cli stats data.csv --columns zip                   # each column's profile
natendo-cli count data.csv --columns party,precinct        # the counts, most common first
natendo-cli sets voters.csv:ID mailed.csv:ID returned.csv:ID    # keys by slice
natendo-cli sets voters.csv:ID returned.csv:ID --slice a,!b -o not-returned.csv
natendo-cli gaps data.csv --column Invoice --fail-on-gap     # missing numbers; exit 1 when there are any
natendo-cli gaps data.csv --column Date --dates --step business
natendo-cli patch create old.csv new.csv --key ID -o fix.ndpatch --phrase-file phrase.txt
natendo-cli patch apply fix.ndpatch data.csv -o fixed.csv --phrase-file phrase.txt   # --dry-run to look first
natendo-cli sample data.csv -o out.csv --rows 500 --seed 7 # or --percent 5, --every 10
natendo-cli slice data.csv -o out.csv --rows 1001-2000     # with the title row
natendo-cli split data.csv -o parts --by county            # or --rows 50000
natendo-cli cat jan.csv feb.csv mar.csv -o q1.csv --by-name
natendo-cli cat apr.csv may.csv -o q2.csv --mapping monthly.ndcombine --strict  # a column map saved in Combine
natendo-cli cat apr.csv may.csv --plan --by-name     # how the columns line up, with suggestions; writes nothing
natendo-cli compare old.csv new.csv --key ID -o differences.csv --fail-on-diff   # exit 1 when they differ
natendo-cli match voters.csv mailed.csv --field "Name=Full name:name" --field "Born:exact" -o pairs.csv
natendo-cli lookalikes data.csv --column City --method both    # Smith / Smyth / SMITH
natendo-cli xray data.csv --fail-on-found                       # hidden and look-alike characters
natendo-cli xray data.csv --sanitize -o clean.csv               # fix them (the app's X-ray Fix)
natendo-cli encoding detect data.csv
natendo-cli encoding scan data.csv --as utf-8 --fail-on-found  # rows that do not read cleanly
natendo-cli --encoding windows-1252 convert old.csv -o new.csv --to-encoding utf-8
natendo-cli private data.csv --fail-on-found                    # columns that look like private data
natendo-cli share-safe data.csv --spec share.json -o share.csv --phrase-file phrase.txt
natendo-cli encrypt data.csv -o data.ndenc --password-file pw.txt
natendo-cli decrypt data.ndenc -o data.csv --password-stdin
```

In `sort --by`, a key is `column[:desc][:order]`: the order is one of the ready-made ones (`low-medium-high`, `weekdays`, `weekdays-short`, `months`, `months-short`) or `order=A|B|C`, which takes the rest of the key, so values may hold `:` (write `\|` and `\,` for a `|` or `,` inside a value), or `order=@file` with one value per line. Values not on the order go after it (before it when descending), and capitals and accents are ignored, as in the app.

`compare`, `match`, `lookalikes`, `xray`, `encoding`, `private`, `share-safe`,
`encrypt` and `decrypt` run the engine calls the app's Compare, Match, Value
editor, X-ray, encoding, private data finder, share-safe copy and encrypted
save make, so the results are the same. `xray`, `encoding scan` and `private`
report counts, column titles and row numbers, never cell text, and exit with 1
when something is found only with `--fail-on-found`; `compare` exits with 1 when
the files differ only with `--fail-on-diff`. `compare --json` holds counts and
column titles, and no cell values unless `--values` is given (then the repeated
keys and the first 1,000 differing rows' keys); `--values` changes only
`--json`. The differences file (`compare -o`), the pairs file (`match -o`) and
the look-alike groups hold cell values by design, as `validate --json` does.
`match` takes up to 8 `--field` options, each `<column>[=<other file's
column>][:name|text|exact][:weight]` (a title with a colon goes by its number).

A share-safe spec names each column by its title (or its number from 1) with
an action, as the app's share-safe dialog does:
`{"columns": [{"title": "ID", "action": "keep"}, {"title": "Notes", "action": "drop"},
{"title": "Name", "action": "clean", "cleaner": {"steps": [{"tool": "scramble"}]}},
{"title": "Born", "action": "clean", "cleaner": {"steps": [{"tool": "mask", "keep_last": 4}]}}]}`
(also `"guard": false` to leave formula-like cells as they are, and `"header"`).
It fails closed: when a column of the spec is not in the file, when the file has
a column the spec gives no action for, when two columns of the file share a
title the spec uses, or when a column gets two actions, nothing is written and
the message names the columns. A list that gained a column is never shared with
it kept by accident.

**Phrases and passwords** (a scramble phrase for `share-safe` and `clean`, a
patch phrase, a password for `encrypt` and `decrypt`) are never taken as
arguments, which would show in the process list and the shell's history. Give
exactly one of: `--phrase-stdin` / `--password-stdin` (the first line of
standard input; standard input carries one thing only), `--phrase-file` /
`--password-file <file>` (its first line; keep it in a private folder, and on
Linux and macOS a file others can read gets a warning), or the environment
variable `NATENDO_PHRASE` / `NATENDO_PASSWORD`. The program removes the variable
from its own environment as it starts, but that does not remove it from the
shell that set it, nor hide it from tools that can read a process's
environment: standard input or a file is safer. A scramble phrase is at least
16 characters and a password at least 12, checked before any file is opened. A
share-safe spec, cleaner or recipe file that holds a `"phrase"`, `"password"`
or `"passphrase"` (any case, anywhere in it) is refused, because a secret in a
file next to the data travels with it; `--allow-phrase-in-file` reads it anyway.

Every command that writes a file writes it beside its target and moves it into
place only when it is complete, so a wrong password, an error or a cancel
leaves no output file; `decrypt` checks the whole file before writing anything.
An encrypted file (found by its first bytes, whatever its name) is refused by
every command but `decrypt`. `--encoding <label>` (for example `windows-1252`,
`utf-16le`, `shift_jis`) reads every delimited text file of the command as that
encoding; `convert --to-encoding <label>` writes one (UTF-16 and UTF-32 with a
byte order mark).

`patch create` protects the patch with a phrase read from standard input
(`--phrase-stdin`) or a file (`--phrase-file`), never from the command line;
`--plain` writes it unprotected. `patch apply` never writes over a file it
reads, and exits with 1 when something could not be applied (a conflict, a
missing key or column).

`cat --by-name` keeps every column of every file, as the app's Combine does:
titles match ignoring case and spaces at the ends, a title repeated within one
file pairs in order (`Note`, `Note (2)`), and blank titles match by position.

A checks file is what Data > Data checks > Save writes, for example
`{"checks": [{"column": "Email", "kind": {"type": "pattern", "pattern": {"text": "[^@]+@[^@]+", "kind": "regex"}}}]}`.
Kinds: `required`, `number`, `date`, `date_iso`, `length`, `list`, `pattern`,
`unique`, `expression`, `foreign_key`, `settled_by`. A `unique` check can name
the other columns of its key with `"also_columns": ["Last", "Born"]` (titles, or numbers from 1), for
example `{"column": "First", "also_columns": ["Last"], "kind": {"type": "unique"}}`;
at most 8 columns in all. A `settled_by` check names the column that settles
it, for example
`{"column": "Ward", "by_column": "Precinct", "kind": {"type": "settled_by"}}`
(also `match_case`, on unless set to false). A `foreign_key` check names the other file and its
column, for example
`{"column": "Precinct", "kind": {"type": "foreign_key", "table": "precincts", "column": "Code"}}`
(also `match_case`, `trim`, `allow_blank`), and the file is given with
`--table precincts=C:\data\precincts.csv` (up to 8; split at the first `=`).
A rule on the input file's own name reads that file. A rule whose file is not
given, or a `--table` no rule reads, stops with exit code 2, so a script never
passes because a rule did not run. With `--json`, `foreign_keys` gives each such
rule's missing count; note that `--json` output contains cell values (the first
1,000 problems).

A checks file can also hold `"table_checks"`, rules about the whole table:
`{"type": "row_count", "compare": "equals", "value": 500}` (or `at_least`,
`at_most`), `{"type": "row_count_same_as", "table": "roster"}` (the file given
with `--table roster=...`), `{"type": "no_blanks", "column": "Total"}`,
`{"type": "distinct", "column": "Party", "compare": "at_most", "value": 5}`, and
`{"type": "aggregate", "expr": "SUM([Early]) + SUM([Day]) = SUM([Total])"}`, each
as `{"name": "...", "kind": {...}}`. With `--json`, `table_checks` gives each
one's `ok`, `actual` and `expected`; a failed one exits with 1, one that could
not run with 2.

## Agent link

File > Options > Agent link (off by default) lets programs on this computer
read the open tables: list tabs, read cells, open a file in a tab, move the
cursor. It cannot change data. It listens on 127.0.0.1 only; the port and a
random key are in `%APPDATA%\com.natendo.dataedit\agent.json`, and every
request must carry the key. Requests are one JSON object per line:

```
{"key": "...", "cmd": "tabs"}
{"key": "...", "cmd": "read", "tab": 1, "row": 0, "count": 100}
{"key": "...", "cmd": "open", "path": "C:\\data\\file.csv"}
{"key": "...", "cmd": "goto", "tab": 1, "row": 250, "col": 3}
```

## Known limits

- On drives with coarse file times (FAT, some network shares) a change that
  keeps the file the same length within two seconds of your save can go
  unnoticed until the next one.
- A `.dbf` file is read, never written. FoxPro memo files (`.fpt`) are not
  read, and of the old DOS code pages only 437, 850 and 866 are.
- GeoPackage shapes are not shown, and a GeoPackage is never written.
- A database or GeoPackage with unsaved changes in its `-wal` or `-journal`
  file is not opened (reading it could create or change files beside it):
  close it in the other program first.

- The installer is not code-signed (needs a certificate), so SmartScreen warns.
- Windows only for now.
- Microsoft Access files (`.accdb`, `.mdb`) cannot be opened directly, because
  reading them needs Microsoft's Access driver. Export SQL statements in
  SQL Server/Access style, or CSV, and import those into Access.
- Password-protected Excel files are not opened.
- Formulas, cell colours and comments are not stored in the file, because a
  text table cannot hold them. Computed columns save their values as text;
  highlight rules and checks are kept in saved views.
- PDF output prints Chinese, Japanese and Korean only with the fonts Windows
  installs for them; a font whose licence does not allow a subset is not used.
- Dragging a block of cells (in a file or onto another file's tab) has no cell
  limit, only free memory. Copy, Cut and Paste have no cell limit either: the
  clipboard takes up to 256 MB of text, when enough memory is free (about three
  times the text). Over 200,000 cells a copy shows progress with Cancel, and
  has no e-mail table.
- Undo does not cover: saving (it is not a step, and changes to the data
  made before a save cannot be undone after it, as the file is rewritten;
  changes to the look still can), opening, closing and moving tabs, scrolling, zoom and the
  theme, frozen rows and columns, the "First row is header" switch (it
  changes how the file is read, not the data; Rename column's added header
  row is the exception and undoes as before), Show value types and Show my
  edits (they only show things), and Options. These match Excel and Google
  Sheets, where views, settings and saving are not undo steps either.
- The watched folder stops when the app closes, and recipes with a scramble
  step cannot run there or from the command line (the phrase is never stored).
