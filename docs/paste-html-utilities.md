# CSS utilities in Paste HTML

Paste HTML gives common Tailwind classes local defaults. For example, this card has a 16 px gap, 24 px padding and a 12 px corner radius.

```html
<section class="flex items-center gap-4 rounded-xl bg-white p-6">
  <strong>Invoice</strong>
  <span>Paid</span>
</section>
```

Ink puts the defaults first and gives them zero selector specificity. A supplied `section { padding: 8px }` overrides `p-6`. Inline styles and `!important` follow the browser’s usual cascade. Ink keeps class names so your own selectors still match. The unsupported list shows classes without a local default, including names defined in your stylesheet.

## Supported classes

| Purpose | Classes |
| --- | --- |
| Display | `block`, `inline`, `inline-block`, `flex`, `inline-flex`, `grid`, `inline-grid`, `hidden` |
| Flex | `flex-row`, `flex-col`, `flex-row-reverse`, `flex-col-reverse`, `flex-wrap`, `flex-nowrap`, `flex-1`, `flex-auto`, `flex-none`, `grow`, `grow-0`, `shrink`, `shrink-0` |
| Grid | `grid-cols-1` through `grid-cols-100` make equal columns. For [custom widths](layout.md#grids), use `grid-cols-[240px_1fr]` or `grid-cols-[240px_minmax(0,1fr)]` |
| Spans | `col-span-1` through `col-span-100`, `row-span-1` through `row-span-100` and `col-span-full` |
| Alignment | `items-` with `start`, `center`, `end`, `stretch` or `baseline`. `justify-` with `start`, `center`, `end`, `between`, `around` or `evenly`. Also `place-items-center`, `justify-items-start`, `justify-items-center`, `justify-items-end`, `justify-self-stretch`, `self-stretch` and `content-start` |
| Spacing | `p` and `m` with optional `x`, `y`, `t`, `r`, `b` or `l` suffixes. Also `gap`, `gap-x`, `gap-y`. Margins accept `auto` |
| Sizing | `w`, `h`, `min-w`, `min-h`, `max-w`, `max-h`. All accept `full`, `screen`, `1/2`, `1/3`, `2/3`, `1/4`, `3/4`. Width and height also accept `auto` |
| Type | `text-` with `xs`, `sm`, `base`, `lg`, `xl`, `2xl`, `3xl`, `4xl`, `left`, `center`, `right` or `justify`. `font-` with `light`, `normal`, `medium`, `semibold`, `bold` or `extrabold`. Also `italic` and `underline` |
| Radius | `rounded` gives 4 px. `rounded-` accepts `none`, `sm`, `md`, `lg`, `xl`, `2xl`, `3xl` or `full` |
| Color | Use `bg-` or `text-` with `white`, `black`, `transparent`, slate or gray in shades 50, 100, 500, 700 and 900, or `gray-200`, `red-500`, `green-500`, `blue-500`, `blue-600`, `indigo-600` |

For spacing and sizing, append a hyphen and a number from 0 to 256. Each unit is 4 px, so `py-1.5` gives 6 px of vertical padding. The `px` suffix means one pixel, as in `gap-px`.

Use brackets for an exact length, such as `gap-[19px]`, `w-[75%]`, `text-[15px]` or `rounded-[8px]`. Lengths start at zero and go up to 4096 px, 128 em or rem, or 100 %, vw or vh. Color brackets take a hex color with 3, 4, 6 or 8 digits, such as `bg-[#123456]`.

## What to paste

Copy rendered HTML together with any CSS the design needs. Ink can use descendant selectors, nested rules, `:root` variables and `calc()`. It skips at-rules and blocks CSS resources, scripts, event handlers and external images. Use inline SVG shapes or embed PNG and JPEG images as base64 data in `<img>` tags. Images share a budget of eight million decoded pixels per paste.

Ink doesn’t run project code, Tailwind plugins or remote runtimes. Supply the resulting CSS for variants like `md:grid` or `hover:flex`. To import a running app, use Browser on Canvas.
