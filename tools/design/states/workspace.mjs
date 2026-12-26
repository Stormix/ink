import { readFileSync } from 'node:fs'

const empty = new URL('../../../crates/ink-desktop/assets/brand/art/home-empty.svg', import.meta.url)
const [tip, body] = [...readFileSync(empty, 'utf8').matchAll(/<path [^>]*d="([^"]+)"/g)].map(m => m[1])

function illustration({ frame, rect }) {
  const outline = { stroke:'ink/tip', weight:0.9, appearance:{ stroke:{ align:'center' } } }
  const mark = (id, name, path, fill) => frame(id, name, 88.2, 52.2, 27.9, 27.9, [], {
    kind:'path', path, fill, view_box:{ x:0, y:0, width:100, height:100 },
  })
  return frame('art', 'Empty library', 480, 116, 144, 90, [
    rect('selection', 'Selection', 41.4, 12.6, 61.2, 64.8, null, 2.25, outline),
    ...[[39.15,10.35], [39.15,75.15], [100.35,10.35]].map(([x,y], i) =>
      rect('handle-'+i, 'Handle', x, y, 4.5, 4.5, 'ink/handle', 0, outline)),
    mark('tip', 'Tip', tip, 'ink/tip'), mark('body', 'Pointer', body, 'ink/paper'),
  ])
}

export function states(ui, mode) {
  const { frame, rect, text, icon } = ui
  const canvas = { fill:'ink/canvas' }
  function heading(id, label, x, y, w, h, size, weight, fill = 'text_base', tracking = 0) {
    return frame(id, label, x, y, w, h, [], {
      kind:'text', text:label, font_family:ui.value('editor/type/ui/family'),
      font_size:size, font_weight:weight, fill,
      typography:{ line_height:h / size, letter_spacing:tracking, vertical_align:'middle' },
      design:{ bindings:{ font_family:'editor/type/ui/family' } },
    })
  }
  function action(id, label, glyph, x, y, width, height, pad) {
    const primary = glyph === 'PLUS'
    const ink = primary ? 'submit_fg' : 'text_base'
    const top = (height - 16) / 2
    return frame(id, label, x, y, width, height, [
      icon(id+'-icon', glyph, pad, top, 16, ink),
      text(id+'-text', label, pad + 22, top, width - pad - 22, 16, 'ui_medium', ink),
    ], { fill:primary ? 'bg_accent' : 'bg_button_neutral', radius:'lg' })
  }
  const actions = frame('home-actions', 'Home / Actions', 0, 0, 1104, 38, [
    heading('title', 'Home', 0, 0, 667, 38, 31, 650, 'text_base', -0.9),
    action('open', 'Open file', 'OPEN', 678, 0, 120, 38, 22.86),
    action('import', 'Import', 'IMPORT', 809, 0, 116, 38, 27.94),
    action('new', 'New design', 'PLUS', 936, 0, 168, 38, 38.86),
  ], canvas)
  const designs = frame('home-designs', 'Home / Recent designs', 0, 0, 1104, 314, [
    heading('recent', 'Recent', 0, 7, 64, 22, 17, 600),
    heading('drafts', 'Drafts', 89.3, 7, 56, 22, 17, 450, 'text_muted'),
    frame('search', 'Search', 774, 0, 278, 36, [
      icon('search-icon', 'SEARCH', 8, 10),
      heading('placeholder', 'Find a design', 30, 9, 232, 18, 13, 400, 'text_faint'),
    ], { fill:'ink/field', stroke:'border_strong', radius:'md', shadow:'editor/elevation/input' }),
    icon('sort', 'PREFERENCES', 1078, 10, 16, 'text_base'),
    text('design', 'Design', 0, 70, 50, 16, 'ui', 'text_muted'),
    text('location', 'Location', 534.2, 70, 58, 16, 'ui', 'text_muted'),
    text('opened', 'Last opened', 833.8, 70, 77, 16, 'ui', 'text_muted'),
    { ...icon('descending', 'UP', 913.94, 70.5, 15), name:'Descending', path:'M12 4V20M6 14L12 20L18 14' },
    rect('divider', 'Divider', 0, 99, 1104, 1, 'border_base'),
    illustration(ui),
    text('title', 'Designs you create or open appear here.', 434.36, 218, 243, 16, 'ui_medium'),
    text('help', 'A new design stays here as a draft until you save it.', 406.86, 238, 302, 16, 'ui', 'text_muted'),
    action('new', 'New design', 'PLUS', 453.55, 270, 118.3, 28, 14),
    frame('open', 'Open', 579.84, 270, 70.63, 28, [
      text('open-label', 'Open…', 14, 6, 50, 16, 'ui_medium'),
    ], { fill:'bg_button_neutral', radius:'lg', shadow:'editor/elevation/button_neutral' }),
  ], canvas)
  const tabs = frame('tab-strip', 'Open designs', 0, 0, 586.02, 36, [
    frame('active', 'Selected design', 0, 0, 218, 36, [
      { ...icon('file', 'NEW_DESIGN', 9, 10, 16, 'text_base'), name:'File', path:'M6 3H14L19 8V21H6ZM14 3V8H19' },
      text('label', 'Player', 31, 9.5, 154, 17, 'ink/type/tab_label'),
      icon('close', 'CLOSE', 196, 10),
    ], { fill:'tabs/color/pressed', radius:8 }),
    icon('add', 'PLUS', 234, 10, 16, 'text_base'),
  ], { fill:'bg_base' })
  const zoom = frame('zoom-bar', 'Zoom', 0, 0, 114, 38, [
    frame('bar', 'Zoom controls', 0, 0, 114, 38, [
      icon('fit', 'FIT', 11, 11),
      // Rune uses tabular figures. Ink text layers currently have proportional digits.
      frame('value', '100%', 47.91, 10.5, 38.19, 17, [
        ...[...'100'].map((digit, i) => text('digit-'+i, digit, i*8.46, 0, 8.46, 17,
          'ink/type/tab_label', 'text_base', 'center')),
        text('percent', '%', 25.38, 0, 12.81, 17, 'ink/type/tab_label', 'text_base', 'center'),
      ]),
      icon('arrow', 'CHEVRON_DOWN', 91, 13, 12),
    ], { fill:'layer_01', stroke:'border_base', radius:'xl', shadow:'editor' }),
  ], canvas)
  return [actions, designs, tabs, zoom]
}
