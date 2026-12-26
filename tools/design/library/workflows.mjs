export function workflows({ frame, rect, text, icon, instance: use, master, board }) {
  const surface = { fill:'bg_base', stroke:'border_base', radius:'xl', shadow:'editor' }
  const rule = (id, x, y, w) => rect(id, 'Divider', x, y, w, 1, 'border_base')
  const label = (id, name, x, y, w) => text(id, name, x, y, w, 24, 'ink/type/tab_active')
  const hint = (id, name, x, y, w) => text(id, name, x, y, w, 20, 'ui', 'text_muted')
  const panel = (id, name, builder, capture, x, y, w, h, content, state, paint = surface) =>
    master(frame(id, name, x, y, w, h, content, paint), builder, capture, null, state)
  const workspace = [
    panel('home-actions', 'Home / Actions', 'tabs_home::top', null, 32, 127, 648, 68, [
      text('home-title', 'Home', 16, 0, 170, 68, 'ink/type/panel_title'),
      ...[['Open file','OPEN',204,120], ['Import','IMPORT',335,116], ['New design','PLUS',462,168]]
        .map(([name, glyph, x, w], i) => frame('home-action-'+i, name, x, 16, w, 36, [
          icon('home-action-icon-'+i, glyph, (w-20-name.length*7)/2, 10, 16, i === 2 ? 'text_contrast' : 'text_base'),
          text('home-action-name-'+i, name, (w-20-name.length*7)/2+22, 0, name.length*7+6, 36, 'ui_medium',
            i === 2 ? 'text_contrast' : 'text_base'),
        ], { fill:i === 2 ? 'bg_contrast' : 'bg_button_neutral', radius:'md' })),
    ], { View:'Home' }),
    panel('home-designs', 'Home / Recent designs', 'tabs_home/designs::view', 'designs', 32, 209, 648, 196, [
      label('home-recent', 'Recent', 18, 19, 86), hint('home-drafts', 'Drafts', 106, 21, 86),
      frame('home-search', 'Search', 407, 13, 223, 34, [
        icon('home-search-icon','SETTINGS_SEARCH',10,10,14), hint('home-search-label','Search designs',33,7,169),
      ], { fill:'ink/field', radius:'sm' }),
      rule('home-line',0,61,648),
      ...['Player', 'Transport controls'].flatMap((name, i) => {
        const id = 'home-file-'+i, y = 73+i*58
        return [rect(id+'-preview', 'Preview', 18, y, 65, 40, i ? 'ink/row':'layer_02', 'sm'),
          icon(id+'-icon', i ? 'COMPONENT':'SAMPLE', 40, y+9, 22, i ? 'ink/on_row' : 'text_base'),
          text(id+'-title', name, 99, y, 234, 40, 'ui_medium'),
          hint(id+'-date', i ? 'Yesterday' : 'Just now', 411, y+10, 100),
          use(id+'-more', 'mini-more', 604, y+9)]
      }),
    ], { Tab:'Recent' }),
    panel('tab-strip', 'Open designs', 'tabs::strip', 'tabs', 32, 423, 648, 56, [
      icon('tabs-home', 'HOME', 16, 20),
      frame('tabs-player', 'Selected design', 51, 10, 218, 36, [
        icon('tabs-file','NEW_DESIGN',9,10,16,'text_base'),
        text('tabs-selected', 'Player', 31, 0, 153, 36, 'tabs/type/ui_medium'),
        icon('tabs-close', 'CLOSE', 194, 10),
      ], { fill:'tabs/color/pressed', radius:'tabs/metrics/tab_strip/radius' }),
      icon('tabs-add', 'PLUS', 283, 20), icon('tabs-agents', 'AGENT', 377, 20, 16, 'text_base'),
      text('tabs-agents-label','Agents',399,0,58,56,'ui_medium'),
      frame('tabs-chat', 'Chat', 458, 12, 72, 32, [
        icon('tabs-message','MESSAGE',9,8), text('tabs-chat-label','Chat',31,0,40,32,'ui_medium'),
      ], { fill:'bg_button_neutral', radius:'lg' }),
      frame('tabs-export', 'Export', 539, 12, 94, 32, [
        icon('tabs-export-icon','EXPORT',9,8), text('tabs-export-label','Export',31,0,46,32,'ui_medium'),
        icon('tabs-export-arrow','CHEVRON_DOWN',74,10,12),
      ], { fill:'bg_button_neutral', radius:'lg' }),
    ], { Selected:'Player' }),
    panel('toolbar', 'Drawing tools', 'settings/toolbar::tools', 'tools', 32, 505, 508, 'ink/bar_height', [
      ...['tool-select','tool-hand','tool-frame','tool-rectangle','tool-ellipse','polygon',
        'tool-pen','tool-text','note','place-image','comment']
        .map((key,i) => use('tool-'+i, 'canvas-'+key, 7+38*i, 7)),
      icon('toolbar-dots','MORE',436.02,16,18,'text_base'), text('toolbar-more','More',460.02,17,34,16,'ui_medium'),
    ], { Selected:'Select' }, { ...surface, fill:'layer_01' }),
    panel('zoom-bar','Zoom', 'chrome::zoom_bar','zoom-bar',556,511,114,38,[
      icon('zoom-fit','FIT',11,11), text('zoom-value','100%',43,0,48,38,'ink/type/tab_active','text_base','center'),
      icon('zoom-arrow','CHEVRON_DOWN',92,13,12),
    ], { Zoom:'100%' }, { ...surface, fill:'layer_01' }),
  ]

  const inspected = [
    panel('inspector-position', 'Inspector / Position & size', 'inspector::sections', 'section/Position & size', 32, 129, 304, 215, [
      label('position-title', 'Position & size', 17, 13, 126), icon('position-chevron','CHEVRON_DOWN',119,19,12),
      use('position-align','align-tools',17,47),
      ...[['X','26'],['Y','63'],['W','314'],['H','314']].map(([Label, Value],i) =>
        use('position-'+Label,'number-default',17+141*(i%2),89+42*Math.floor(i/2),{Label,Value})),
      use('position-compare','action-small',17,173),
    ], { Selection:'Cover' }),
    panel('inspector-appearance','Inspector / Appearance','inspector::appearance','section/Appearance',32,364,304,131,[
      label('appearance-heading','Appearance',17,13,127), icon('appearance-arrow','CHEVRON_DOWN',105,19,12),
      use('appearance-radius','number-default',17,47,{Label:'R',Value:'0'}),
      use('appearance-opacity','number-default',158,47,{Label:'%',Value:'100'}),
      use('appearance-clip','checkbox-on',17,89),
    ],{ Selection:'Frame' }),
    panel('inspector-fill','Inspector / Fill','appearance/paints::rows','section/Fill',32,515,304,141,[
      label('fill-heading','Fill',17,13,100),icon('fill-arrow','CHEVRON_DOWN',47,19,12),
      use('fill-add','mini-plus',265,15), use('fill-paint','paint-row',17,47),use('fill-blend','select-field',17,89),
    ],{ State:'Solid' }),
    panel('export-panel','Export selection','exports::panel','section/inspector/export',364,129,304,273,[
      label('export-title','Export',17,13,94),icon('export-arrow','CHEVRON_DOWN',72,19,12),
      hint('export-scope','Selection',17,49,94),text('export-name','Cover',117,49,170,20,'ui','text_base','right'),
      use('export-kind','segments-format',17,83),use('export-scale','segments-scale',17,125),
      use('export-backdrop','segments-background',17,167),use('export-action','action-wide',17,217),
    ],{ Selection:'Cover', Format:'PNG', Scale:'1×' }),
    panel('prototype-controls','Prototype / Trigger','prototype/inspect::section','section/prototype',364,422,304,234,[
      label('prototype-title','Prototype',17,13,132),icon('prototype-arrow','CHEVRON_DOWN',91,19,12),
      use('prototype-does','select-field',17,47,{Label:'On click',Value:'Go to'}),
      use('prototype-to','select-field',17,89,{Label:'Frame',Value:'Player'}),
      use('prototype-transition','select-field',17,131,{Label:'Transition',Value:'Push'}),
      use('prototype-extra','select-field',17,173,{Label:'Trigger',Value:'Choose…'}),
    ],{ Trigger:'On click' }),
  ]
  const library = [
    panel('component-list','Components','design/components::panel','components',32,125,256,217,[
      use('components-find','search-layers-compact',17,13,{Label:'Find a component'}),
      icon('components-manage','COMPONENT',221,22,16,'ink/component'),
      hint('components-group','This design',17,58,188),
      ...['Playback','Track title','Transport controls'].flatMap((name,i) => [
        icon('component-mark-'+i,'COMPONENT',17,92+34*i,16,'ink/component'),
        text('component-name-'+i,name,41,83+34*i,171,34),
        text('component-count-'+i,String([2,4,1][i]),212,83+34*i,24,34,'small','text_muted','right'),
      ]),
    ],{ Group:'This design' }),
    panel('slide-list','Slides','slides/list::panel','slides',307,125,256,217,[
      label('slides-heading','Slides',17,13,158),icon('slides-play','SAMPLE',221,17),
      ...['Player','Queue'].flatMap((name,i) => {
        const y = 54+i*75
        return [rect('slide-paper-'+i,'Slide preview',17,y,88,60,i ? 'ink/row':'layer_02','sm'),
          icon('slide-icon-'+i,i ? 'PLAN':'SAMPLE',51,y+20,20,i ? 'ink/on_row':'text_base'),
          text('slide-name-'+i,name,118,y,112,60,'ui_medium')]
      }),
    ],{ State:'Two slides' }),
    panel('script-shelf','Scripts','scripts/panel::browse','scripts',582,125,304,217,[
      use('scripts-open','action-small',17,17,{Label:'Open script'}),label('scripts-heading','Charts',17,53,177),
      ...['Bar chart','Line chart'].flatMap((name,i) => {
        const id = 'chart-'+i, x = 17 + 140*i
        const bars = [14,29,25,46,37,51].map((h,j) => rect(id+'-bar-'+j,'Series '+j,12+18*j,69-h,11,h,'bg_accent',2))
        const line = frame(id+'-line','Series',12,13,100,58,[],{kind:'path',path:'M0 49L20 30L40 40L60 9L80 26L100 3',
          view_box:{x:0,y:0,width:100,height:58},stroke:'bg_accent',weight:2})
        return [frame(id,name,x,86,129,83,i ? [line] : bars,{fill:'layer_01',radius:'xs'}),
          text(id+'-name',name,x,173,129,24,'ui','text_base','center')]
      }),
    ],{ Category:'Charts' }),
    panel('variables-table','Variables / Modes','design/manager::variables_page','manager/table',32,368,854,200,[
      ...['Name','Light (default)','Dark','Classic','Used'].map((name,i) => hint('variable-column-'+i,name,17+i*174,12,i===4 ? 91 : 150)),
      rule('variables-heading-line',0,44,854),
      ...['bg_base','bg_accent','text_base'].flatMap((name,i) => {
        const y = 51+i*46
        return [text('variable-name-'+i,name,17,y,156,32,'ui_medium'),
          ...['light','dark','classic'].map((mode,j) => {
            const id='variable-'+i+'-'+j, role='editor/color/'+name
            return frame(id,mode,191+j*174,y,151,32,[
              rect(id+'-color',name,0,6,20,20,role,'xs',{mode,stroke:'border_base'}),
              text(id+'-token',mode+'/'+(i === 1 ? 'accent' : i === 0 ? (j === 1 ? 'sidebar' : 'bg') : (j === 1 ? 'text' : 'fg')),30,0,119,32,'mono'),
            ])
          }),hint('variable-count-'+i,['12','5','28'][i],713,y+6,86)]
      }),
    ],{ Axis:'Mode' }),
  ]
  const collaboration = [
    panel('connected-agents','Agents','chrome::activity_list','connected-agents',32,125,302,188,[
      ...[['Vale','On Cover','Can edit'],['Noa','On Player','Review only']].flatMap(([name,scope,access],i) => [
        use('agent-avatar-'+i,'avatar-'+i,16,24+i*53),
        text('agent-name-'+i,name,45,13+i*53,116,22,'ui_medium'), hint('agent-scope-'+i,scope,45,33+i*53,104),
        text('agent-access-'+i,access,158,13+i*53,109,40,'ui','text_muted','right'),
        icon('agent-menu-'+i,'CHEVRON_DOWN',274,27+i*53,12),
      ]),rule('agents-line',0,122,302),
      use('agents-permissions','action-small',16,139,{Label:'Defaults & files'}),
    ],{ Connected:'Two agents' }),
    panel('composer','Chat / Composer','chat/panel::composer','chat/composer',356,125,338,188,[
      use('composer-avatar','avatar-0',13,15),text('composer-agent','Vale',40,13,120,21,'ui_medium'),
      hint('composer-access','Ask to edit',231,14,92),rule('composer-line',12,46,314),
      text('composer-field','Give the title more room above the player.',13,58,306,39),
      icon('composer-plus','PLUS',14,151),icon('composer-voice','MICROPHONE',255,151),
      frame('composer-send','Send',289,143,32,32,[icon('composer-icon','UP',7,7,18,'submit_fg')],{fill:'bg_accent',radius:'lg'}),
    ],{ State:'Draft' },{...surface,fill:'layer_02'}),
    panel('review-answer','Review / Response','requests/panel::answer','review/{id}',32,340,302,225,[
      use('review-agent','avatar-0',16,17),text('review-who','Vale',43,15,104,22,'ui_medium'),
      text('review-state','Ready to review',151,15,132,22,'small_medium','ink/live','right'),
      text('review-request','Move the title down 8 px.',16,55,266,25,'ui_medium'),
      hint('review-edit','Latest edit · Moved Track title',16,85,270),
      use('review-locate','action-small',16,119,{Label:'Show on canvas'}),
      rule('review-line',0,161,302),use('review-replies','action-dismiss',16,178,{Label:'Replies'}),
      use('review-done','action-confirm',211,178,{Label:'Resolve'}),
    ],{ State:'Ready to review' }),
    panel('history-panel','History','extensions/history::panel','history-panel',356,340,338,225,[
      frame('history-find','Search edits',17,14,304,34,[
        icon('history-find-icon','SETTINGS_SEARCH',10,10,14),hint('history-find-label','Search edits, layers or people',33,7,248),
      ],{fill:'ink/field',radius:'sm'}),
      ...[['Vale','Moved Track title'],['Noa','Renamed Cover'],['You','Created Player']].flatMap(([who,action],i) => [
        i < 2 ? use('history-avatar-'+i,'avatar-'+i,18,74+i*51) : icon('history-user','SELECT',18,74+i*51),
        text('history-action-'+i,action,45,62+i*51,225,22,'ui_medium'),hint('history-name-'+i,who,45,82+i*51,155),
        icon('history-details-'+i,'CHEVRON_RIGHT',295,74+i*51),
      ]),
    ],{ State:'Recent edits' }),
  ]
  const pointer = panel('agent-pointer', 'Agent cursor', 'overlay::pointers', 'pointer/{session}', 230, 151, 59, 36, [
    icon('mark-body','MARK_BODY_SMALL',0,0,24,'ink/paper'),icon('mark-tip','MARK_TIP_SMALL',0,0,24,'ink/presence/1'),
    frame('mark-caption','Agent name',18,19,41,17,[
      text('mark-label','Noa',0,0,41,17,'small_medium','ink/on_presence','center'),
    ],{fill:'ink/presence/1',radius:'xs'}),
  ],{Agent:'Noa'}, {})
  function spectrum(id, name, y, height, angle, colors) {
    const node = rect(id, name, 12, y, 208, height, null, 'sm')
    node.fill = { type:'linear', angle, stops:colors.map((color,i) => ({color,offset:i/(colors.length-1)})) }
    return node
  }
  const picker = panel('colour-picker','Solid colour','appearance/picker::swatch','color/{field}',914,125,232,301,[
    spectrum('picker-saturation','Saturation',12,140,0,['#FFFFFF','#3200FF']),
    spectrum('picker-value','Value',12,140,90,['#00000000','#000000']),
    rect('picker-choice','Picked colour',132,25,13,13,null,7,{stroke:'white',weight:2}),
    spectrum('picker-hue','Hue',165,13,0,['#FF0000','#FFFF00','#00FF00','#00FFFF','#0000FF','#FF00FF','#FF0000']),
    rect('picker-hue-handle','Hue handle',152,163,17,17,null,9,{stroke:'white',weight:2}),
    text('picker-caption','Opacity',12,194,127,23),text('picker-percent','100%',158,194,62,23,'ui','text_base','right'),
    rect('picker-track','Opacity',12,228,208,4,'bg_accent',2),
    rect('picker-thumb','Handle',205,222,16,16,'knob',8),
    icon('picker-sample','PAINT_PICK',15,261),hint('picker-screen','Pick from the screen',41,259,173),
  ],{ State:'Open' },{...surface,fill:'layer_01'})
  const settings = [
    panel('preferences','Preferences / Appearance','settings/preferences::build','preferences',32,125,520,301,[
      text('preferences-title','Preferences',18,13,310,30,'ink/type/panel_title'),
      use('preferences-close','mini-close',477,17),
      label('preferences-appearance','Appearance',18,58,224),
      text('preferences-theme-label','Theme',18,91,178,34),use('preferences-theme','segments-theme',232,91),
      text('preferences-colors-label','Colour themes',18,139,178,22),hint('preferences-colors-detail','Blume Soft and Ink Light',18,157,200),
      use('preferences-colors','button-default',328,141,{Label:'Choose or import…'}),
      text('preferences-motion-label','Motion',18,191,178,34),use('preferences-motion','segments-motion',232,191),
      text('preferences-compact-label','Compact inspector',18,239,178,22),hint('preferences-compact-detail','Show only position, size and fill.',18,257,260),
      use('preferences-compact','switch-off',448,242),
    ],{ Section:'Appearance' },{...surface,fill:'layer_01'}),
    panel('canvas-overlay','Canvas / Selection','overlay::build','canvas',575,125,316,301,[
      hint('canvas-label','Player',35,33,188),rect('canvas-frame','Player',35,61,237,182,'layer_01','md'),
      rect('canvas-guide','Guide',0,96,316,1,'ink/guide'),
      rect('canvas-selected','Selection',62,96,142,88,'ink/selection_fill',0,{stroke:'ink/selection'}),
      ...[[59,93],[200,93],[59,180],[200,180]].map(([x,y],i) =>
        rect('canvas-handle-'+i,'Handle',x,y,'ink/handle_size','ink/handle_size','ink/handle',1,{stroke:'ink/selection'})),
      frame('canvas-measure','Size',103,191,60,17,[
        text('canvas-measure-label','142 × 88',0,0,60,17,'small_medium','ink/on_measure','center'),
      ],{fill:'ink/measure',radius:'xs'}),
      use('pointer-copy','agent-pointer',180,132),
    ],{State:'Designer selection and agent pointer'},{fill:'ink/canvas',stroke:'border_base',radius:'xl'}),
    picker,
    label('presence-examples','Agent cursor',32,451,180),
    frame('pointer-demo','Presence',32,481,220,72,[{...pointer,x:16,y:17}],{fill:'ink/canvas',radius:'sm'}),
    label('motion-test','Interactive controls',301,451,210),
    frame('interaction-demo','Try in Play',301,481,590,72,[
      use('try-button','button-default',19,19),use('try-switch','switch-on',244,24),
      use('try-check','checkbox-off',353,24),
    ],{fill:'layer_01',radius:'sm'}),
    label('picker-sample-label','Colour swatch',914,451,180),
    frame('picker-sample-demo','Paint',914,481,232,72,[
      use('picker-swatch','fill-swatch',16,22),text('picker-swatch-name','Accent',54,22,131,28),
      icon('picker-swatch-arrow','CHEVRON_DOWN',196,30,12),
    ],{fill:'layer_01',radius:'sm'}),
  ]
  return [
    board('workspace', 'Workspace', 'Home, open designs and the drawing toolbar.', 0, 0, 712, 596, workspace),
    board('inspector', 'Inspector', 'The selected frame, its appearance and its export and prototype settings.', 776, 0, 700, 690, inspected),
    board('library', 'Design resources', 'Components, slides, chart presets and a table of themed variables.', 0, 754, 918, 606, library),
    board('collaboration', 'Working together', 'Two connected agents, a draft, a reply to review and the recent edits.', 982, 754, 726, 606, collaboration),
    board('preferences-examples', 'Appearance and presence', 'In Play, toggle Compact inspector, check Clip content and press Create component.',
      0, 1424, 1178, 594, settings),
  ]
}
