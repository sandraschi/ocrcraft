# Accessibility

**Last reviewed:** 2026-12-26

OCRCraft should be usable with a screen reader, a magnifier, large text, high contrast or only a
keyboard. It is not there yet. This page says what works, what does not, and what to use instead.

It follows the ideas of the
[shared accessibility statement](https://github.com/storytold/craft-contrib/blob/main/standards/app-accessibility.md)
of the Craft apps. OCRCraft is an independent project, so please report problems with it here and not
to Storytold.

## What works

- **Names for screen readers:** the window passes its controls to Windows (UI Automation), which
  Narrator, NVDA and JAWS read. The page buttons, the page list, the depot entries, the usual buttons
  and the lists for engine and language have names.
- **Text size:** `Ctrl + Mouse Wheel` enlarges the whole window up to 2.5 times.
- **Light and dark:** switch with the sun or moon at the top right, or in the **View** menu.
- **Without the window:** every function is also a command. `ocrcraft-mcp commands --json` lists them, and
  `ocrcraft-mcp run ocr.process --params '{"path":"scan.png"}'` reads a page in a terminal.
- **The result:** a searchable PDF, Word file or plain text can be read aloud, which the paper cannot.

## What does not work yet

| Problem | What to do instead |
|---|---|
| Word boxes on the scan, the black boxes in PDF Studio and the before/after divider are only drawn. A screen reader does not see them, and they need a mouse. | Work in the text field beside the scan. `pdf.redact` blacks out areas from the command line. |
| Changing the order of scan pages by dragging needs a mouse. | PDF Studio has **Move Up** and **Move Down**; `pdf.transform` does it as a command. |
| Finished jobs and errors appear in the status line but are not announced. | The **Activity Log** page lists them. |
| The Windows settings for contrast themes, text size and reduced motion are not followed. | Use the text size and the light and dark looks of OCRCraft, and switch the moving background off in Settings. |
| The searchable PDFs have no tags for headings and reading order. | Export Word or text if you need a structure. |

## How it was checked

On 2026-12-26 the names and roles of the controls were read out with a program, and OCRCraft was
operated through them. **No one has tried it with a real screen reader yet**, and the way through the
window with the Tab key was not checked page by page.

## Report a barrier

Please [open an issue](https://github.com/sandraschi/ocrcraft/issues). Say what you wanted to do, what
happened and which version of OCRCraft you use. Your screen reader or display settings help if you want
to share them. You do not have to explain why you use them, and a screenshot is not needed.
