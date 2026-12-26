import { pointer } from './people.mjs'

// The Player content belongs to the document and stays the same in every editor theme.
function cover() {
  const ink = '#191918'
  const label = (id, text, x, y, width, height, font_size, font_weight) => ({
    id, kind:'text', name:text, text, x, y, width, height, font_size, font_weight, font_family:'Arial', fill:ink,
  })
  return {
    id:'cover', name:'Cover', kind:'frame', x:16, y:16, width:314, height:314, clip:true, fill:'#FF592E',
    children:[
      ...Array.from({ length:42 }, (_, i) => ({
        id:'groove-'+i, name:'Groove '+(i+1), kind:'ellipse', x:20, y:109, width:274, height:96,
        rotation:-113+3.1*i, stroke:{ color:ink, width:2.55 },
      })),
      label('mark', 'FORMA®', 14, 11, 96, 22, 16, 700),
      label('edition', 'STEREO  /  07', 229, 285, 82, 16, 10, 500),
    ],
  }
}

export function states(ui, mode) {
  const { frame, rect, text, value } = ui
  // overlay::outline closes the loop with one more pass across its first edge.
  function outline(id, name, x, y, width, height, stroke) {
    const paint = { stroke, weight:1.5, appearance:{ stroke:{ align:'center' } } }
    return frame(id, name, x, y, width, height, [
      frame(id+'-top', 'Closing edge', 0, 0, width, 1, [], {
        kind:'path', path:'M0 0H'+width, view_box:{ x:0, y:0, width, height:1 }, ...paint,
      }),
    ], paint)
  }
  const edge = { stroke:'ink/selection', appearance:{ stroke:{ align:'outside' } } }
  const half = Math.floor(value('ink/handle_size', mode) / 2)
  const corners = [[16,16], [330,16], [330,330], [16,330]]
  const inset = n => n < 173 ? n + 14 : n - 14
  const view = frame('canvas-overlay', 'Canvas / Selection', 0, 0, 346, 356, [
    cover(),
    outline('title', 'Noa / Parallel Lines', 16, 351, 285, 40, 'ink/presence/1'),
    outline('selection', 'Selection', 16, 16, 314, 314, 'ink/selection'),
    ...corners.flatMap(([x,y], i) => [
      rect('resize-'+i, 'Resize', x-half, y-half, 'ink/handle_size', 'ink/handle_size', 'ink/handle', 1, edge),
      rect('corner-'+i, 'Corner radius', inset(x)-3, inset(y)-3, 6, 6, 'ink/handle', 3, edge),
    ]),
    frame('measure', 'Size', 142.89, 337, 60.22, 17, [
      text('dimensions', '314 × 314', 0, 1, 60.22, 15, 'small', 'ink/on_measure', 'center'),
    ], { fill:'ink/measure', radius:'xs' }),
    { ...pointer(ui, 'noa', 'Noa', 1, 31.48), x:22, y:276 },
  ], { clip:true })
  view.fill = '#F8F6F1'
  return [view]
}
