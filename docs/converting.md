# Converting files

Select files in your file manager, open Lamhix, type `to mp4` and press Enter. The original is
on the left, the copy on the right with its size and how much smaller it is. Open it, show it
in its folder or copy it to paste somewhere. The original is never changed; the copy is beside
it.

`to jpg` works with files that you copied too, and **Convert…** is among the actions (Ctrl+K,
or Cmd+K on a Mac) of every file that Lamhix finds and in the clipboard history. **Convert Files**
opens the window to choose what they become: with the arrow keys, by a click, or by typing it.
Kinds that are seldom wanted, such as ICO or MKV, have no button: type them.
**Choose files…** (Ctrl+O, or Cmd+O on a Mac) takes others instead.

## What becomes what

| Files | Become |
|---|---|
| Pictures: PNG, JPG, WebP, AVIF, HEIC, TIFF, BMP, GIF, SVG and more | JPG, PNG, WebP, AVIF, ICO, TIFF, BMP, or one PDF of all of them |
| Videos: MP4, MOV, MKV, WebM, AVI and more | MP4, MOV, MKV, WebM, GIF, or only their sound |
| Sound: MP3, WAV, M4A, FLAC, OGG, Opus and more | MP3, M4A, WAV, FLAC, OGG, Opus |
| Subtitles: SRT, VTT | SRT, VTT, text |
| Tables: Excel, OpenDocument, CSV, JSON | CSV, JSON. A workbook with several sheets becomes a folder of CSV files |
| Documents: Word, OpenDocument | PDF, or only their text |
| PDF | JPG or PNG, a picture of each page. Only the text. One of several, or one for each page |

Several files at once become the same kind; each has its own progress.

## Things to type

| Type | What it does |
|---|---|
| `to mp3`, `convert to webp` | To that kind |
| `compress` | The same kind, but smaller |
| `under 10 mb`, `to mp4 under 25 mb` | No larger than that, as good as it can be |
| `remove location` | The same picture or video, without where and with what it was taken |
| `extract audio` | The sound of a video |
| `word to pdf`, `pdf to jpg` | A PDF of a document, a picture of each page |
| `merge pdf`, `split pdf` | One PDF of several, one PDF for each page |

A long conversion goes on when you close Lamhix, and a notification says when it is ready. Open
Lamhix again to see how far it is, or to stop it.

## Word to PDF

[LibreOffice](https://www.libreoffice.org) makes the PDF if it is on your computer. If not, a
browser that you have does: Chrome, Chromium, Edge, Brave or Vivaldi. macOS needs neither; there
a browser is for documents with something at the top or bottom of each page. It works in the background
with nothing of yours, and the document stays on your computer. Letters, lists, tables, pictures
and what is at the top and bottom of the pages look as they do in Word. Lines may end elsewhere
where a font is missing, and charts take LibreOffice.

A PDF of one page becomes one picture, one of several pages a folder with `Page 1.jpg`,
`Page 2.jpg` and so on.

## FFmpeg

Videos, sound and some kinds of pictures take [FFmpeg](https://ffmpeg.org), a free program. If
it is on your computer, Lamhix uses it. If not, **Get it and convert** fetches it once and goes
on with your files. It is kept with Lamhix's own data, and Settings › General removes it again.
The rest needs nothing, and no file ever leaves your computer.

## From a terminal

```sh
lamhix convert photo.png to jpg
lamhix convert film.mov to mp4 under 25mb
lamhix convert one.pdf two.pdf merge
```

It writes the name of each copy, and ends with 1 if one failed. `lamhix convert --download …`
gets FFmpeg first where it is needed.
