import { button } from './fields.mjs'

function menuArrow(ui, id, x, y, size) {
  return ui.frame(id, 'Menu arrow', x, y, size, size, [], {
    kind:'path', path:'M5 6.5L8 9.5L11 6.5', view_box:{ x:0, y:0, width:16, height:16 },
    stroke:'menu/color/icon_muted', weight:size/16, appearance:{ stroke:{ cap:'round', join:'round' } },
  })
}

function activity(ui) {
  const { frame, text, state } = ui
  const people = [['Vale', 'Mira Vale'], ['Noa', 'Parallel Lines']]
  const rows = people.map(([name, layer], i) => {
    const id = 'agent-'+i
    return frame(id, name, 0, 6+i*38, 490, 38, [
      { ...state(id+'-avatar', 'avatar-'+i, 12, 10.5), width:17, height:17, radius:8.5 },
      text(id+'-name', name, 38, 3.5, 174.55, 16, 'ui_medium'),
      text(id+'-selection', 'On '+layer, 38, 19.5, 174.55, 15, 'small', 'text_muted'),
      frame(id+'-access', 'Access', 221.55, 5, 186, 28, [
        text(id+'-value', 'Default · Can edit', 8, 5, 144, 18, 'menu/type/ui_compact', 'menu/color/text_base'),
        menuArrow(ui, id+'-arrow', 162, 6, 16),
      ], { fill:'menu/color/bg_base', radius:'menu/radius/md', shadow:'menu/elevation/input' }),
      text(id+'-follow', 'Follow', 428.55, 11, 49.45, 16, 'ui_medium'),
    ])
  })
  return frame('connected-agents', 'Connected agents', 0, 0, 490, 88, [
    frame('activity-surface', 'Activity menu', 0, -49, 490, 137, [], {
      fill:'layer_01', radius:'md', stroke:'std_border', appearance:{ stroke:{ base:{ opacity:0.5 } } },
    }),
    ...rows,
  ], { clip:true })
}

export function pointer(ui, id, label, slot, width) {
  const { frame, icon, text } = ui
  const color = 'ink/presence/'+slot
  const body = icon(id+'-body', 'MARK_BODY_SMALL', 0, 0, 24, 'ink/paper')
  const tip = icon(id+'-tip', 'MARK_TIP_SMALL', 0, 0, 24, color)
  const edge = frame(id+'-edge', 'Cursor outline', 0, 0, 24, 24, [], {
    kind:'path', path:tip.path+body.path, view_box:body.view_box,
    fill:'ink/presence_edge', stroke:'ink/presence_edge', weight:1.92,
    appearance:{ stroke:{ join:'round' } },
  })
  return frame(id, 'Agent cursor / '+label, 0, 0, 18+width, 36, [
    edge, body, tip,
    frame(id+'-tag', 'Agent name', 18, 19, width, 17, [
      text(id+'-name', label, 0, 1, width, 15, 'small_medium', 'ink/on_presence', 'center'),
    ], { fill:color, radius:'xs' }),
  ])
}

function composer(ui) {
  const { frame, text, icon, rect } = ui
  return frame('composer', 'Chat / Draft', 0, 0, 398, 113.5, [
    rect('draft-bg', 'Draft', 0, 0, 398, 113, 'layer_02', 'xl', { stroke:'border_strong' }),
    icon('access-icon', 'SHIELD', 293.38, 14, 12, 'menu/color/icon_muted'),
    text('access', 'Ask to edit', 308.38, 12, 60, 16, 'menu/type/small_medium', 'menu/color/text_base'),
    menuArrow(ui, 'access-arrow', 369, 13, 14),
    text('draft', 'Give the title more room above the player.', 16, 44, 366, 17.5, 'ui'),
    rect('caret', 'Caret', 252, 45.8, 2, 14.4, 'text_base'),
    text('mention', '@', 14, 81.5, 16, 16, 'ui_medium'),
    icon('plan-icon', 'PLAN', 42, 82, 15, 'text_base'),
    text('plan', 'Plan', 62, 82, 28, 15, 'small_medium'),
    text('model', 'Claude Code default', 99.03, 82, 112, 15, 'small_medium'),
    icon('model-arrow', 'CHEVRON_DOWN', 211.58, 83.5, 12),
    icon('voice', 'MICROPHONE', 335, 81.5, 16, 'text_base'),
    frame('send', 'Send', 360, 74, 30, 30, [
      icon('send-icon', 'UP', 6.5, 6.5, 17, 'submit_fg'),
    ], { fill:'bg_accent', radius:15 }),
  ])
}

function answer(ui) {
  const { frame, text, icon, rect, state, value } = ui
  const resolve = button(ui, 'resolve', 'Resolve', 177.77, 'contrast', 34)
  const resolveLabel = resolve.children.at(-1)
  Object.assign(resolveLabel, { x:76.47, width:58 })
  resolveLabel.typography.align = 'left'
  resolve.children.push(frame('resolve-icon', 'Check', 55.47, 9.5, 15, 15, [], {
    kind:'path', path:'M4 12L9 17L20 6', view_box:{ x:0, y:0, width:24, height:24 },
    stroke:'icon_contrast', weight:1.125, appearance:{ stroke:{ cap:'round', join:'round' } },
  }))
  return frame('review-answer', 'Review / Response', 0, 0, 304, 228, [
    rect('left-border', 'Panel edge', 0, 0, 1, 228, 'border_base'),
    rect('right-border', 'Panel edge', 303, 0, 1, 228, 'border_base'),
    rect('status-dot', 'Ready', 17, 4, 7, 7, 'ink/live', 3.5),
    text('status', 'Ready to review', 31, 0, 201.81, 15, 'small_medium', 'ink/live'),
    text('age', 'Just now', 239.81, 0, 52, 15, 'small', 'text_muted'),
    frame('request', 'Request', 17, 29, 270, 21, [], {
      kind:'text', text:'Move the title down 8 px.', font_family:value('editor/type/ui/family'),
      font_size:15, font_weight:560, fill:'text_base', typography:{ line_height:1.4 },
      design:{ bindings:{ font_family:'editor/type/ui/family' } },
    }),
    state('portrait', 'avatar-0', 17, 66),
    text('author', 'Vale', 45, 69, 30, 16, 'ui_medium'),
    text('context', 'on Track', 76.19, 69, 182.81, 16, 'ui', 'text_muted'),
    icon('arrow', 'CHEVRON_RIGHT', 269, 70, 14),
    text('reply', 'Moved the title down 8 px.', 17, 104, 270, 16, 'ui', 'text_muted'),
    icon('eye', 'EYE', 17, 138.5, 15, 'text_accent'),
    text('locate', 'Show on canvas', 38, 138, 106, 16, 'ui_medium', 'text_accent'),
    frame('replies', 'Replies', 17, 172, 86.23, 34, [
      icon('replies-icon', 'MESSAGE', 12, 10, 14, 'icon_base'),
      text('replies-label', 'Replies', 32, 9, 50, 16, 'ui_medium'),
    ], { fill:'bg_button_neutral', radius:'md', shadow:'editor/elevation/button_neutral' }),
    { ...resolve, x:109.23, y:172 },
  ], { fill:'bg_base' })
}

export function states(ui, mode) {
  const cursor = ui.frame('agent-pointer', 'Agent cursor', 0, 0, 49.48, 36, [
    { ...ui.rect('cover', 'Player cover', 0, 0, 50, 36), fill:'#FF592E' },
    pointer(ui, 'noa', 'Noa', 1, 31.48),
  ])
  return [activity(ui), cursor, composer(ui), answer(ui)]
}
