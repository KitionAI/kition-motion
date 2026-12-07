# Changelog

## Unreleased

- `file.import` takes its files as `paths`, always a list (one file is a one-item list); `path` is refused, naming `paths`. `file.importMultiple` (File ▸ Import ▸ Multiple Files…) is removed: `file.import` with several paths does the same. An import answers the `ids` of every item it made (the compositions first); there is no `comps` list, and `file.importTimeline` has no `comps` or `allComps` (its `ids` list the compositions, top-level sequences first, then footage, solids and the folder).
- Settings carry no unit in their names: `autoSave.interval` (minutes), `import.sequenceFrameRate` (fps), `export.segmentMovieSize` (MB), `disk.diskCacheMaxSize` (GB), `memory.ramReserved` (GB), `memory.layerCacheSize`, `memory.mediaCacheSize`, `memory.previewCacheSize` (MB); `prefs.pages` states each unit. `template.saveAs` takes `embedLimit` (MB). The old names are not read.
- `view.simulateOutput` takes a profile's word or null (no simulation), as `view.displayColor` reads it; "none", "off" and labels are refused with the words. `import.dragImportAs` stores `file.import`'s `importAs` words; `video.device` is `floatingWindow` or `fullScreen`; every choice setting refuses a value that is not one of its words.
- An image sequence imported through the headless kit (an agent's `file.import {sequence: true}`) brings all its frames: a host that lends files but lists no folders gave only the first one, as a still. The run is now found by its numbered neighbours.
- Comment threads on layers or at a point of a composition, at a time: the frame's comments panel and pins over the viewer; comments are not part of undo.
- `.kmotion` is the shared native container: `mimetype`, `meta.json` (the document id) and `content.json` (the project's KDM content); a byte copy is the same document, `file.fork` makes a new one, entries the kit does not know are kept, and a project in the earlier JSON layout is refused.
- A `.kmotion` is read and written by kition-sdk's shared document container, and what it holds follows the shared value rules: lower camelCase member names and words, a `kind` on every value of several shapes (property values, layer sources, item kinds, group kinds, parameter controls), no `null`, and footage files, image-sequence frames and proxies as stored links of kind `media`. Commands, the project JSON and the editor use the same form. A file in the earlier form is not read.
- The editor's frame follows the redesign: no Project button in the top bar (View ▸ Project Panel), File ▸ New Folder beside the host's New, an icon of its own on every menu row, autosave on.

## 0.1.0

First public version.
