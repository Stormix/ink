export function controls({ frame, rect, text, icon, instance, master, board, value }) {
  const control = 'ink/metrics/control'
  const parts = [], overlays = []
  const title = (id, label, x, y) => text(id, label, x, y, 165, 22, 'ui_medium', 'text_muted')
  parts.push(title('fields-title', 'Fields and pickers', 32, 113),
    title('actions-title', 'Actions', 328, 113), title('choices-title', 'Selection', 624, 113))
  for (const [i, state] of ['Default', 'Focused', 'Mixed', 'Compact'].entries()) {
    const id = 'number-'+state.toLowerCase(), compact = i === 3
    const children = [
      text(id+'-tag', 'W', compact ? 8 : 11, 0, 18, 34, 'ui', 'text_muted', 'left', 'Property'),
      text(id+'-value', i === 2 ? 'Mixed' : '314', compact ? 26 : 40, 0, 66, 34,
        compact ? 'ui' : 'text_small_medium', i === 2 ? 'text_faint' : 'text_base', 'left', 'Value'),
    ]
    if (i === 1) children.push(rect(id+'-caret', 'Caret', 63, 8, 1, 18, 'text_base'))
    parts.push(master(frame(id, 'Numeric field / '+state, 32+(i%2)*141, 147+Math.floor(i/2)*45, compact ? 102 : 129,
      control, children, { fill: 'ink/field', radius: 'sm', stroke: i === 1 ? 'border_focus' : null }),
    'widgets::field', 'field/{key}', 'Numeric field', { State: state }, { Label: id+'-tag', Value: id+'-value' }))
  }
  for (const [i, state] of ['Default', 'Hover'].entries()) {
    const id = i === 0 ? 'select-field' : 'select-hover'
    parts.push(master(frame(id, 'Select / '+state, 32, 247+i*45, 270, control, [
      text(id+'-label', 'Layer', 11, 0, 69, 34, 'ui', 'text_muted'),
      text(id+'-value', 'Normal', 83, 0, 151, 34, 'ui', 'text_base', 'left', 'Value'),
      icon(id+'-arrow', 'CHEVRON_DOWN', 253, 11, 12),
    ], { fill: i ? 'hover' : 'ink/field', radius: 'sm' }),
    'widgets::select_trigger', '{key}/value', 'Select', { State: state }, { Label: id+'-label', Value: id+'-value' }))
  }
  parts.push(master(frame('fill-swatch', 'Colour swatch', 32, 349, 28, 28, [
    rect('fill-preview', 'Colour', 4, 4, 20, 20, 'bg_accent', 'xs', { stroke: 'border_strong' }),
  ], { radius:'sm' }), 'appearance/picker::swatch', 'swatch/{field}', null, { State: 'Solid' }))
  parts.push(master(frame('paint-row', 'Paint / Solid', 32, 394, 270, control, [
    rect('paint-bg', 'Field', 0, 0, 192, 34, 'ink/field', 'sm'),
    instance('paint-swatch', 'fill-swatch', 3, 3),
    text('paint-name', 'Accent', 35, 0, 92, 34),
    rect('paint-split', 'Divider', 135, 0, 1, 34, 'border_base'),
    text('paint-opacity', '100', 143, 0, 27, 34), text('paint-unit', '%', 171, 0, 16, 34, 'ui', 'text_muted'),
    instance('paint-visible', 'mini-eye', 194, 6), icon('paint-details', 'CHEVRON_RIGHT', 223, 9),
    icon('paint-remove', 'MINUS', 251, 9),
  ]), 'appearance/paints::line', 'line/{spot}', null, { State:'Solid' }, { Label:'paint-name', Opacity:'paint-opacity' }))
  parts.push(master(frame('align-tools', 'Alignment', 32, 446, 270, control,
    ['LEFT','CENTER_X','RIGHT','TOP','CENTER_Y','BOTTOM'].map((key,i) =>
      icon('align-'+i, 'ALIGN_'+key, 15+i*44.66, 9)),
    { radius:'sm', fill:'ink/field' }), 'widgets::action_choices', 'align', null, { State:'Rest' }))
  for (const [i, state] of ['Default', 'Hover', 'Pressed', 'Focus', 'Disabled'].entries()) {
    const id = 'button-'+state.toLowerCase()
    const children = [text(id+'-label', 'Create component', 0, 0, 174, 34, 'ui_medium', 'text_base', 'center')]
    if (i === 1 || i === 2)
      children.push(rect(id+'-state', 'State', 0, 0, 174, 34, i === 1 ? 'hover' : 'pressed', 'md'))
    parts.push(master(frame(id, 'Button / '+state, 328, 147+i*45, 174, control, children,
      { fill:'bg_button_neutral', radius:'md', opacity:i === 4 ? 0.45 : 1, stroke:i === 3 ? 'border_focus' : null }),
    'appearance/paints::button', '{key}', 'Button', { State:state }, { Label:id+'-label' }),
    text(id+'-example', state, 518, 147+i*45, 85, 34, 'small', 'text_muted'))
  }
  for (const [i, [id, label, w, h, strong]] of [
    ['action-wide', 'Export selection as PNG…', 270, 34, true],
    ['action-small', 'Compare sizes', 270, 24, false],
    ['action-dismiss', 'Cancel', 75, 28, false],
    ['action-confirm', 'Save', 75, 28, true],
  ].entries()) {
    parts.push(master(frame(id, 'Action / '+label, i === 3 ? 418 : 328, [394,446,493,493][i], w, h, [
      text(id+'-label', label, 0, 0, w, h, 'ui_medium', strong ? 'text_contrast' : 'text_base', 'center'),
    ], { fill: strong ? 'bg_contrast' : 'bg_button_neutral', radius:'md' }),
    ['exports::button', 'inspector::panel', 'chrome::confirm', 'chrome::confirm'][i],
    ['export-selection','inspector-compare-sizes',null,null][i], 'Action', { Action:label }, { Label:id+'-label' }))
  }
  const sw = 'editor/metrics/switch/regular/', cb = 'editor/metrics/checkbox/'
  for (const [i, on] of [false, true].entries()) {
    const id = on ? 'switch-on' : 'switch-off'
    const inset = value(sw+'inset'), left = on ? value(sw+'track_width')-value(sw+'knob_width')-inset : inset
    parts.push(master(frame(id, 'Switch / '+(on ? 'On' : 'Off'), 624+i*79, 152, sw+'track_width', sw+'track_height', [
      rect(id+'-knob', 'Knob', left, inset, sw+'knob_width', sw+'knob_height', on ? 'knob_on' : 'knob', 10),
    ], { fill:on ? 'bg_accent' : 'layer_04', radius:12 }), 'settings/preferences::toggle', 'switch/{title}',
    'Switch', { State:on ? 'On' : 'Off' }))
    const box = on ? 'checkbox-on' : 'checkbox-off'
    parts.push(master(frame(box, 'Checkbox / '+(on ? 'Checked' : 'Unchecked'), 624, 197+i*32, 168, 24, [
      rect(box+'-square', 'Control', 0, 4, cb+'size', cb+'size', on ? cb+'fill' : null, cb+'radius',
        { stroke:on ? cb+'border' : 'border_weak', weight:cb+'border_width' }),
      ...(on ? [icon(box+'-check', 'CHECK', 2, 6, 12, cb+'mark')] : []),
      text(box+'-label', 'Clip content', 28, 0, 140, 24),
    ]), 'inspector::clip_toggle', 'control', 'Checkbox', { State:on ? 'Checked' : 'Unchecked' }, { Label:box+'-label' }))
  }
  const segmented = 'editor/metrics/segmented_look/'
  for (const [i, [key, labels, selected]] of [
    ['format', ['PNG','JPEG','WebP','SVG'], 0], ['scale', ['0.5×','1×','2×','3×','4×'], 1],
    ['background', ['None','White','Black'], 0], ['theme', ['System','Light','Dark'], 0],
    ['motion', ['System','Reduced','Full'], 0],
  ].entries()) {
    const id = 'segments-'+key, width = 270/labels.length
    parts.push(master(frame(id, 'Segments / '+key, 624, 281+i*46, 270, 34, [
      rect(id+'-selection', 'Selected', width*selected, 0, width, 34, segmented+'indicator_fill', 'md',
        { stroke:segmented+'indicator_border_color', weight:segmented+'indicator_border_width' }),
      ...labels.map((label,j) => text(id+'-'+j, label, width*j, 0, width, 34, 'ui_medium',
        segmented + (j === selected ? 'active_ink' : 'inactive_ink'), 'center')),
    ], { radius:'editor/metrics/segmented/radius', fill:segmented+'track_fill',
      stroke:segmented+'track_border_color', weight:segmented+'track_border_width' }),
    i < 3 ? 'exports::panel' : 'settings/preferences::choice',
    i < 3 ? 'export-'+key : 'choice/'+(i === 3 ? 'Theme' : 'Motion'), 'Segments', { Options:key }))
  }
  const tools = [['SELECT','tool-select'], ['HAND','tool-hand'], ['FRAME','tool-frame'], ['RECT','tool-rectangle'],
    ['ELLIPSE','tool-ellipse'], ['SETTINGS_POLYGON','polygon'], ['PEN','tool-pen'], ['TEXT','tool-text'],
    ['SETTINGS_NOTE','note'], ['IMAGE','place-image'], ['COMMENT','comment']]
  parts.push(title('canvas-tools-label', 'Canvas tools', 32, 550), title('presence-label','Agent presence',624,550))
  for (const [i, [key, capture]] of tools.entries()) {
    const id = 'canvas-'+capture
    parts.push(master(frame(id, 'Canvas tool / '+key, 32+i*43, 592, 34, 36, [
      icon(id+'-icon', key, 7, 8, 20, i === 0 ? 'submit_fg' : 'text_base'),
    ], { radius:'md', fill:i === 0 ? 'bg_accent' : null }), 'settings/toolbar::tools', capture, 'Canvas tool',
    { Tool: key, State:i === 0 ? 'Selected' : 'Rest' }))
  }
  for (const [i, initial] of [...'VNJTLS'].entries()) {
    const id = 'avatar-'+i
    parts.push(master(frame(id, 'Agent / '+(i+1), 624+i*37, 601, 17, 17, [
      text(id+'-label', initial, 0, 0, 17, 17, 'small_medium', 'ink/on_presence', 'center'),
    ], { fill:'ink/presence/'+i, radius:8.5 }), 'widgets::avatar', null, 'Avatar',
    { Colour:String(i+1) }, { Label:id+'-label' }))
  }

  overlays.push(title('menu-label', 'Page actions', 32, 113), title('confirm-label', 'Confirmation', 290, 113),
    title('tooltip-label', 'Tooltip', 696, 113))
  const items = ['Rename…', 'Duplicate', 'Move up', 'Move down', 'Export as design…', 'Export as PNG…', 'Export as SVG…', 'Delete']
  const menu = items.map((label, i) => {
    const id = 'menu-item-'+i
    return frame(id, label, 6, 6+i*30+(i>=4 ? 9 : 0)+(i>=7 ? 9 : 0), 178, 'menu/metrics/popup_row/height', [
      text(id+'-label', label, 10, 0, 158, 30, 'menu/type/ui_compact', i === 7 ? 'menu/color/danger/fg' : 'menu/color/text_base'),
    ], { radius:'menu/metrics/popup_row/radius', opacity:i === 2 ? 0.45 : 1, fill:i === 1 ? 'menu/color/hover' : null })
  })
  overlays.push(master(frame('page-menu', 'Page actions', 32, 154, 190, 270, [
    ...menu, rect('page-menu-break-a','Divider',6,130,178,1,'menu/color/border_muted'),
    rect('page-menu-break-b','Divider',6,229,178,1,'menu/color/border_muted'),
  ], { radius:'menu/radius/md', fill:'menu/color/layer_01', stroke:'menu/metrics/menu/border_color',
    weight:'menu/metrics/menu/border_width', shadow:'menu' }), 'tabs_pages::overlays', 'page-menu', null, { State:'Open' }))
  overlays.push(master(frame('confirm-save', 'Confirm / Save changes', 290, 154, 357, 151, [
    text('confirm-title', 'Save changes to Player?', 16, 16, 320, 27, 'ink/type/tab_active'),
    text('confirm-detail', 'Unsaved changes will be lost.', 16, 50, 320, 24, 'ui', 'text_muted'),
    instance('confirm-cancel', 'action-dismiss', 171, 105),
    instance('confirm-discard', 'action-dismiss', 16, 105, { Label:'Discard' }),
    instance('confirm-accept', 'action-confirm', 258, 105),
  ], { radius:'editor/metrics/dialog/radius', fill:'layer_01', stroke:'border_base', shadow:'editor' }),
  'chrome::confirm', 'confirm', null, { State:'Close tab' }, { Title:'confirm-title', Detail:'confirm-detail' }))
  overlays.push(master(frame('tooltip', 'Tool help', 696, 154, 135, 34, [
    text('tooltip-text', 'Frame', 10, 0, 83, 34, 'ui_medium'), text('tooltip-key', 'F', 104, 0, 20, 34, 'mono','text_muted','center'),
  ], { fill:'layer_01', stroke:'border_base', radius:'md', shadow:'editor' }),
  'settings/toolbar::tools', null, null, { State:'Hover' }, { Label:'tooltip-text', Key:'tooltip-key' }))
  overlays.push(title('notice-label','Feedback',290,338))
  overlays.push(master(frame('notice', 'Notice', 290, 379, 357, 45, [
    icon('notice-symbol','CHECK',14,14,17,'ink/live'), text('notice-message','Copied as PNG',42,0,264,45),
    instance('notice-close','mini-close',321,11.5),
  ], { fill:'bg_base', stroke:'border_base', radius:'xl', shadow:'editor' }),
  'chrome::notice', 'notice', null, { State:'Success' }, { Label:'notice-message' }))
  return [
    board('inputs', 'Shared controls', 'Use the instance properties to set labels and values. Switch states in the variant selector.',
      0, 744, 926, 680, parts),
    board('overlays', 'Menus and feedback', 'Menu typography, corner radii and elevation use the menu kit.',
      990, 744, 874, 469, overlays),
  ]
}
