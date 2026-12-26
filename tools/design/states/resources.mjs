import { segments } from './choices.mjs'

// The Player study from ink-owner/src/demo.rs at 1:6. Document paint stays independent of the desktop palette.
function player() {
  const ink = '#191918', paper = '#F8F6F1'
  const layer = (name, kind, x, y, w, h, style) => ({
    id:'slide-'+name.toLowerCase().replaceAll(' ', '-'), name, kind, x:x/6, y:y/6, width:w/6, height:h/6, ...style,
  })
  const label = (name, text, x, y, w, h, size, font_weight = 400, fill = ink) =>
    layer(name, 'text', x, y, w, h, {text, font_size:size/6, font_family:'Arial', font_weight, fill})
  const glyph = (name, x, y, path, fill) => layer(name, 'path', x, y, 24, 24, {
    path, view_box:{x:0, y:0, width:24, height:24}, ...(fill ? {fill} : {stroke:{color:ink, width:2/6}}),
  })
  const grooves = Array.from({length:42}, (_, i) =>
    layer('Groove '+(i+1), 'ellipse', 20, 109, 274, 96, {rotation:-113+3.1*i, stroke:{color:ink, width:2.55/6}}))
  const cover = layer('Cover', 'frame', 26, 63, 314, 314, {fill:'#FF592E', clip:true, children:[
    ...grooves, label('Mark', 'FORMA®', 14, 11, 96, 22, 16, 700),
    label('Edition', 'STEREO  /  07', 229, 285, 82, 16, 10, 500),
  ]})
  const progress = layer('Progress', 'frame', 26, 485, 321, 33, {children:[
    layer('Duration', 'rectangle', 0, 0, 314, 4, {fill:'#D6D4D0', radius:2/6}),
    layer('Elapsed', 'rectangle', 0, 0, 119, 4, {fill:ink, radius:2/6}),
    label('Position', '1:28', 0, 10, 46, 20, 13), label('Length', '3:52', 287, 10, 34, 20, 13),
  ]})
  const controls = layer('Controls', 'frame', 26, 534, 314, 60, {children:[
    layer('Playback', 'ellipse', 128, 1, 58, 58, {fill:ink}),
    glyph('Shuffle', 0, 18, 'M2 5H5C11 5 13 19 19 19H22M18 15L22 19L18 23M2 19H5Q7 19 9 16M15 8Q17 5 19 5H22M18 1L22 5L18 9'),
    glyph('Back', 66, 18, 'M4 3H7V21H4ZM20 3V21L7 12Z', ink),
    glyph('Pause', 145, 18, 'M5 2H10V22H5ZM14 2H19V22H14Z', paper),
    glyph('Next', 224, 18, 'M17 3H20V21H17ZM4 3L17 12L4 21Z', ink),
    glyph('Repeat', 290, 18, 'M2 11Q2 5 8 5H21M17 1L21 5L17 9M22 13Q22 19 16 19H3M7 15L3 19L7 23'),
  ]})
  return layer('Player', 'frame', 0, 0, 366, 624, {fill:paper, radius:1, clip:true, children:[
    label('Heading', 'N O W   P L A Y I N G', 115, 24, 154, 20, 13, 700), cover,
    label('Title', 'Parallel Lines', 26, 398, 285, 40, 31, 700),
    label('Artist', 'Mira Vale', 26, 438, 200, 25, 18, 400, '#565751'), progress, controls,
    glyph('Collapse', 26, 20, 'M3 8L12 17L21 8'), glyph('Options', 316, 21, 'M3 12H5M11 12H13M19 12H21'),
    glyph('Favorite', 315, 407, 'M12 21L3 12C-3 5 6-2 12 6C18-2 27 5 21 12Z'),
  ]})
}

function scripts({ frame, rect, text, icon, value }) {
  function section(id, name, y, labelWidth, presets) {
    const heading = frame(id+'-title', name, 17, 17, labelWidth+2, 18, [], {
      kind:'text', text:name, font_family:value('editor/type/ui/family'), font_size:13, font_weight:600, fill:'text_base',
      design:{bindings:{font_family:'editor/type/ui/family'}},
      typography:{line_height:18/13, vertical_align:'middle'},
    })
    const body = presets ? presets.map((caption,i) => {
      const key = id+'-'+i
      return frame(key, caption, 13+168*i, 47, 160, 91, [
        rect(key+'-paper', 'Preview pending', 4, 4, 152, 64, 'white', 'xs'),
        text(key+'-name', caption, 4, 72, 152, 15, 'small'),
      ], {radius:'sm'})
    }) : [
      icon('reload', 'SCRIPTS_RELOAD', 318, 18),
      text('hint', 'Open a preset and choose Save a copy to start one of your own.', 17, 47, 320, 30, 'small', 'text_muted'),
    ]
    return frame(id, name, 0, y, 354, presets ? 156 : 95, [
      rect(id+'-divider', 'Divider', 0, 0, 354, 1, 'border_base'),
      heading, icon(id+'-fold', 'CHEVRON_DOWN', 21+labelWidth, 20, 12), ...body,
    ])
  }
  return [
    frame('open', 'Open script', 17, 10, 110.47, 'ink/metrics/control', [
      icon('script', 'SCRIPTS_SCRIPT', 12, 10.5, 13, 'text_base'),
      text('open-label', 'Open script', 31, 9, 70, 16, 'ui_medium'),
    ], {fill:'bg_button_neutral', radius:'editor/metrics/button/regular/radius', shadow:'editor/elevation/button_neutral'}),
    section('personal', 'Your scripts', 54, 75.41),
    section('charts', 'Charts', 149, 42.03, ['Bar chart', 'Line chart']),
    section('diagrams', 'Diagrams', 305, 59.75, ['Flow', 'Calendar month']),
    section('patterns', 'Patterns', 461, 52.78, ['Columns', 'Dot grid']),
  ]
}

