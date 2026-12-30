# Web tools for agents

In [Ink Chat](agents.md#where-chat-is), `web_open` opens a URL from your current message in the browser panel. Ink reuses a matching tab or opens a new one. The tool waits for the page to load and returns its title and viewport. The agent can use `web_inspect` and `web_capture` for the rest of the reply. It cannot click, type, import or close the tab.

Reloading, navigating or closing the tab ends access to that visit. The agent can reopen links you supplied during the same reply. If a link redirects to another address, the agent needs you to share that address before it can read the page.

External clients can open a web page, read it, capture it and import it into an Ink document as editable layers. Each client uses a separate headless browser that `ink-mcp` starts with a temporary profile. It has no access to the editor’s tabs or your personal browser windows.

## Turn it on

For an external client, name a browser and the addresses it may load in the harness's server entry:

```json
{
  "mcpServers": {
    "ink": {
      "command": "C:\\Users\\you\\AppData\\Local\\Programs\\Ink\\ink-mcp.exe",
      "args": ["--tools", "granular", "--browser", "edge", "--web-allow", "http://localhost:3000", "--web-allow", "C:\\sites\\demo"]
    }
  }
}
```

This example exposes each web tool directly. In [Code Mode](code-mode.md), omit `--tools granular` and use `search` to find the web operations and how to call them. The same browser grants apply.

| Option | Values |
| --- | --- |
| `--browser` | `edge`, `chrome`, or the full path of another Chromium-based browser |
| `--web-allow` | One rule. Repeat it for more. At least one is required. |

| Rule | Allows |
| --- | --- |
| `http://localhost:3000` | That scheme, host and port |
| `https://*.example.com` | Every host below `example.com`, but not `example.com` itself |
| `C:\sites\demo` | Local files in that folder and below. Whole drives and network folders are refused. |
| `*` | Every public website. Local and private network addresses still need their own rule. |

Agents cannot change these options. Without them, each web tool answers `web_not_authorized`.

Ink checks ordinary page requests, redirects and subresources against these rules. See the [limits](#limits) for sockets and workers. A page that uses a font or script from another host needs a rule for that host too. Whatever was refused is listed in `blocked`.

## Tools

| Tool | Use |
| --- | --- |
| `web_open` | Open an address or a local HTML file. Options: `width`, `height`, `dark` |
| `web_inspect` | Outline of the page with element refs, roles, text, positions and links. `styles` adds colors, fonts and CSS variables |
| `web_act` | `click`, `type`, `press`, `scroll_to`, `back`, `forward`, `reload`, `wait` |
| `web_capture` | PNG of the visible part, the full page or one element |
| `web_import` | Add the page or one element to a document |
| `web_close` | Close the browser |

Elements are named by a ref from `web_inspect`, such as `e12`, or by a CSS selector. Refs stop working when the page is replaced.

There is one page at a time for each harness. Links that ask for a new tab open in the same one.

## Import

`web_import` [gets the page ready](#before-the-page-is-read), reads it, builds one batch and sends it through the same path as `apply`. The revision and conflict rules are the same, and one undo removes the whole import. It never saves the document. Sending exactly the same call again repeats the same edit, even if the page has changed since, as long as it is one of the last two imports.

| On the page | In Ink |
| --- | --- |
| Boxes with a background, border, shadow, opacity or clipping | Frames and rectangles. Boxes without any of these are left out unless they hold several things. |
| Flex boxes, grids and blocks that follow each other | [Rows, columns, wrapping rows and grids](#layout) with gap, padding, alignment and sizes that fit or fill |
| Text | Text layers with font, size, weight, italics, line height, spacing, alignment, decoration, shadow and web links |
| Bold words, links and other styled words in a paragraph | [Spans](type.md#spans) of one text layer |
| Colors and lengths from variables on `:root` | [Variables](#variables) that the layers follow |
| Colors | Hex in sRGB. `oklch()` and other formats are converted by the browser. |
| Linear, radial and conic gradients | Gradient fills |
| PNG, JPEG and WebP images | Image fills with cover, contain or stretch |
| Inline SVG with plain fills and strokes | Paths, including even-odd fills |
| Corner radii, borders by side, dashes | The matching shape and stroke settings |
| Box shadows, blur, backdrop blur, blend modes | Effects |
| Rotation and scale | Rotated layers at their final size |
| `::before`, `::after`, list markers, shadow DOM | Ordinary layers |

These become a picture of that element, listed in `pictures` with the reason: canvas, video, frames, native controls such as checkboxes and selects, clip paths, masks, filters other than blur, skewed or 3D transforms, vertical text, text filled by a background, repeating backgrounds, and SVG with gradients, masks, text or filters. An import takes at most 80 pictures of this kind.

### Before the page is read

- A whole page is scrolled through once, a screen at a time for at most 8 seconds, so that sections and images that load on the way are there. Then it goes back to the top. A page that keeps growing is imported at the height it had at first.
- Entrances and transitions that play once are ended. What loops is left alone.
- Fonts and images get up to 4 seconds to load.
- Headers and bars with `position: sticky` are read where they stand on the page, not where they stick to the window.

The page is left as it was, at the place it was scrolled to. An import of one element skips the scrolling.

### Layout

Ink takes the kind of layout from the page's styles: `display`, the direction, wrapping, gaps, padding, `justify-content`, `align-items`, grid columns and whether a width is written as `auto`, a length or `100%`. Where the layers are on the page decides the rest, and Ink's own layout has the last word. A frame that Ink would lay out more than 1.5 pixels differently keeps the positions the page gave its layers. `layout.fixed` lists every such frame with the reason.

| On the page | In Ink |
| --- | --- |
| A flex row or column, or blocks that follow each other | A row or column |
| `flex-wrap`, or boxes that fill several lines evenly | A row that wraps. `flex: 1 1 240px` becomes a layer that fills with a smallest width of 240 |
| A grid of equal columns | A grid, with `grid-column: span 2` as a span. `repeat(auto-fill, minmax(220px, 1fr))` becomes a smallest column of 220 |
| A grid with authored columns such as `240px 1fr` or `240px minmax(0,1fr)` | A [custom grid](layout.md#grids) that keeps pixels and fractional weights. Static Tailwind classes such as `grid-cols-[240px_1fr]` work too |
| `flex-grow`, a block as wide as its parent, a box stretched to its row | A size that fills |
| `min-width`, `max-width`, `min-height` that the box has reached | The same limits. A centered box with `max-width` stays centered |
| `position: absolute` and `fixed` | A layer outside the layout, at its own position |
| Different spaces between the layers of one box | Groups of the layers that are closest, counted in `layout.added_groups` |

Text measures the same as on the page while Ink checks a layout, so another font cannot turn a row into fixed positions. A paragraph in a row or column wraps as Ink wraps it, and the layers after it move.

These keep fixed positions: frames whose layers overlap or reach outside them, rotated frames, frames whose text has boxes or raised text in its lines, and frames with only absolutely placed layers.

### Variables

A color or length that comes straight from a variable on `:root`, such as `color: var(--accent)`, follows a document variable named `accent`. This covers fills, text colors, border colors, corner radii, font sizes, gaps and padding. Values inside `calc()` or `color-mix()` are not linked.

Ink reuses a compatible variable with the same value. If `accent` has a different value, Ink keeps it and adds `accent 2`. Each entry in `variables` includes the CSS name, destination name, value and number of layers that follow it. Check `new` to see which variables Ink added and `renamed` to find name collisions.

### The result

The result has these fields under `import`:

- `root_id`, `layers`, `images`, `size` and `source`
- `layout`: how many `rows`, `columns`, `wrapping_rows` and `grids` there are, `added_groups`, and `fixed` with the `id`, `name` and `reason` of every frame that kept fixed positions
- `variables`: the variables the layers follow
- `pictures`: what was turned into a picture and why
- `left_out`: what is missing and why
- `missing_fonts` lists families Ink could not find for the imported text.
- `skipped_styles` lists CSS properties Ink could not represent.
- `notes` explains other differences, such as text that needed fixed line breaks.
- `blocked`: addresses that were refused

An import that needs more than `max_layers` fails and changes nothing. Import one element, raise the limit or use `mode: "image"` for a single picture.

## Safety

- The browser gets a new empty profile in the temporary folder and a private context inside it. It has no cookies, history, extensions or saved logins. The profile is deleted in the background once the browser has ended, which can take 10 to 35 seconds, or longer on a busy computer. If `ink-mcp` stops before that, a later start deletes it.
- Ink marks the profile as already set up, so Edge does not start its importer for your other browsers.
- `ink-mcp` controls the browser over pipes that only the two processes hold. No debugging port is opened.
- The browser ends when the harness disconnects, when `ink-mcp` is killed, or on `web_close`.
- Each request is checked before it is sent, including every redirect. File paths are resolved first, so a link inside an allowed folder cannot lead out of it.
- Unless `*` is allowed, other hosts also fail to resolve inside the browser. This covers connections that the request check does not see, such as WebSockets, workers and frames from other sites.
- Sign-in requests from servers are cancelled, and Windows accounts are not offered. Password, user name, one-time code, payment and file fields cannot be typed into. Values in password fields are never read or imported.
- Downloads, pop-ups and dialogs are refused.
- Ink's scripts run apart from the page's own, so a page cannot change what they report.

## Limits

- The launcher uses Chromium’s private debugging pipes on Windows and macOS. Windows needs `--remote-debugging-io-pipes`, so a browser given by its full path must accept that switch. macOS is less tested than Windows.
- With `*`, a public host name that points to a private address is not detected. WebSockets, workers and frames from other sites are then limited only by the browser's own rules.
- Below a host rule, the second check compares hosts, not schemes and ports. A WebSocket can therefore reach another port on an allowed host.
- System proxies are not used, because a proxy would get around the host check.
- Clicking and typing act on the real site. The tools do not know whether a button sends or buys something.
- Field checks rely on how the page marks its fields. A secret in an unmarked text field looks like any other text.
- Ink has one gap for each row or column and no margins, so a box with different spaces gets groups. If a grid uses unsupported widths such as `minmax(12ch,1fr)` or only measured widths are available, Ink keeps the measured positions and reports why. Layers in a row share what is left evenly, so boxes that grew to different widths keep theirs.
- A layer that fills the height of its line keeps the height it was imported with as its smallest.
- Variables set below `:root`, and values a variable only takes part in, are not linked. A span cannot follow a variable.
- Component names from React, Vue and Svelte are not read. Layers are named by label, id or class.
- A paragraph with boxes, icons or raised text in its lines becomes one text layer per piece and line. A text layer holds one address, so links inside a paragraph keep their color and underline only.
- A layer placed with `position: fixed` or `absolute` has no pin to an edge. It stays where it was when its frame changes size.
- Stacking follows the order of siblings. A layer that rises above its parent's siblings through `z-index` can end up below them.
- Text is laid out by Ink. If a wrapped paragraph would break differently, the import fixes its line breaks.
- Elliptical corners become circular on boxes with content, and only one border color is kept. Borders of unstyled form fields and buttons are approximated.
