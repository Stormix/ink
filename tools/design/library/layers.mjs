export function layers({ frame, rect, text, icon, instance, master, board }) {
  const controls = []
  function add(node, builder, capture, family, state, properties) {
    controls.push(master(node, builder, capture, family, state, properties))
  }
  const caption = (id, label, x, y) => text(id, label, x, y, 246, 20, 'ui_medium', 'text_muted')
  const rule = (id, y, width) => rect(id, 'Divider', 0, y, width, 1, 'border_base')
  controls.push(caption('tabs-title', 'Sidebar navigation', 32, 113),
    caption('pages-title', 'Pages', 328, 113), caption('rows-title', 'Layer tree', 624, 113))
  for (const [i, [key, capture]] of [['PLUS', 'page-new'], ['MORE', 'page-actions'], ['EYE', 'eye'],
    ['UNLOCK', 'lock'], ['CLOSE', 'find-clear']].entries()) {
    const id = 'mini-' + key.toLowerCase()
    add(frame(id, 'Mini button / ' + key, 32+i*38, 156, 22, 22, [icon(id+'-glyph', key, 3, 3)], { radius: 'sm' }),
      'widgets::mini', capture, 'Mini button', { Icon: key })
  }
  for (const [i, [name, selected, narrow]] of [
    ['Layers', true, false], ['Components', false, false], ['Slides', false, false],
    ['Layers', true, true], ['Components', false, true], ['Slides', false, true],
  ].entries()) {
    const id = 'panel-tab-' + name.toLowerCase() + (narrow ? '-compact' : '')
    const type = narrow ? (selected ? 'small_medium' : 'small') : (selected ? 'ink/type/tab_active' : 'ink/type/tab_label')
    const width = [50, 87.42, 45.6, 43, 76, 41][i]
    add(frame(id, 'Panel tab / ' + name + (narrow ? ' / Compact' : ''), 32+[0,55,147][i%3], narrow ? 223 : 187, width, 32, [
      text(id + '-label', name, 4, narrow ? 8.5 : 7.5, width-6, narrow ? 15 : 17, type, selected ? 'text_base' : 'text_muted'),
    ], { radius: 'sm' }), 'widgets::panel_tab', 'tab/'+name, 'Panel tab',
    { Tab: name, Layout: narrow ? 'Compact' : 'Regular' }, { Label: id + '-label' })
  }
  for (const narrow of [false, true]) {
    const suffix = narrow ? '-compact' : ''
    const id = 'layers-header' + suffix
    const w = narrow ? 224 : 256
    const names = ['layers', 'components', 'slides']
    const tabs = names.map((role, i) => instance('tab-'+role+suffix, 'panel-tab-'+role+suffix,
      (narrow ? [13,56,132] : [9,61,150.42])[i], 10))
    const size = narrow ? 22 : 32
    const inset = (size - 16)/2
    add(frame(id, 'Layers header / ' + (narrow ? 'Compact' : 'Regular'), 32, narrow ? 329 : 266, w, 'ink/metrics/panel_header', [
      ...tabs, frame('toggle-layers'+suffix, 'Show or hide the left panel', narrow ? 185 : 212, (52-size)/2, size, size,
        [icon(id+'-glyph', 'PANEL_LEFT', inset, inset)]), rule(id+'-rule', 51, w),
    ]), 'layers::header', 'layers', 'Layers header', { Layout: narrow ? 'Compact' : 'Regular' })
  }
  add(frame('pages-header', 'Pages header', 328, 145, 256, 40, [
    text('pages-header-label', 'Pages', 17, 12, 195, 16, 'ui_medium'),
    instance('page-new', 'mini-plus', 220, 9),
  ]), 'tabs_pages::list', 'pages', null, { View: 'Pages' })
  for (const [i, state] of ['Selected', 'Default', 'Hover', 'Focus'].entries()) {
    const id = 'page-row' + (i === 1 ? '' : '-'+state.toLowerCase())
    const selected = i === 0
    const children = [text(id+'-label', 'Page ' + (i+1), 9, 7, 197, 16,
      selected ? 'ui_medium' : 'ui', selected ? 'ink/on_row' : 'text_base')]
    if (selected) children.push(instance('page-actions', 'mini-more', 212, 4))
    add(frame(id, 'Page / ' + state, 336, 188+i*40, 240, 30, children,
      { radius: 'sm', fill: selected ? 'ink/row' : i === 2 ? 'hover' : null, stroke: i === 3 ? 'border_focus' : null }),
    'tabs_pages::line', 'page/{id}', 'Page', { State: state }, { Label: id+'-label' })
  }
  controls.push(caption('search-title', 'Find a layer', 32, 407))
  for (const [i, state] of ['Empty', 'Focused', 'Results', 'Compact'].entries()) {
    const id = 'search-layers' + (i ? '-'+state.toLowerCase() : '')
    const compact = i === 3, width = compact ? 190 : 222
    const children = [
      icon(id+'-glyph', 'SETTINGS_SEARCH', 10, 10, 14),
      text(id+'-label', i === 2 ? 'Cover' : 'Find a layer', 32, 9, i === 2 ? 72 : 143.8, 16, 'ui', i === 2 ? 'text_base' : 'text_faint'),
    ]
    if (i < 2) children.push(text(id+'-shortcut', 'Ctrl F', 183.8, 9.5, 34, 15, 'small', 'text_faint'))
    if (i === 1) children.push(rect(id+'-caret', 'Caret', 31, 9, 1, 16, 'text_base'))
    if (i === 2) children.push(text(id+'-count', '1 of 1', 106, 0, 40, 34, 'small', 'text_muted'),
      icon(id+'-up', 'SETTINGS_UP', 153, 9), icon(id+'-down', 'SETTINGS_DOWN', 175, 9),
      instance(id+'-clear', 'mini-close', 194, 6))
    add(frame(id, 'Find a layer / ' + state, 32, 443+i*47, width, 'ink/metrics/control', children,
      { radius: 'sm', fill: 'ink/field', stroke: i === 1 || i === 2 ? 'border_focus' : null }),
    'layers::find_bar', 'find-layer', 'Find a layer', { State: state }, { Label: id+'-label' })
  }
  const rows = [
    ['frame', 'Player', 'FRAME', 'Expanded'], ['path', 'favorite', 'PATH'], ['group', 'Controls', 'GROUP'],
    ['text', 'Mira Vale', 'TEXT'], ['frame-selected', 'Cover', 'FRAME', 'Selected'],
    ['rect', 'Background', 'RECT'], ['ellipse', 'Play', 'ELLIPSE'], ['image', 'Artwork', 'IMAGE'],
    ['component', 'Transport', 'COMPONENT'], ['instance', 'Pause', 'INSTANCE'], ['text-hover', 'Title', 'TEXT', 'Hover'],
    ['text-hidden', 'Duration', 'TEXT', 'Hidden'], ['text-locked', 'Time', 'TEXT', 'Locked'],
    ['text-focus', 'Track', 'TEXT', 'Focus'],
  ]
  for (const [i, [slug, label, kind, state = 'Default']] of rows.entries()) {
    const id = 'layer-'+slug
    const root = state === 'Expanded', selected = state === 'Selected'
    const tint = ['COMPONENT', 'INSTANCE'].includes(kind) ? 'ink/component' : selected ? 'ink/on_row' : 'icon_muted'
    const children = []
    if (['FRAME', 'GROUP', 'COMPONENT', 'INSTANCE'].includes(kind))
      children.push(icon(id+'-arrow', root ? 'CHEVRON_DOWN' : 'CHEVRON_RIGHT', root ? 9 : 25, 10, 12))
    const copy = text(id+'-label', label, root ? 49 : 65, 8, root ? 182 : 166, 16,
      root || selected ? 'ink/type/layer_active' : 'ink/type/layer_label', selected ? 'ink/on_row' : 'text_base')
    const glyph = icon(id+'-glyph', kind, root ? 25 : 41, 8, 16, tint)
    if (state === 'Hidden') glyph.opacity = copy.opacity = 0.5
    children.push(glyph, copy)
    if (state === 'Hover') children.push(instance(id+'-lock', 'mini-unlock', 187, 5), instance(id+'-eye', 'mini-eye', 209, 5))
    if (state === 'Hidden') children.push(icon(id+'-eye', 'EYE_OFF', 212, 8))
    if (state === 'Locked') children.push(icon(id+'-lock', 'LOCK', 190, 8))
    add(frame(id, 'Layer / '+kind+' / '+state, 624, 145+i*36, 240, 32, children,
      { radius: 'sm', fill: selected ? 'ink/row' : state === 'Hover' ? 'hover' : null,
        stroke: state === 'Focus' ? 'border_focus' : null }),
    'layers::line', 'row', 'Layer', { Kind: kind, State: state }, { Label: id+'-label' })
  }
  controls.push(caption('pages-notes', 'Layout', 328, 407))
  for (const [i, note] of ['256 px sidebar', '52 px navigation', '40 px heading', '30 px page row',
    '34 px search field', '33 px tree row', '16 px per level'].entries())
    controls.push(text('layers-metric-'+i, note, 328, 444+i*26, 220, 20, 'mono', 'text_muted'))

  const tree = [
    ['player', 'frame'], ['favorite', 'path'], ['options', 'path', 'options'], ['collapse', 'path', 'collapse'],
    ['controls', 'group'], ['progress', 'group', 'Progress'], ['artist', 'text'], ['title', 'text', 'Parallel Lines'],
    ['cover', 'frame-selected'], ['heading', 'text', 'N O W   P L A Y I N G'],
  ].map(([key, kind, label], index) => {
    const id = 'pilot-' + key
    return frame(id, 'layer/'+key, 0, 33*index, 256, 33, [
      instance(id+'-row', 'layer-'+kind, 8, 0, label ? { Label: label } : {}),
    ])
  })
  const panel = master(frame('layers-panel', 'Layers / Player', 32, 132, 256, 532, [
    instance('pilot-header', 'layers-header', 0, 0),
    frame('pilot-pages', 'Pages', 0, 52, 256, 81, [
      instance('pilot-pages-title', 'pages-header', 0, 0),
      instance('pilot-page-1', 'page-row-selected', 8, 40),
      rule('pilot-pages-rule', 80, 256),
    ]),
    frame('pilot-find', 'Find a layer', 0, 133, 256, 54, [instance('pilot-search', 'search-layers', 17, 14)]),
    frame('pilot-tree', 'Layer tree', 0, 187, 256, 345, tree),
  ], { fill: 'bg_base', stroke: 'border_base', radius: 'xl', shadow: 'editor', clip: true }),
  'layers::panel', 'layers', null, { Page: 'Page 1', Selection: 'Cover' })
  return [
    board('layers-controls', 'Layers', 'Choose a variant, then edit its label in the instance.', 0, 0, 900, 680, controls),
    board('layers-examples', 'Player', 'The same selection in Blume Soft, Ink Light and Ink Classic.', 964, 0, 900, 704,
      [frame('layers-dark', 'Blume Soft', 32, 132, 256, 532, [{ ...panel, x: 0, y: 0 }], { mode: 'dark' }),
        instance('layers-light', 'layers-panel', 322, 132, {}, { design: { theme: { mode: 'light' } } }),
        instance('layers-classic', 'layers-panel', 612, 132, {}, { design: { theme: { mode: 'classic' } } })],
    ),
  ]
}
