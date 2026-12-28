---
default: minor
---

Web pages now import with real layout. Flex boxes, grids and stacked blocks become rows, columns, wrapping rows and grids that reflow when you resize the frame, with sizes that fit or fill and the page's smallest and largest widths. Paragraphs keep bold words and links as spans of one text layer, and colors and lengths from the page's CSS variables follow document variables of the same name. A whole page is scrolled through first so that lazy sections and images load, entrances are ended, and sticky headers go where they stand on the page. The report lists every frame that kept fixed positions under `layout.fixed`, with the reason.
