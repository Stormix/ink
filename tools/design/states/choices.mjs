const centered = { direction:'row', justify:'center', align:'center' }

// Rune overrides the kit text styles' line heights for these controls.
function labelLine(ui, id, label, x, width, height, style, color) {
  const node = ui.text(id, label, x, 0, width, height, style, color)
  const { 'typography.line_height': _, ...bindings } = ui.styles[node.design.styles.text].bindings
  node.design = { bindings:{ ...bindings, ...node.design.bindings } }
  node.typography.line_height = height / node.font_size
  return { ...node, width_mode:'fit' }
}

export function segments(ui, id, labels, selected, width = 232, height = 'editor/metrics/segmented/height') {
  const { frame } = ui
  const look = 'editor/metrics/segmented_look/'
  const cell = width / labels.length
  // Rune draws the raised control's half-pixel rings outside its boxes.
  const surface = part => ({
    radius:'editor/metrics/segmented/radius', fill:look+part+'_fill',
    stroke:look+part+'_border_color', weight:look+part+'_border_width',
    appearance:{ stroke:{ align:'outside' } },
  })
  const options = labels.map((label, i) => {
    const active = i === selected
    const key = id+'-'+i
    return frame(key, label, cell*i, 0, cell, height, [
      labelLine(ui, key+'-label', label, 0, cell, 13, 'ui', look+(active ? 'active_ink' : 'inactive_ink')),
    ], { layout:centered, ...(active && surface('indicator')) })
  })
  return frame(id, 'Segments / '+labels[selected], 0, 0, width, height, options, surface('track'))
}

function toggle(ui, on) {
  const { frame, rect, value } = ui
  const id = on ? 'switch-on' : 'switch-off'
  const sw = 'editor/metrics/switch/mini/'
  function gradient(name, part, top, bottom, opacity) {
    const w = sw+part+'_width', h = sw+part+'_height'
    const node = rect(id+'-'+part+'-gradient', name, 0, 0, w, h, null, value(h)/2, { opacity })
    const stops = [top,bottom].map((role, offset) => {
      const key = 'editor/color/'+role
      node.design.bindings['fill.stops.'+offset+'.color'] = key
      return { offset, color:value(key) }
    })
    node.fill = { type:'linear', angle:90, stops }
    return node
  }
  const inset = value(sw+'inset')
  const left = on ? value(sw+'track_width') - value(sw+'knob_width') - inset : inset
  return frame(id, 'Mini switch / '+(on ? 'On' : 'Off'), 0, 0, sw+'track_width', sw+'track_height', [
    gradient('Sheen', 'track', 'depth_bottom', 'white', on ? 0.1 : 0.2),
    frame(id+'-knob', 'Knob', left, inset, sw+'knob_width', sw+'knob_height', [
      gradient('Depth', 'knob', 'depth_top', 'depth_bottom', 1),
    ], { fill:on ? 'knob_on' : 'knob', radius:value(sw+'knob_height')/2, stroke:'depth_top',
      weight:0.5, shadow:'editor/elevation/elements' }),
  ], { fill:on ? 'bg_accent' : 'layer_04', radius:value(sw+'track_height')/2 })
}

function clipping(ui, on) {
  const { frame, rect, value } = ui
  const id = on ? 'checkbox-on' : 'checkbox-off'
  const cb = 'editor/metrics/checkbox/'
  const size = value(cb+'size')
  const labelX = size + value('editor/metrics/checkbox_metrics/gap')
  return frame(id, 'Clip content', 0, 0, 96.27, 24, [
    rect(id+'-square', 'Control', 0, (24-size)/2, cb+'size', cb+'size', on ? cb+'fill' : null,
      cb+'radius', { stroke:on ? cb+'border' : 'border_weak', weight:cb+'border_width' }),
    ...(on ? [frame(id+'-mark', 'Check', (size-10)/2, 7, 10, 10, [], {
      kind:'path', path:'M3 7.18L5.03 8.85L9 3.5', view_box:{ x:0, y:0, width:12, height:12 },
      stroke:cb+'mark', weight:1.25, appearance:{ stroke:{ cap:'square' } },
    })] : []),
    labelLine(ui, id+'-label', 'Clip content', labelX, 96.27-labelX, 24, 'text_small', 'std_text'),
  ])
}

export function states(ui, mode) {
  return [
    toggle(ui, false), toggle(ui, true), clipping(ui, false), clipping(ui, true),
    segments(ui, 'segments-format', ['PNG', 'JPEG', 'WebP', 'SVG'], 0, 270, 'ink/metrics/control'),
    segments(ui, 'segments-scale', ['0.5×', '1×', '2×', '3×', '4×'], 1, 270, 'ink/metrics/control'),
    segments(ui, 'segments-background', ['None', 'White', 'Black'], 0, 270, 'ink/metrics/control'),
    segments(ui, 'segments-theme', ['System', 'Light', 'Dark'], mode === 'dark' ? 2 : 1),
    segments(ui, 'segments-motion', ['System', 'Reduced', 'Full'], 0),
    ...[...'VNJTLS'].map((initial, i) => {
      const id = 'avatar-'+i
      return ui.frame(id, 'Review / '+initial, 0, 0, 22, 22, [
        ui.frame(id+'-label', 'Initial', 0, 0, 22, 12.5, [], {
          kind:'text', text:initial, width_mode:'fit', font_family:ui.value('editor/type/ui/family'),
          font_size:10, font_weight:600, fill:'ink/on_presence',
          typography:{ align:'center', vertical_align:'middle', line_height:1.25 },
          design:{ bindings:{ font_family:'editor/type/ui/family' } },
        }),
      ], { fill:'ink/presence/'+i, radius:11, layout:centered })
    }),
  ]
}