function history(ui) {
  const { frame, rect, text, icon } = ui
  const filter = {...segments(ui, 'filter', ['All','Agents'], 0, 99.75), x:17, y:169}
  const edit = frame('edit', 'Move Cover', 8, 214, 288, 125, [
    frame('author', 'Local designer', 9, 12, 22, 22, [
      icon('cursor', 'SELECT', 4, 4, 14),
    ], {fill:'ink/field', radius:11}),
    text('who', 'You', 39, 15, 223.38, 16, 'ui_medium', 'ink/on_row'),
    {...text('revision', 'r1', 270.38, 15.5, 12, 15, 'small', 'ink/on_row'), opacity:0.82},
    text('action', 'Move', 9, 42, 270, 16, 'ui_medium', 'ink/on_row'),
    {...text('target', 'Cover', 9, 66, 270, 15, 'small', 'ink/on_row'), opacity:0.82},
    icon('locate', 'EYE', 9, 93.5, 15, 'text_base'),
    text('locate-label', 'On canvas', 30, 93, 64, 16, 'ui_medium'),
    icon('undo', 'UNDO', 228.03, 94, 14, 'text_base'),
    text('undo-label', 'Undo', 248.03, 93, 34, 16, 'ui_medium'),
  ], {fill:'ink/row', radius:'md'})
  return [
    frame('header', 'Inspector navigation', 0, 0, 304, 'ink/metrics/panel_header', [
      text('design', 'Design', 17, 17.5, 48, 17, 'ink/type/tab_label', 'text_muted'),
      rect('hover', 'Hover', 84.17, 10, 61.64, 32, 'hover', 'sm'),
      text('history', 'History', 92.17, 17.5, 48, 17, 'ink/type/tab_active'),
      icon('collapse', 'PANEL_RIGHT', 268, 18),
      rect('rule', 'Divider', 0, 51, 304, 1, 'border_base'),
      rect('active', 'Active tab', 92.17, 50, 45.64, 2, 'bg_accent'),
    ]),
    text('title', 'History', 17, 72.5, 270, 25, 'ink/type/panel_title'),
    frame('search', 'Search history', 17, 118, 270, 'ink/metrics/control', [
      icon('search-icon', 'SETTINGS_SEARCH', 10, 10, 14),
      text('placeholder', 'Search edits, layers or people', 32, 9, 228, 16, 'ui', 'text_faint'),
    ], {fill:'ink/field', radius:'sm'}),
    filter, text('count', '1 edit', 260.02, 175.5, 30, 15, 'small', 'text_muted'), edit,
  ]
}

export function states(ui) {
  const { frame, rect, text } = ui
  function panel(id, name, width, height, children, header = 0) {
    return frame(id, name, 0, 0, width, height, [
      frame('surface', 'Panel', 0, -header, width, height+header, [],
        {radius:'xl', shadow:'editor', stroke:'border_base', fill:'bg_base'}),
      ...children,
    ], {fill:'ink/canvas', clip:true})
  }
  return [
    panel('component-list', 'Components / Empty', 256, 56, [
      text('hint', 'Select a layer and press Ctrl+Alt+K to make a component you can reuse.', 17, 8, 222, 32, 'ui', 'text_muted'),
    ], 102),
    frame('slide-list', 'Slides / Player', 0, 0, 256, 140, [
      rect('left', 'Panel left edge', 0, 0, 1, 140, 'border_base'),
      rect('right', 'Panel right edge', 255, 0, 1, 140, 'border_base'),
      text('index', '1', 27.86, 52.5, 7.14, 15, 'small', 'text_muted', 'center'),
      frame('thumbnail', 'Slide preview', 41, 8, 61, 104, [
        player(), rect('border', 'Preview outline', 0, 0, 61, 104, null, 'xs', {stroke:'border_base'}),
      ], {fill:'white', radius:'xs'}),
      text('caption', 'Player', 41, 116, 100, 16),
    ], {fill:'bg_base'}),
    panel('script-shelf', 'Scripts / Previews loading', 354, 606, scripts(ui), 52),
    frame('variables-table', 'Variables / Empty', 0, 0, 868, 654, [
      rect('scrim', 'Backdrop', 0, 0, 868, 654, 'scrim'),
      rect('dialog', 'Variables and styles', -212, -94, 1080, 748, 'layer_01', 'editor/metrics/dialog/radius'),
      text('name', 'Name', 8, 7.5, 262, 15, 'small_medium', 'text_muted'),
      text('value', 'Value', 285, 7.5, 458, 15, 'small_medium', 'text_muted'),
      text('used', 'Used', 751, 7.5, 74, 15, 'small_medium', 'text_muted'),
      rect('rule', 'Divider', 0, 29, 868, 1, 'border_base'),
      text('hint', 'A variable is a value many layers share. Change it once and all of them follow.',
        8, 46, 852, 15, 'small', 'text_muted'),
    ], {fill:'ink/canvas', clip:true}),
    panel('history-panel', 'History / Local move', 304, 726, history(ui)),
  ]
}
