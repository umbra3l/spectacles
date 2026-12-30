# foliate-js (vendored)

Source: https://github.com/johnfactotum/foliate-js at commit `78914ae` (2026-05-01).
License: MIT (see `LICENSE` in this directory).

Local changes:
- Removed the experimental PDF adapter branch from `view.js` (`isPDF` / `makePDF`).
  PDFs are rendered by our own PDF.js viewer.
- `paginator.js`: the `max-column-count` attribute now always controls the column
  count (removed the portrait-container and `max-inline-size` fallbacks that forced
  a single column in narrow or portrait windows), so Single/Spread works at any
  window width and in both horizontal and vertical writing modes.
