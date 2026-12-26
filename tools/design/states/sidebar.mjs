export function states({ frame, rect, instance }) {
  const examples = []

  const tabs = {}
  for (const [name, width] of [['components', 87.42], ['slides', 45.63]]) {
    const id = 'panel-tab-' + name
    examples.push(instance(id, id, 0, 0, {}, { width, overrides: { [id + '-label']: { width: width - 8 } } }))
  }
  for (const [name, x, width] of [
    ['layers', 13, 43.55], ['components', 56.55, 74.31], ['slides', 130.86, 39.34],
  ]) {
    const tab = 'tab-' + name + '-compact'
    const id = 'panel-' + tab
    const label = { width: width - 8 }
    examples.push(instance(id, id, 0, 0, {}, { width, overrides: { [id + '-label']: label } }))
    tabs[tab] = { x, width }
    tabs[tab + '/' + id + '-label'] = label
  }

  // The header crops include the enclosing panel's top and side borders.
  for (const [id, width] of [['layers-header', 256], ['layers-header-compact', 224]]) {
    examples.push(frame(id, 'Layers navigation', 0, 0, width, 'ink/metrics/panel_header', [
      rect('panel', 'Panel', 0, 0, width, 532, 'bg_base', 'xl', { stroke: 'border_base' }),
      instance('header', id, 0, 0, {}, { overrides: width === 224 ? tabs : {} }),
    ], { fill: 'ink/canvas', clip: true }))
  }
  examples.push(frame('pages-header', 'Pages', 0, 0, 256, 40, [
    instance('heading', 'pages-header', 0, 0),
  ], { stroke: 'border_base', appearance: { stroke: { sides: [0, 1, 0, 1] } } }))

  for (const [id, width] of [
    ['page-row', 225], ['page-row-hover', 225], ['page-row-focus', 225],
    ['layer-text-hidden', 144], ['layer-text-locked', 122], ['layer-text-hover', 122],
    ['search-layers-compact', 148],
  ]) {
    const label = id === 'layer-text-hover' ? { text: 'Parallel Lines', width } : { width }
    examples.push(instance(id, id, 0, 0, {}, { overrides: { [id + '-label']: label } }))
  }
  examples.push(instance('layer-text-focus', 'layer-text-focus', 0, 0))

  // At the capture time the caret is between blinks in the empty field.
  for (const id of ['search-layers-focused', 'search-layers-results']) {
    const overrides = { [id]: { appearance: { stroke: { align: 'outside' } } } }
    const children = [instance('field', id, 0, 0, {}, { overrides })]
    if (id === 'search-layers-focused') {
      overrides[id + '-caret'] = { visible: false }
    } else {
      overrides[id + '-label'] = { width: 71.16 }
      overrides[id + '-count'] = { x: 111.16, y: 9.5, width: 30.84, height: 15 }
      children.push(rect('caret', 'Caret', 65.75, 9, 1.5, 16, 'text_base'))
    }
    examples.push(frame(id, 'Find a layer', 0, 0, 222, 'ink/metrics/control', children))
  }
  return examples
}
