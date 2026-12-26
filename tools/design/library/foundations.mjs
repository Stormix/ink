export function foundations({ frame, rect, text, icon, board, value, glyphs }) {
  const surfaces = ['ink/canvas', 'bg_base', 'layer_01', 'layer_02', 'ink/field', 'border_base', 'border_focus',
    'text_base', 'text_muted', 'icon_muted', 'text_faint', 'bg_accent', 'ink/row', 'ink/on_row', 'ink/component',
    'ink/selection', 'ink/guide', 'ink/live', 'editor/color/warning/fg', 'editor/color/danger/fg']
  const modes = [['dark', 'Blume Soft'], ['light', 'Ink Light'], ['classic', 'Ink Classic']]
  const palettes = modes.map(([mode, label], index) => {
    const swatches = surfaces.map((role, i) => {
      const id = mode + '-color-' + i
      return frame(id, role, 24 + i%2*158, 85 + Math.floor(i/2)*45, 154, 34, [
        rect(id+'-color', 'Swatch', 0, 0, 34, 34, role, 'sm', { stroke: 'border_base' }),
        text(id+'-role', role.replace('editor/color/', ''), 43, 0, 110, 34, 'ui'),
      ])
    })
    const people = Array.from({ length: 6 }, (_, i) =>
      rect(mode+'-presence-'+i, 'Presence '+(i+1), 24+48*i, 587, 34, 34, 'ink/presence/'+i, 17))
    return frame('palette-'+mode, label, 32+index*376, 122, 360, 656, [
      text(mode+'-name', label, 24, 22, 276, 28, 'ink/type/panel_title'),
      text(mode+'-mode', 'mode / ' + mode, 24, 50, 180, 17, 'mono', 'text_muted'),
      ...swatches, text(mode+'-people', 'Agent presence', 24, 549, 250, 22, 'ui_medium'), ...people,
    ], { mode, fill:'bg_base', stroke:'border_base', radius:'xl' })
  })
  const colors = board('appearance', 'Ink UI', 'Edit input variables to change the theme. Bind controls to the computed roles shown here.',
    0, 0, 1176, 810, palettes)
  const names = ['ink/type/panel_title', 'ink/type/tab_active', 'ink/type/tab_label', 'ink/type/layer_active', 'ink/type/layer_label',
    'editor/type/ui', 'editor/type/ui_medium', 'editor/type/text_small_medium', 'editor/type/small', 'editor/type/small_medium',
    'editor/type/mono', 'menu/type/ui_compact', 'menu/type/small_medium']
  const details = names.flatMap((name, i) => [
    text('type-name-'+i, name, 32, 127+i*43, 226, 32, 'mono', 'text_muted'),
    text('type-sample-'+i, i === 10 ? 'x 26    y 63    w 314    h 314' : 'Player  /  Parallel Lines', 286, 127+i*43, 278, 32, name),
  ])
  details.push(rect('metrics-split', 'Divider', 567, 127, 1, 551, 'border_base'))
  for (const [i, role] of ['xs', 'sm', 'md', 'lg', 'xl'].entries()) {
    const x = 611 + i*93
    details.push(rect('radius-'+role, 'Radius '+role, x, 139, 66, 54, 'ink/row', role),
      text('radius-label-'+role, 'radius/' + role, x, 201, 88, 18, 'mono', 'text_muted'))
  }
  for (const [i, [name, role]] of [['Editor', 'editor'], ['Menu', 'menu']].entries()) {
    details.push(frame('depth-'+role, name + ' elevation', 611+i*232, 261, 205, 76, [
      text(role+'-depth-label', name + ' / floating', 16, 0, 174, 76, 'ui_medium'),
    ], { shadow: role, fill:role+'/color/layer_01', stroke:role+'/color/border_base', radius:role+'/radius/md' }))
  }
  for (const [i, role] of ['ink/gutter', 'ink/metrics/control', 'ink/bar_height', 'ink/metrics/panel_header'].entries()) {
    details.push(text('measure-label-'+i, role, 611, 369+i*36, 227, 26, 'mono', 'text_muted'),
      rect('measure-'+i, 'Dimension', 848, 378+i*36, role, 8, 'bg_accent', 4))
  }
  details.push(text('motion-title', 'Motion', 611, 532, 246, 30, 'ink/type/panel_title'))
  for (const [i, [role, note]] of [['control', 'Toggle Compact inspector'], ['overlay', 'Open the Export menu'],
    ['disclosure', 'Expand Position & size']].entries()) {
    const ms = Math.round(value('editor/motion/'+role+'/duration_ms'))
    details.push(text('motion-'+role, role + '   ' + ms + ' ms', 611, 576+i*34, 212, 22, 'mono', 'text_muted'),
      text('motion-task-'+role, note, 827, 576+i*34, 240, 22))
  }
  const type = board('metrics', 'Type and geometry', 'Text and shadows use named styles. Try the motion examples in the native editor.',
    1240, 0, 1112, 728, details)
  const symbols = glyphs.flatMap((key, index) => {
    const x = 32 + (index%6)*180, y = 124 + Math.floor(index/6)*43
    return [icon('glyph-'+index, key, x, y, 22, 'text_base'),
      text('glyph-name-'+index, key.toLowerCase(), x+31, y, 143, 22, 'small', 'text_muted')]
  })
  return [colors, type, board('icons', 'Icons', 'Editable paths from Ink’s 24-unit icon grid. The stroke follows the theme.',
    0, 874, 1144, 147 + Math.ceil(glyphs.length/6)*43, symbols)]
}
