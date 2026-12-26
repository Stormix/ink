import { readFileSync } from 'node:fs'

const icons = new Map()
const marks = new Map()
for (const [file, prefix] of [
  ['icons.rs', ''], ['settings/glyphs.rs', 'SETTINGS_'], ['appearance/glyphs.rs', 'PAINT_'],
  ['design.rs','DESIGN_'], ['shapes/glyphs.rs','SHAPE_'], ['canvas_tools.rs','CANVAS_'], ['prototype.rs','PROTOTYPE_'],
  ['scripts.rs','SCRIPTS_'],
]) {
  const source = new URL('../../../crates/ink-desktop/src/' + file, import.meta.url)
  const rust = readFileSync(source, 'utf8')
  for (const [, key, path] of rust.matchAll(/^    (\w+) "(M[^"]+)"/gm))
    icons.set(prefix + key, path)
  for (const [, key, path] of rust.matchAll(/pub static (MARK_(?:BODY|TIP)_SMALL): Icon = Icon \{[^}]*? d="([^"]+)"/g))
    marks.set(key, path)
}

export function kit(variables) {
  const styles = {}, families = {}, components = {}, masters = new Map()
  function value(name, mode = 'light') {
    if (!variables[name]) throw Error(`Missing desktop variable ${name}`)
    const entry = variables[name].values.findLast(v => !v.theme?.mode || v.theme.mode === mode)
    return entry.value.alias ? value(entry.value.alias, mode) : entry.value
  }

  const color = key => key.includes('/') ? key : 'editor/color/' + key
  const type = key => key.includes('/') ? key : 'editor/type/' + key
  function typeStyle(key) {
    const prefix = type(key)
    if (!styles[prefix]) {
      const bindings = {}, text = {}
      for (const [field, role] of Object.entries({
        font_family: 'family', font_weight: 'weight', font_size: 'size',
        'typography.line_height': 'line_height', 'typography.letter_spacing': 'tracking',
      })) {
        const token = prefix + '/' + role
        bindings[field] = token
        text[field.replace('typography.', '')] = value(token)
      }
      styles[prefix] = { kind: 'text', text, bindings }
    }
    return prefix
  }

  function elevation(context) {
    const prefix = context.includes('/') ? context : context + '/elevation/floating'
    if (!styles[prefix]) {
      const effects = [], bindings = {}
      for (let i = 0; variables[prefix + '/' + i + '/color']; i++) {
        const kind = { type: 'drop_shadow' }
        for (const field of ['x', 'y', 'blur', 'spread', 'color']) {
          const token = prefix + '/' + i + '/' + field
          bindings[i + '.' + field] = token
          kind[field] = value(token)
        }
        effects.push({ kind })
      }
      if (!effects.length) throw Error(`Missing desktop elevation ${context}`)
      styles[prefix] = { kind: 'effects', effects, bindings }
    }
    return prefix
  }

  function frame(id, name, x, y, width, height, children = [], paint = {}) {
    const { fill, stroke, weight = 1, radius, shadow, mode, ...other } = paint
    const node = { id, name, kind: 'frame', x, y, width, height, children, ...other }
    const design = node.design ??= {}
    const bind = design.bindings ??= {}
    if (fill) {
      bind.fill = color(fill)
      node.fill = value(bind.fill)
    }
    if (stroke) {
      bind['stroke.color'] = color(stroke)
      if (typeof weight === 'string') bind['stroke.width'] = weight
      node.stroke = { color: value(bind['stroke.color']), width: typeof weight === 'string' ? value(weight) : weight }
    }
    for (const prop of ['width', 'height']) {
      if (typeof node[prop] === 'string') {
        bind[prop] = node[prop]
        node[prop] = value(bind[prop])
      }
    }
    if (typeof radius === 'string') {
      bind.radius = radius.includes('/') ? radius : 'editor/radius/' + radius
      node.radius = value(bind.radius)
    } else if (radius) node.radius = radius
    if (mode) design.theme = { mode }
    if (shadow) design.styles = { effects: elevation(shadow) }
    return node
  }

  function rect(id, name, x, y, w, h, fill, radius, paint) {
    return frame(id, name, x, y, w, h, [], { kind: 'rectangle', fill, radius, ...paint })
  }
  function text(id, label, x, y, width, height, font = 'ui', fill = 'text_base', align = 'left', name = 'Label') {
    const style = typeStyle(font)
    const { font_size, font_family, font_weight, line_height, letter_spacing } = styles[style].text
    return frame(id, name, x, y, width, height, [], {
      kind: 'text', text: label, font_size, font_family, font_weight, fill,
      typography: { align, vertical_align: 'middle', line_height, letter_spacing },
      design: { styles: { text: style } },
    })
  }
  function icon(id, key, x, y, size = 16, fill = 'icon_muted') {
    if (marks.has(key)) return frame(id, key, x, y, size, size, [], {
      kind:'path', fill, path:marks.get(key), view_box:{ x:0, y:0, width:100, height:100 },
    })
    if (key === 'MORE') {
      const r = 1.8 * size / 24
      const dots = [4.5, 12, 19.5].map((cx, i) =>
        rect(id + '-' + i, 'Dot', cx * size / 24 - r, size / 2 - r, r*2, r*2, fill, r))
      return frame(id, 'More', x, y, size, size, dots)
    }
    if (!icons.has(key)) throw Error(`Unknown Ink glyph ${key}`)
    return frame(id, key.replaceAll('_', ' ').toLowerCase(), x, y, size, size, [], {
      kind: 'path', path: icons.get(key), view_box: { x: 0, y: 0, width: 24, height: 24 },
      stroke: fill, weight: 1.6 * size / 24, appearance: { stroke: { cap: 'round', join: 'round' } },
    })
  }

  function master(node, builder, capture, family, state, properties = {}) {
    const { id } = node
    const [path, fn] = builder.split('::')
    if (masters.has(id)) throw Error(`Duplicate master ${id}`)
    masters.set(id, node)
    node.component = true
    node.design.properties = Object.fromEntries(Object.entries(properties).map(([name, target]) =>
      [name, { kind: 'text', target }]))
    components[id] = {
      name: node.name, path: 'crates/ink-desktop/src/' + path + '.rs', builder: fn,
      capture, state, properties,
    }
    if (family) {
      const group = families[family] ??= { name: family, properties: [], variants: {} }
      group.variants[id] = state
      for (const [name, choice] of Object.entries(state)) {
        let prop = group.properties.find(p => p.name === name)
        if (!prop) group.properties.push(prop = { name, values: [] })
        if (!prop.values.includes(choice)) prop.values.push(choice)
      }
    }
    return node
  }
  function instance(id, master, x, y, props = {}, patch = {}) {
    const ref = masters.get(master)
    if (!ref) throw Error(`Missing master ${master}`)
    const overrides = {}
    for (const [name, text] of Object.entries(props)) {
      const target = ref.design.properties[name]?.target
      if (!target) throw Error(`Missing ${master}.${name}`)
      overrides[target] = { text }
    }
    return { id, kind: 'instance', master, name: props.Label || ref.name,
      x, y, width: ref.width, height: ref.height, overrides, ...patch }
  }
  function board(id, title, caption, x, y, width, height, children, mode) {
    return frame(id, title, x, y, width, height, [
      text(id + '-title', title, 32, 24, width-64, 30, 'ink/type/panel_title'),
      text(id + '-caption', caption, 32, 57, width-64, 20, 'ui', 'text_muted'),
      rect(id + '-rule', 'Divider', 32, 96, width-64, 1, 'border_base'),
      ...children,
    ], { fill: 'bg_base', stroke: 'border_base', radius: 'xl', mode })
  }
  return { frame, rect, text, icon, instance, master, board, value, styles, families, components, masters,
    glyphs: [...icons.keys()].filter(k=>!/^(DESIGN|SHAPE|CANVAS|PROTOTYPE|SCRIPTS)_/.test(k)).concat('MORE'), variables }
}
