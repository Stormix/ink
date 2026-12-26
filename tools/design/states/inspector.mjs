import { button, number, select } from './fields.mjs'

export function states(ui, mode) {
  const { frame, rect, text, icon, state, instance } = ui
  const at = (node, x, y) => ({ ...node, x, y })
  const hint = (id, label, y, width = 270) => text(id, label, 17, y, width, 15, 'small', 'text_muted')
  const rule = (id, x, y, width, height) => rect(id, 'Divider', x, y, width, height, 'border_base')
  const action = (id, label, labelWidth, width, height = 'ink/metrics/control') =>
    button(ui, id, label, width, 'default', height, labelWidth)

  function section(id, title, titleWidth, height, body) {
    // widgets::block uses its own 13/600 face and 18px line height.
    const heading = frame('heading', 'Section title', 17, 17, Math.ceil(titleWidth) + 1, 18, [], {
      kind:'text', text:title, font_family:ui.value('editor/type/ui/family'),
      font_size:13, font_weight:600, fill:'text_base',
      typography:{ line_height:18 / 13, vertical_align:'middle' },
      design:{ bindings:{ font_family:'editor/type/ui/family' } },
    })
    return frame(id, title, 0, 0, 304, height, [
      rule('top', 0, 0, 304, 1),
      rule('left', 0, 1, 1, height - 1),
      rule('right', 303, 1, 1, height - 1),
      heading,
      icon('fold', 'CHEVRON_DOWN', 21 + titleWidth, 20, 12),
      ...body,
    ], { fill: 'bg_base', mode })
  }

  function prototypeActions(y, play) {
    const actions = [
      rule('divider', 17, y, 270, 1),
      hint('start', 'Start screen', y + 10, 65),
      text('player', 'Player', 88.27, y + 10, 195, 15, 'small_medium'),
    ]
    if (play) {
      const control = action('play', 'Play', 24.64, 68.64)
      control.children.find(child => child.kind === 'text').x = 32
      control.children.push(icon('play-icon', 'PROTOTYPE_PLAY', 12, 10, 14, 'text_base'))
      actions.push(at(control, 17, y + 31))
    }
    const offset = play ? 74.64 : 0
    actions.push(at(action('clickable', 'Export clickable HTML…', 142.06, 270 - offset), 17 + offset, y + 31))
    return actions
  }

  const copyWidth = (270 - 2 * 8) / 3
  return [
    section('inspector-position', 'Position & size', 91.14, 247, [
      icon('scale', 'CANVAS_SCALE', 268, 18),
      state('alignment', 'align-tools', 17, 47),
      instance('x', 'number-default', 17, 89, { Label:'X', Value:'26' }),
      instance('y', 'number-default', 158, 89, { Label:'Y', Value:'63' }),
      at(number(ui, 'width', 'W', '314'), 17, 131),
      at(number(ui, 'height', 'H', '314'), 158, 131),
      state('compare', 'action-small', 17, 173),
      at(action('build', 'Compare with build', 112.53, 270, 24), 17, 205),
    ]),
    section('inspector-appearance', 'Appearance', 76.69, 131, [
      icon('corners', 'SHAPE_CORNERS', 268, 18),
      at(number(ui, 'radius', 'R', '0'), 17, 47),
      at(number(ui, 'opacity', '%', '100'), 158, 47),
      state('clip', 'checkbox-on', 17, 89),
    ]),
    section('inspector-fill', 'Fill', 17.86, 141, [
      instance('add', 'mini-plus', 265, 15),
      state('solid', 'paint-row', 17, 47),
      state('blend', 'select-field', 17, 89),
    ]),
    section('export-panel', 'Export', 41.28, 405, [
      hint('selection', 'Selection', 47, 50),
      text('cover', 'Cover', 73.2, 47, 210, 15, 'small_medium'),
      state('format', 'segments-format', 17, 70),
      state('scale', 'segments-scale', 17, 112),
      state('background', 'segments-background', 17, 154),
      state('save', 'action-wide', 17, 196),
      hint('copy', 'Copy selection as', 238),
      ...[['PNG', 25.84], ['SVG', 25.08], ['HTML', 34.73]].map(([label, labelWidth], i) =>
        at(action('copy-' + i, label, labelWidth, copyWidth), 17 + i * (copyWidth + 8), 257)),
      hint('size', '314 × 314 pixels', 299),
      ...prototypeActions(322, false),
    ]),
    section('prototype-controls', 'Prototype', 61.88, 214, [
      at(select(ui, 'click', 'On click', 'Nothing', false, 270, 62.75), 17, 47),
      at(select(ui, 'more', 'Another trigger', 'Choose…', false, 270, 103.19), 17, 89),
      ...prototypeActions(131, true),
    ]),
  ]
}
