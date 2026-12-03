## Not yet released

- Fixed: Insert copied columns could put the wrong column title, width and format on the data when a hidden column was inside the copy. Copying whole rows with a column hidden and then inserting (or pasting) them also moved every later value one column to the left; the values now stay in their own columns. If you used either in 0.8.0, check those titles and rows.
- Fixed (security): **Export to Markdown** passed cell text through as live HTML and links, so a file from someone else could carry a script into a published page. Cells are now written as plain text, and Markdown import reads them back unchanged.
