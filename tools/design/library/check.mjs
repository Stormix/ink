import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../../../', import.meta.url))
const file = resolve(process.argv[2] ?? join(root, 'design/Ink UI.ink'))
const { id: libraryId, nodes, design, roots, pages, revision } = JSON.parse(readFileSync(file, 'utf8'))
const { components } = JSON.parse(readFileSync(join(dirname(file), 'components.json'), 'utf8'))
const sources = new Map()
const locations = new Map()
const variants = new Map()

function visit(id, board, layers = nodes) {
  const node = layers[id]
  assert(node, 'Missing layer ' + id)
  assert(!locations.has(id), 'Layer appears twice ' + id)
  locations.set(id, board)
  for (const child of node.children) visit(child, board, layers)
}
for (const id of roots) visit(id, id)
for (const family of Object.values(design.families)) {
  for (const [id, state] of Object.entries(family.variants)) {
    assert(nodes[id]?.component, family.name + ' refers to missing master ' + id)
    assert(!variants.has(id), 'Several families claim ' + id)
    variants.set(id, state)
  }
}
function checkBindings(id, bindings) {
  for (const [field, variable] of Object.entries(bindings))
    assert(design.variables[variable], `${id}.${field} refers to missing variable ${variable}`)
}
for (const [name, style] of Object.entries(design.styles)) checkBindings(name, style.bindings)
for (const [id, node] of Object.entries(nodes)) {
  if (node.component) assert(components[id], 'Unmapped master ' + id)
  if (node.master) assert(nodes[node.master]?.component, 'Missing master for ' + id)
  checkBindings(id, node.design.bindings)
  for (const name of Object.values(node.design.styles ?? {}))
    assert(design.styles[name], `${id} refers to missing style ${name}`)
}
for (const [id, entry] of Object.entries(components)) {
  const node = nodes[id]
  assert(node?.component, 'Missing mapped master ' + id)
  assert.equal(entry.name, node.name, 'Stale name for ' + id)
  assert.equal(entry.board, locations.get(id), 'Stale board for ' + id)
  assert.equal(entry.page, nodes[entry.board].page_id, 'Stale page for ' + id)
  assert(pages.some(page => page.id === entry.page), 'Missing page for ' + id)
  if (variants.has(id)) assert.deepEqual(entry.state, variants.get(id), 'Stale variant for ' + id)
  const properties = Object.entries(node.design.properties ?? {}).map(([name, prop]) => [name, prop.target])
  assert.deepEqual(entry.properties, Object.fromEntries(properties), 'Stale properties for ' + id)
  assert.match(entry.path, /^crates\/ink-desktop\/src\/(?:[\w-]+\/)*[\w-]+\.rs$/)
  assert.match(entry.builder, /^\w+$/)
  if (!sources.has(entry.path)) sources.set(entry.path, readFileSync(join(root, entry.path), 'utf8'))
  const builder = new RegExp('\\bfn\\s+' + entry.builder + '\\s*[<(]')
  assert(builder.test(sources.get(entry.path)), `${id} refers to missing ${entry.path}::${entry.builder}`)
}
const count = Object.keys(components).length
assert(count > 0, 'The library has no mapped masters')
if (!process.argv[2]) {
  const states = JSON.parse(readFileSync(join(dirname(file), 'Native states.ink'), 'utf8'))
  const reviewed = JSON.parse(readFileSync(join(dirname(file), 'catalog-review.json'), 'utf8'))
  const library = states.design.libraries.ui
  locations.clear()
  for (const root of states.roots) visit(root, root, states.nodes)
  assert.equal(library.document, libraryId, 'Unexpected library in Native states.ink')
  assert.equal(library.revision, revision, 'Refresh the Ink UI link in Native states.ink')
  assert.equal(reviewed.document, states.id, 'Review belongs to another document')
  assert.deepEqual(Object.keys(reviewed.components).sort(), Object.keys(components).sort())
  for (const [id, record] of Object.entries(reviewed.components)) {
    assert(record.rect.length === 4 && record.rect.every(Number.isFinite), 'Invalid native rectangle for ' + id)
    for (const [mode, page] of [['dark','page-1'], ['light','light']]) {
      const frame = states.nodes[mode + '-' + id]
      assert(frame?.kind === 'frame' && states.nodes[locations.get(frame.id)]?.page_id === page && frame.design.theme.mode === mode,
        'Missing or misplaced reference for ' + mode + '-' + id)
      if (id === 'button-disabled') {
        const button = states.nodes[frame.children.at(-1)]
        assert.equal(button.kind, 'instance')
        assert.equal(button.master, 'ui.' + id)
        assert.equal(states.nodes[button.master].opacity, nodes[id].opacity, 'Stale disabled button opacity')
        assert.equal(button.opacity, 1, 'Use the disabled opacity from Ink UI')
        assert(!Object.values(button.overrides).some(override => 'opacity' in override), 'Overridden disabled opacity')
      }
      assert.match(record[mode], /^[a-f0-9]{64}$/, 'Missing raster review for ' + mode + '-' + id)
    }
  }
  console.log(`Native states revision ${states.revision} · ${count * 2} mapped frames`)
}
console.log(`Ink UI revision ${revision} · ${count} mapped masters · ${Object.keys(design.families).length} families · ${Object.keys(design.variables).length} variables`)
