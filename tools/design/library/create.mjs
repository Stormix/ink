import { spawnSync } from 'node:child_process'
import { deepStrictEqual } from 'node:assert'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { kit } from './kit.mjs'
import { layers } from './layers.mjs'
import { foundations } from './foundations.mjs'
import { controls } from './controls.mjs'
import { workflows } from './workflows.mjs'

const [tokens, output, cli = 'target/debug/ink-cli'] = process.argv.slice(2)
if (!tokens || !output) throw Error('Usage: node tools/design/library/create.mjs variables.json new-folder/Ink-UI.ink [ink-cli]')
const catalog = join(dirname(output), 'components.json')
if (existsSync(output) || existsSync(catalog)) throw Error('Create a fresh library in an empty folder. Use design sync to update an existing library.')
const variables = JSON.parse(readFileSync(tokens, 'utf8'))
const ui = kit(variables)
const pages = [
  ['page-1', 'Foundations', foundations(ui)],
  ['controls', 'Controls', [...layers(ui), ...controls(ui)]],
  ['workflows', 'Workflows', workflows(ui)],
]
const change = to => ({ actions: [{ type: 'change', to }] })
for (const component of ['switch', 'checkbox']) {
  for (const [from, to] of [['on','off'], ['off','on']]) {
    ui.masters.get(component+'-'+from).design.interactions = { click: change(component+'-'+to) }
  }
}
ui.masters.get('button-default').design.interactions = {
  hover: change('button-hover'), press: change('button-pressed'),
}
pages[2][2].find(board => board.id === 'preferences-examples').design.prototype = {
  start: { name: 'Control states' },
}

const lines = []
function run(page_id, label, source) {
  const request = { request_id: 'library-' + lines.length, label, page_id, source, whole_document: true }
  lines.push('.call run_script ' + JSON.stringify(request))
}
const command = body => 'Command(' + JSON.stringify(body) + ');'
const setDesign = design => command({ op: 'set_document', patch: { design } })
run('page-1', 'Set up the library', pages.map(([id, name]) =>
  command({ op: id === 'page-1' ? 'rename_page' : 'create_page', id, name })).join('') +
  setDesign({ themes: { mode: ['light','dark','classic'] }, theme: { mode: 'dark' } }))
// The Ink script worker accepts programs up to 256 KiB. Keep alias targets in earlier batches.
const ordered = new Map()
function addToken(name, stack = new Set()) {
  if (ordered.has(name)) return
  if (!variables[name] || stack.has(name)) throw Error('Invalid alias at ' + name)
  stack.add(name)
  for (const { value } of variables[name].values) if (value.alias) addToken(value.alias, stack)
  stack.delete(name)
  ordered.set(name, variables[name])
}
for (const name of Object.keys(variables)) addToken(name)
let batch = {}, bytes = 0
for (const [name, variable] of ordered) {
  const size = Buffer.byteLength(JSON.stringify({ [name]: variable }))
  if (bytes + size > 200_000) {
    run('page-1', 'Import desktop tokens', setDesign({ variables: batch }))
    batch = {}
    bytes = 0
  }
  batch[name] = variable
  bytes += size
}
run('page-1', 'Import desktop tokens', setDesign({ variables: batch }))
run('page-1', 'Bind type and elevation', setDesign({ styles: ui.styles }))
for (const [id, , artboards] of pages) {
  for (const board of artboards) run(id, board.name, 'Insert(ink.page,' + JSON.stringify(board) + ');')
}
run('page-1', 'Connect variants', setDesign({ families: ui.families }))
const revision = lines.length
for (const [page_id] of pages) {
  const source = 'const issues = Check(); if (issues.length) throw Error(JSON.stringify(issues.slice(0, 5)))'
  lines.push('.call run_script ' + JSON.stringify({ page_id, request_id:'check-'+page_id, label:'Check layout', source, dry_run:true }))
}
lines.push('.save')
const result = spawnSync(resolve(cli), [output], {
  input: lines.join('\n') + '\n', encoding: 'utf8', windowsHide: true, timeout: 120_000, maxBuffer: 32 << 20,
})
if (result.error) throw result.error
if (result.status !== 0) throw Error(result.stderr || result.stdout.slice(-600))
const document = JSON.parse(readFileSync(output, 'utf8'))
if (document.revision !== revision) throw Error('The library did not commit every operation')
deepStrictEqual(document.design.variables, variables)
function index(id, board, page) {
  const node = document.nodes[id]
  if (node.component) Object.assign(ui.components[id], { page, board })
  for (const child of node.children) index(child, board, page)
}
for (const root of document.roots) index(root, root, document.nodes[root].page_id)
writeFileSync(catalog, JSON.stringify({ components: ui.components }, null, 2) + '\n', { flag: 'wx' })
console.log(`${output} · revision ${document.revision} · ${ui.masters.size} masters · ${ordered.size} variables`)
