import { segments } from './choices.mjs'

export function states(ui, mode) {
  const { frame, rect, text, icon, state } = ui
  function slider(id, x, y, width, position) {
    return frame(id, 'Slider', x, y, width, 24, [
      rect(id+'-rail', 'Track', 0, 10, width, 4, 'layer_03', 2),
      rect(id+'-amount', 'Value', 0, 10, position, 4, 'bg_accent', 2),
      rect(id+'-handle', 'Handle', position-9, 3, 18, 18, 'knob', 9,
        { stroke:'border_base', shadow:'editor/elevation/knob' }),
    ])
  }
  function heading(id, title, y) {
    return text(id, title, 16, y, 488, 16, 'ui_medium')
  }
  function setting(id, y, label, control, detail) {
    const height = Math.max(detail ? 32 : 16, control.height)
    const offset = (height - (detail ? 32 : 16)) / 2
    const width = 488 - control.width - 20
    const children = [text(id+'-label', label, 0, offset, width, 16)]
    if (detail) children.push(text(id+'-detail', detail, 0, 17, width, 15, 'small', 'text_muted'))
    children.push({ ...control, x:488-control.width, y:(height-control.height)/2 })
    return frame(id, label, 16, y-offset, 488, height, children)
  }
  const preferences = frame('preferences', 'Preferences', 0, 0, 520, 620, [
    heading('title', 'Preferences', 16),
    icon('close', 'CLOSE', 488, 16, 16, 'icon_base'),
    heading('appearance', 'Appearance', 52),
    setting('theme', 85, 'Theme', state('theme-control', 'segments-theme', 0, 0)),
    setting('colours', 117, 'Colour themes', frame('choose', 'Choose or import…', 0, 0, 136.05, 28, [
      text('choose-label', 'Choose or import…', 12, 6, 112.05, 16, 'ui_medium'),
    ], { fill:'bg_button_neutral', radius:'editor/metrics/button/regular/radius', shadow:'editor/elevation/button_neutral' }),
      mode === 'dark' ? 'Blume Soft' : 'Ink Light'),
    setting('motion', 165, 'Motion', state('motion-control', 'segments-motion', 0, 0)),
    setting('compact', 197, 'Compact inspector', state('compact-toggle', 'switch-off', 0, 0),
      'Show only position, size and fill.'),
    heading('canvas', 'Canvas', 252),
    setting('wheel', 279, 'Mouse wheel', segments(ui, 'wheel-control', ['Pans', 'Zooms'], 0),
      'Ctrl and the wheel always zoom.'),
    setting('scrolling', 321, 'Scrolling up', segments(ui, 'scrolling-control', ['Zooms in', 'Zooms out'], 0),
      'Also applies to touchpad pinch gestures.'),
    setting('speed', 369, 'Scroll speed', slider('speed-control', 0, 0, 150, 45)),
    setting('momentum', 401, 'Momentum', state('momentum-toggle', 'switch-on', 0, 0),
      'The canvas eases to a stop. Off when motion is reduced.'),
    setting('layers', 449, 'Snap to layers', state('layers-toggle', 'switch-on', 0, 0)),
    setting('pixels', 487, 'Snap to whole pixels', state('pixels-toggle', 'switch-on', 0, 0)),
    setting('grid', 519, 'Pixel grid', state('grid-toggle', 'switch-on', 0, 0),
      'Shown when zoomed in far enough.'),
    heading('nudge', 'Nudge', 574),
    setting('arrows', 607, 'Arrow keys', frame('nudge-field', 'Nudge distance', 0, 0, 84, 28, [
      text('nudge-value', '1', 8, 6, 68, 16),
    ], { fill:'bg_base', radius:'md', shadow:'editor/elevation/input' })),
  ], { fill:'layer_01', radius:'editor/metrics/dialog/radius', clip:true, shadow:'editor/elevation/overlay' })

  function spectrum(id, name, y, height, radius, angle, colors) {
    const stops = colors.map((color, i) => ({color, offset:i/(colors.length-1)}))
    return { ...rect(id, name, 12, y, 208, height, null, radius), fill:{type:'linear', angle, stops} }
  }
  function handle(id, name, x, y, fill) {
    return { ...rect(id, name, x, y, 14, 14, null, 7, { stroke:'white', weight:2 }),
      fill, shadow:{ x:0, y:0, blur:2, spread:0, color:'#00000073' } }
  }
  const picker = frame('colour-picker', 'Solid colour', 0, 0, 232, 278, [
    spectrum('saturation', 'Saturation', 12, 140, 'sm', 0, ['#FFFFFF', '#FF3400']),
    spectrum('value', 'Value', 12, 140, 'sm', 90, ['#00000000', '#000000']),
    handle('colour', 'Picked colour', 175.48, 5, '#FF592E'),
    spectrum('hue', 'Hue', 163, 12, 6, 0,
      ['#FF0000', '#FFFF00', '#00FF00', '#00FFFF', '#0000FF', '#FF00FF', '#FF0000']),
    handle('hue-handle', 'Hue handle', 12.13, 162, '#FF3400'),
    text('opacity', 'Opacity', 12, 188, 208, 16, 'small'),
    slider('opacity-control', 12, 208, 208, 199),
    icon('sample', 'PAINT_PICK', 15, 247),
    text('screen', 'Pick from the screen', 42, 247.5, 178, 15, 'small', 'text_muted'),
  ], { fill:'layer_01', radius:'md', stroke:'std_border', shadow:'editor/elevation/md',
    appearance:{ stroke:{ base:{ opacity:0.5 } } } })
  return [preferences, picker]
}
