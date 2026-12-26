const control = 'ink/metrics/control'
const field = { fill:'ink/field', radius:'sm' }

function focusRing(ui, id, width, height, radius, weight, gap) {
  const pad = gap + weight
  return ui.rect(id+'-ring', 'Focus ring', -pad, -pad, width+2*pad, height+2*pad, null,
    ui.value('editor/radius/'+radius)+pad, { stroke:'border_focus', weight })
}

function variable(ui, id, x) {
  return ui.icon(id, 'DESIGN_BOUND', x, 11, 12, 'text_faint')
}

export function number(ui, id, label, value, state='default', width=state === 'compact' ? 102 : 129) {
  const compact = state === 'compact', focused = state === 'focused'
  const start = compact ? 26 : 40
  const children = [ui.text(id+'-tag', label, compact ? 8 : 11, 9, 18, 16, 'ui', 'text_muted')]
  if (focused) {
    children.push(focusRing(ui, id, width, ui.value(control), 'sm', 1, 0))
    children.push(ui.rect(id+'-selection', 'Selected value', start, 7, 22, 20, 'ink/selection', 2, { opacity:0.4 }))
  }
  children.push(
    ui.text(id+'-value', value, start, compact ? 9 : 7.25, width-start-20, compact ? 16 : 19.5,
      compact ? 'ui' : 'text_small_medium', state === 'mixed' ? 'text_faint' : 'text_base', 'left', 'Value'),
    variable(ui, id+'-variable', width-17),
  )
  return ui.frame(id, 'Numeric field / '+label, 0, 0, width, control, children, field)
}

export function select(ui, id, label, value, hover=false, width=270, valueX=48.38) {
  const children = []
  if (hover) children.push(ui.rect(id+'-hover', 'Hover', 0, 0, width, control, 'hover', 'sm'))
  children.push(
    ui.text(id+'-label', label, 11, 9, valueX-11, 16, 'ui', 'text_muted'),
    ui.text(id+'-value', value, valueX, 9, width-valueX-23, 16, 'ui', 'text_base', 'left', 'Value'),
    ui.icon(id+'-arrow', 'CHEVRON_DOWN', width-17, 11, 12),
  )
  return ui.frame(id, 'Select / '+label, 0, 0, width, control, children, field)
}

const solid = '#FF592E'
function swatch(ui, id, x, y) {
  const chip = ui.rect(id+'-colour', 'Colour', 4, 4, 20, 20, null, 'xs', { stroke:'border_strong' })
  chip.fill = solid
  return ui.frame(id, 'Colour swatch', x, y, 28, 28, [chip], { radius:'sm' })
}

function paint(ui) {
  return ui.frame('paint-row', 'Paint / Solid', 0, 0, 270, control, [
    ui.rect('paint-bg', 'Colour field', 0, 0, 136, control, 'ink/field', 'sm'),
    swatch(ui, 'paint-swatch', 3, 3),
    ui.text('paint-name', solid, 37, 9, 79, 16),
    variable(ui, 'paint-variable', 119),
    ui.rect('paint-alpha', 'Opacity field', 140, 0, 52, control, 'ink/field', 'sm'),
    ui.text('paint-opacity', '100', 147, 9, 27, 16),
    ui.text('paint-unit', '%', 174.2, 9, 17.8, 16, 'ui', 'text_muted'),
    ui.instance('paint-visible', 'mini-eye', 196, 6),
    ui.icon('paint-details', 'CHEVRON_RIGHT', 225, 9),
    ui.icon('paint-remove', 'MINUS', 251, 9),
  ])
}

export function button(ui, id, label, width=270, state='default', height=control, labelWidth=width) {
  const contrast = state === 'contrast'
  const children = []
  if (contrast) {
    const white = ui.value('editor/color/white')
    const sheen = ui.rect(id+'-sheen', 'Highlight', 0, 0, width, height, null, 'md')
    sheen.fill = { type:'linear', angle:90, stops:[{ offset:0, color:white+'33' }, { offset:1, color:white+'00' }] }
    children.push(sheen)
  }
  if (state === 'hover' || state === 'pressed')
    children.push(ui.rect(id+'-state', 'State', 0, 0, width, height, state, 'md'))
  const h = typeof height === 'string' ? ui.value(height) : height
  if (state === 'focus')
    children.push(focusRing(ui, id, width, h, 'md', ui.value('editor/metrics/focus_ring/width'),
      ui.value('editor/metrics/focus_ring/offset')))
  children.push(ui.text(id+'-label', label, (width-labelWidth)/2, (h-16)/2, labelWidth, 16, 'ui_medium',
    contrast ? 'text_contrast' : 'text_base', labelWidth === width ? 'center' : 'left'))
  return ui.frame(id, label, 0, 0, width, height, children, {
    fill:contrast ? 'bg_contrast' : 'bg_button_neutral', radius:'md',
    shadow:contrast ? 'editor/elevation/button_contrast' : 'editor/elevation/button_neutral',
  })
}

export function states(ui, mode) {
  return [
    ...['default','focused','mixed','compact'].map(state =>
      number(ui, 'number-'+state, 'W', state === 'mixed' ? 'Mixed' : '314', state)),
    select(ui, 'select-field', 'Layer', 'Normal'),
    select(ui, 'select-hover', 'Layer', 'Normal', true),
    swatch(ui, 'fill-swatch', 0, 0),
    paint(ui),
    ui.frame('align-tools', 'Alignment', 0, 0, 270, control,
      ['LEFT','CENTER_X','RIGHT','TOP','CENTER_Y','BOTTOM'].map((key,i) =>
        ui.icon('align-'+i, 'ALIGN_'+key, 14+5/6+i*134/3, 8.5, 17)), field),
    ...['default','hover','pressed','focus'].map(state =>
      button(ui, 'button-'+state, 'Create component', 270, state, control, 107.61)),
    ui.instance('button-disabled', 'button-disabled', 0, 0, {}, {
      width:270, overrides:{ 'button-disabled-label':{ width:270 } },
    }),
    button(ui, 'action-wide', 'Export selection as PNG…', 270, 'contrast', control, 150.92),
    button(ui, 'action-small', 'Compare sizes', 270, 'default', 24, 86.06),
  ]
}
