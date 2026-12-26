// Author the review boards once in a new file. Captures never rewrite these frames.
import { spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, globSync, mkdirSync, readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { kit } from '../library/kit.mjs'

const [slice, folder, bin] = process.argv.slice(2)
if (!slice || !folder) throw Error('Usage: node tools/design/states/build.mjs all FRESH_DIRECTORY [build-directory]')
const root = fileURLToPath(new URL('../../../', import.meta.url))
const output = resolve(folder)
const build = resolve(bin || JSON.parse(readFileSync(join(root, '.ink-local/dev/current.json'))).Log.slice(0,-4))
const file = join(output, 'Native states.ink')
const library = join(output, 'Ink UI.ink')
const groups = ['fields','choices','overlays','sidebar','workspace','inspector','resources','prefs','people','canvas']
if (slice!=='all' && !groups.includes(slice)) throw Error('Unknown group '+slice)
if (existsSync(file) || existsSync(library)) throw Error('Choose a fresh output directory')
mkdirSync(output, {recursive:true})
copyFileSync(join(root, 'design/Ink UI.ink'), library)
const source = JSON.parse(readFileSync(library))
const {components} = JSON.parse(readFileSync(join(root,'design/components.json')))
const cli = join(build, 'ink-cli.exe')

function run(exe,args,input,cwd = output) {
  const result = spawnSync(exe,args,{cwd, input:input ?? '', encoding:'utf8', windowsHide:true, timeout:120_000,
    maxBuffer:64<<20, env:{...process.env, INK_DATA_DIR:join(output,'data'), RUNE_DIRS_ROOT:join(output,'rune')}})
  if (result.error) throw Error(result.error.message+' '+result.stderr?.slice(-1000)+' '+result.stdout?.slice(-500))
  if (result.status !== 0) throw Error((result.stderr + '\n' + result.stdout.slice(-600)).slice(0,2000))
  return result.stdout
}
run(join(build,'ink.exe'),['--design-sync','link',output,file])
const ui = kit(source.design.variables)
for (const id of Object.keys(components)) ui.masters.set(id,source.nodes[id])
const lines = []
function edit(page_id,label,source) {
  const req = {request_id:'board-'+lines.length,page_id,label,source,whole_document:true}
  lines.push('.call run_script '+JSON.stringify(req))
}
const localStyles = {}
function link(node,prefix) {
  const n = {...node, id:prefix+'-'+node.id}
  if (n.master) {
    n.master='ui.'+n.master
    if (n.overrides) n.overrides=Object.fromEntries(Object.entries(n.overrides).map(([key,v])=>
      [key.split('/').map(k=>'ui.'+k).join('/'),v]))
  }
  if (n.design?.styles) for (const [k,v] of Object.entries(n.design.styles)) {
    if (source.design.styles[v]) n.design.styles[k]='ui/'+v
    else localStyles[v]=ui.styles[v]
  }
  if (n.design?.bindings) for(const [k,v] of Object.entries(n.design.bindings)) n.design.bindings[k]='ui/'+v
  if (n.children) n.children=n.children.map(c=>link(c,prefix))
  return n
}
const pages = {dark:'page-1',light:'light'}
const ids={}
function backdrop(id, w, h) {
  const role = {
    'mini-more':'ink/row', 'mini-eye':'hover', 'mini-unlock':'hover',
    'switch-off':'layer_01', 'switch-on':'layer_01', 'segments-theme':'layer_01', 'segments-motion':'layer_01',
    'action-confirm':'layer_01', 'action-dismiss':'layer_01', 'mini-close':'ink/field', 'fill-swatch':'ink/field',
  }[id]
  if (role) return [ui.rect('under','Backdrop',0,0,w,h,role)]
  // The clipped Player artwork beneath floating surfaces is independent of the UI theme.
  const paper = (width,height) => ({...ui.rect('paper','Player',0,0,width,height), fill:'#F8F6F1'})
  const scrim = () => ui.rect('veil','Dialog scrim',0,0,w,h,'scrim')
  switch (id) {
    case 'confirm-save': return [paper(359,h),scrim()]
    case 'preferences': return [scrim()]
    case 'colour-picker': return [paper(83,h),{...ui.rect('album','Cover',0,0,57,73),fill:'#FF592E'}]
    case 'notice': return [paper(w,37)]
    case 'tooltip': return [ui.rect('dock','Toolbar',0,21,w,3,'layer_01')]
    case 'layer-text-focus': return [ui.rect('under','Keyboard highlight',0,0,w,h,'hover','sm')]
    default: return []
  }
}

function reviewFrame(id, mode, art, x, y) {
  const key = mode+'-'+id
  const pad = {'button-focus':4, 'number-focused':1, 'search-layers-focused':1, 'search-layers-results':1}[id] ?? 0
  const w=Math.ceil(art.width)+2*pad, h=Math.ceil(art.height)+2*pad
  const canvas = ['layers-panel','toolbar','zoom-bar','tooltip','confirm-save','preferences','colour-picker',
    'notice','connected-agents'].includes(id)
  const fill = canvas ? 'ink/canvas' : 'Tool' in components[id].state ? 'layer_01' : 'bg_base'
  const contents = backdrop(id,w,h)
  if (id==='button-focus') {
    const index = art.children.findIndex(c=>c.id===id+'-ring')
    if (index<0) throw Error('Missing button focus ring')
    contents.push({...art.children.splice(index,1)[0],x:0,y:0})
  }
  contents.push({...art,x:pad,y:pad})
  const frame = link(ui.frame(key,components[id].name,x,y,w,h,contents,{mode,clip:true,fill}),key)
  frame.id=key
  return frame
}
for (const mode of ['dark','light']) {
  const nodes = new Map(), selected = new Set()
  ui.state=(id,master,x,y)=>{
    if (!nodes.has(master)) return ui.instance(id,master,x,y)
    function clone(node,root=false) {
      return {...node,id:root?id:id+'-'+node.id,...(node.children?{children:node.children.map(c=>clone(c))}:{})}
    }
    return {...clone(structuredClone(nodes.get(master)),true),x,y}
  }
  const uses = slice==='all'?groups : slice==='canvas'?['fields','choices','people',slice]:
    ['inspector','prefs','people'].includes(slice)?['fields','choices',slice]:[slice]
  for (const group of uses) {
    const url = new URL('./'+group+'.mjs',import.meta.url)
    if (!existsSync(url) && group!==slice && slice!=='all') continue
    const {states} = await import(url)
    for (const n of states(ui,mode)) {
      if (!components[n.id] || nodes.has(n.id)) throw Error('Unknown or duplicate example '+n.id)
      nodes.set(n.id,n)
      if (group===slice || slice==='all') selected.add(n.id)
    }
  }
  ids[mode] = slice==='all'?Object.keys(components):[...selected]
  const boards = Map.groupBy(ids[mode], id=>id==='layers-panel'?'inspector':components[id].board)
  const ends = [0,0]
  for(const [board,names] of boards) {
    if (board==='preferences-examples') names.sort((a,b)=>Number(a==='agent-pointer')-Number(b==='agent-pointer'))
    const column = ends[0] <= ends[1] ? 0 : 1
    const children = []
    let x=32, y=121, height=0
    for(const id of names) {
      const art=structuredClone(nodes.get(id) ?? ui.instance('example',id,0,0))
      const example=reviewFrame(id,mode,art,0,0)
      const width=Math.max(266,example.width)
      if (x + width > 1376) {x=32;y+=height+72;height=0}
      const label = components[id].name.replace('SETTINGS_', '').replaceAll('_',' ')
      children.push(link(ui.text(id,label,x,y,width,18,'ui_medium','text_muted'),mode+'-caption'))
      children.push({...example,x,y:y+28})
      x+=width+40
      height=Math.max(height,example.height)
    }
    const title = board==='inspector'?'Layers and Inspector':source.nodes[board].name
    const caption = (mode==='dark'?'Blume Soft':'Ink Light')+'   /   '+names.length+' native states at 1×'
    const panel = link(ui.board('board',title,caption,column*1488,ends[column],1408,y+height+60,[],mode),mode+'-'+board)
    panel.children.push(...children)
    edit(pages[mode],title,'Insert(ink.page,'+JSON.stringify(panel)+')')
    ends[column]+=panel.height+80
  }
}
for(const style of Object.values(localStyles)) for(const [k,v] of Object.entries(style.bindings)) style.bindings[k]='ui/'+v
const setup=['dark','light'].map(id=>'Command('+JSON.stringify({op:id==='dark'?'rename_page':'create_page',id:pages[id],name:id==='dark'?'Blume Soft':'Ink Light'})+');').join('')
const start={request_id:'setup',page_id:'page-1',label:'Prepare the review boards',whole_document:true,
  source:setup+'Command({op:"reorder_page",id:"light",index:1});Command('+JSON.stringify({op:'set_document',patch:{design:{styles:localStyles}}})+');'}
lines.unshift('.call run_script '+JSON.stringify(start))
run(cli,[file],lines.join('\n')+'\n.save\n')
const rev = readFileSync(join(root,'Cargo.toml'),'utf8').match(/^rune = .*?rev = "(\w+)"/m)[1].slice(0,7)
const cargo = process.env.CARGO_HOME || join(homedir(),'.cargo')
const [assets] = globSync('git/checkouts/rune-*/'+rev+'/crates/rune-text-fonts/assets',{cwd:cargo})
if (!assets) throw Error('Build Ink with the pinned Rune revision before creating a board')
const commands = [], fonts = []
for(const [style,weight] of [['Regular',400],['Medium',500],['SemiBold',600]]) {
  const id='Inter-'+style, name=id+'.ttf'
  const data = readFileSync(join(cargo,assets,name)).toString('base64')
  commands.push({op:'put_asset',id,asset:{mime:'font/ttf',data}})
  fonts.push({asset:id,family:'Inter',style,weight,file:name})
}
commands.push({op:'set_document',patch:{fonts}})
const request = {request_id:'board-type',label:'Attach Rune Inter faces',base_revision:JSON.parse(readFileSync(file)).revision,commands}
run(cli,[file],'.call apply '+JSON.stringify(request)+'\n.save\n')
const doc=JSON.parse(readFileSync(file))
if (doc.fonts.length!==3) throw Error('Could not attach the desktop fonts')
for (const [mode, names] of Object.entries(ids)) {
  const dir=join(output,mode)
  mkdirSync(dir)
  for(const id of names) if(!doc.nodes[mode+'-'+id]) throw Error('Missing '+id)
  run(cli,[file,'-p',pages[mode]],names.map(id=>'.export '+id+'.png '+mode+'-'+id).join('\n')+'\n',dir)
  console.log(mode, names.length, dir)
}
