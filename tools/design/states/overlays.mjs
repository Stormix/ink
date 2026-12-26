function pageMenu({ frame, rect, text }) {
  const items = ['Rename…', 'Duplicate', 'Move up', 'Move down', 'Export as design…', 'Export as PNG…', 'Export as SVG…', 'Delete']
  const rows = items.map((label, index) => {
    const id = 'menu-item-' + index
    const y = 5 + index * 30 + (index >= 4 ? 9 : 0) + (index >= 7 ? 9 : 0)
    return frame(id, label, 5, y, 180, 'menu/metrics/popup_row/height', [
      text(id + '-label', label, 12, 6, 156, 18, 'menu/type/ui_compact', 'menu/color/text_base'),
    ], { radius: 'menu/metrics/popup_row/radius', opacity: [2, 3, 7].includes(index) ? 0.5 : 1 })
  })
  return frame('page-menu', 'Page actions', 0, 0, 190, 268, [
    ...rows,
    rect('page-menu-break-a', 'Divider', 0, 129, 190, 1, 'menu/color/border_muted'),
    rect('page-menu-break-b', 'Divider', 0, 228, 190, 1, 'menu/color/border_muted'),
  ], { fill: 'menu/color/layer_01', radius: 'menu/radius/md', stroke: 'menu/metrics/menu/border_color',
    weight: 'menu/metrics/menu/border_width', shadow: 'menu' })
}

function action(ui, id, label, x = 0, y = 0) {
  const width = { Discard: 68.39, Cancel: 64.31, Save: 52.42 }[label]
  const strong = label === 'Save'
  const button = ui.frame(id, 'Action / ' + label, x, y, width, 24, [
    ui.text(id + '-label', label, 12, 4, width - 24, 16, 'ui_medium', strong ? 'text_contrast' : 'text_base'),
  ], { fill: strong ? 'bg_contrast' : 'bg_button_neutral', radius: 'md',
    shadow: strong ? 'editor/elevation/button_contrast' : 'editor/elevation/button_neutral' })
  if (strong) {
    const highlight = 'editor/color/submit_highlight'
    button.design.bindings['appearance.fills.0.source.stops.0.color'] = highlight
    button.appearance = { fills: [{ source: {
      type: 'gradient', shape: 'linear', from: { x: 0, y: 0 }, to: { x: 0, y: 1 }, side: { x: 1, y: 0 },
      stops: [{ offset: 0, color: ui.value(highlight) }, { offset: 1, color: '#FFFFFF00' }],
    } }] }
  }
  return button
}

function confirmSave(ui) {
  const { frame, text, icon, rect } = ui
  const title = text('confirm-title', 'Save changes to Player?', 16, 16, 350, 20, 'ui_medium')
  const detail = text('confirm-detail', 'Edits made by you and connected agents will be lost if you don’t save them.',
    16, 40, 350, 40, 'ui', 'text_muted')
  // Rune's dialog overrides the Kit text sizes and leading.
  delete title.design.styles
  Object.assign(title.design.bindings, { font_family: 'editor/type/ui_medium/family', font_weight: 'editor/type/ui_medium/weight' })
  title.font_size = 15
  Object.assign(title.typography, { line_height: 20 / 15, letter_spacing: -0.13 })
  delete detail.design.styles
  Object.assign(detail.design.bindings, { font_family: 'editor/type/ui/family', font_weight: 'editor/type/ui/weight', font_size: 'editor/type/ui/size' })
  detail.typography.line_height = 20 / 12
  return frame('confirm-save', 'Confirm / Save changes', 0, 0, 400, 152, [
    title, detail, icon('confirm-close', 'CLOSE', 368, 16, 16, 'text_base'),
    rect('confirm-divider', 'Divider', 0, 96, 400, 1, 'border_base'),
    action(ui, 'confirm-discard', 'Discard', 16, 112),
    action(ui, 'confirm-cancel', 'Cancel', 259.27, 112),
    action(ui, 'confirm-accept', 'Save', 331.58, 112),
  ], { fill: 'layer_01', radius: 'editor/metrics/dialog/radius', shadow: 'editor/elevation/overlay' })
}

function notice({ frame, rect, text, instance }) {
  return frame('notice', 'Notice', 0, 0, 263.61, 47, [
    rect('notice-symbol', 'Success', 14, 20, 7, 7, 'ink/live', 3.5),
    text('notice-message', 'Nothing to update', 33, 8, 190, 16, 'ui_medium'),
    text('notice-detail', 'This document has no linked images', 33, 24, 195, 15, 'small', 'text_muted'),
    instance('notice-close', 'mini-close', 234.61, 12.5),
  ], { fill: 'bg_base', stroke: 'border_base', radius: 'xl', shadow: 'editor' })
}

function tooltip({ frame }, mode) {
  // HelpLook::system defines its own window colors outside Rune Kit.
  const dark = mode === 'dark'
  const ink = dark ? '#EDEDED' : '#1C1C1C'
  const cap = frame('tooltip-cap', 'Shortcut', 49, 4, 16, 16, [{
    id: 'tooltip-key', kind: 'text', name: 'Key', text: 'F', x: 0, y: 0, width: 16, height: 16,
    font_family: 'Inter', font_size: 11, font_weight: 500, fill: ink + 'B3',
    typography: { align: 'center', vertical_align: 'middle', line_height: 1 },
  }], { radius: 3 })
  cap.fill = ink + '14'
  const tip = frame('tooltip', 'Tool help', 0, 0, 72, 24, [{
    id: 'tooltip-text', kind: 'text', name: 'Label', text: 'Frame', x: 7, y: 4, width: 36, height: 16,
    font_family: 'Inter', font_size: 12, font_weight: 400, fill: ink,
    typography: { vertical_align: 'middle', line_height: 16 / 12 },
  }, cap], { radius: 5 })
  tip.fill = dark ? '#2B2B2B' : '#FAFAFA'
  tip.stroke = { color: dark ? '#FFFFFF24' : '#00000029', width: 1 }
  return tip
}

export function states(ui, mode) {
  return [
    pageMenu(ui), confirmSave(ui),
    action(ui, 'action-dismiss', 'Cancel'),
    action(ui, 'action-confirm', 'Save'),
    notice(ui), tooltip(ui, mode),
  ]
}
