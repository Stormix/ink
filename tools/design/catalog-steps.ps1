# Dot-source inside tools/dev/verify.ps1 -Steps. Each replay uses disposable data.
$states = [ordered]@{
    ready = ''
    focus = '{"t":0.7,"type":"tap","key":"find-layer"}'
    find = '{"t":0.7,"type":"tap","key":"find-layer"},{"t":0.9,"type":"type","text":"Cover"}'
    hover = '{"t":0.7,"type":"move","key":"layer/title"}'
    narrow = '{"t":0.7,"type":"drag","x":340,"y":342,"dx":-32,"dur":0.2}'
    page = '{"t":0.7,"type":"tap","key":"page-actions"}'
    edit = '{"t":0.7,"type":"tap","key":"control"},{"t":0.9,"type":"tap","key":"field/width"}'
    select = '{"t":0.7,"type":"move","key":"layer-blend/value"}'
    picker = '{"t":0.7,"type":"tap","key":"swatch/Color(Spot { stack: Fill, index: 0 }, Solid)"}'
    export = '{"t":0.6,"type":"wheel","x":1010,"y":500,"dy":-1700},{"t":0.8,"type":"tap","key":"section/inspector/export"},{"t":1.12,"type":"wheel","x":1010,"y":500,"dy":-1700},{"t":1.28,"type":"tap","x":1055,"y":452}'
    prefs = '{"t":0.7,"type":"key","name":",","cmd":true}'
    components = '{"t":0.7,"type":"tap","key":"tab/Components"}'
    slides = '{"t":0.7,"type":"tap","key":"tab/Slides"}'
    history = '{"t":0.7,"type":"key","name":"Right"},{"t":0.9,"type":"tap","key":"history-tab"}'
    scripts = '{"t":0.7,"type":"key","name":"k","cmd":true},{"t":0.85,"type":"type","text":"Scripts","every":0.01},{"t":1.05,"type":"key","name":"Enter"}'
    variables = '{"t":0.7,"type":"key","name":"k","cmd":true},{"t":0.85,"type":"type","text":"Manage variables","every":0.01},{"t":1.1,"type":"key","name":"Enter"}'
    home = '{"t":0.7,"type":"tap","key":"home"}'
    homelist = '{"t":0.65,"type":"tap","key":"home"},{"t":0.95,"type":"wheel","x":400,"y":500,"dy":-300}'
    mixed = '{"t":0.65,"hold":"shift"},{"t":0.75,"type":"tap","key":"layer/title"},{"t":0.9,"hold":""}'
    tight = '{"t":0.65,"type":"drag","x":956,"y":350,"dx":54,"dur":0.2}'
    btnrest = '{"t":0.65,"type":"wheel","x":1120,"y":410,"dy":-1700}'
    btndisabled = '{"t":0.65,"type":"key","name":"l","cmd":true,"shift":true},{"t":0.85,"type":"wheel","x":1120,"y":410,"dy":-1700}'
    btnhover = '{"t":0.65,"type":"wheel","x":1010,"y":500,"dy":-1700},{"t":1,"type":"move","key":"make-component"}'
    btnpress = '{"t":0.65,"type":"wheel","x":1010,"y":500,"dy":-1700},{"t":1,"type":"down","key":"make-component"}'
    btnkey = '{"t":0.65,"type":"tap","key":"field/Opacity(Spot { stack: Fill, index: 0 })"},{"t":0.8,"type":"key","name":"Tab"},{"t":1,"type":"wheel","x":1120,"y":400,"dy":-1700}'
    tip = '{"t":0.65,"type":"move","key":"tool-frame"}'
    note = '{"t":0.62,"type":"key","name":"k","cmd":true},{"t":0.78,"type":"type","text":"Update linked images","every":0.01},{"t":1.1,"type":"key","name":"Enter"}'
    unsaved = '{"t":0.65,"type":"tap","key":"control"},{"t":0.8,"type":"key","name":"w","cmd":true},{"t":0.95,"type":"move","key":"confirm-dialog","wait_s":3}'
    composer = '{"t":0.7,"type":"tap","key":"chat-button"},{"t":0.95,"type":"tap","key":"chat/message","wait_s":3},{"t":1.1,"type":"type","text":"Give the title more room above the player.","every":0.005}'
    prototype = '{"t":0.6,"type":"wheel","x":1010,"y":500,"dy":-1700},{"t":0.8,"type":"tap","key":"section/prototype"}'
    fill = '{"t":0.65,"type":"wheel","x":1010,"y":500,"dy":-370}'
}

$specimen = @'
for (const n of [2,3,4]) Command({ op:'create_page', id:'page-'+n, name:'Page '+n })
const asset = AddImage('image/png','iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEklEQVR4nGP8H6nHwMDAxAAGABNDAYrbC6TqAAAAAElFTkSuQmCC')
Insert(ink.page,{kind:'frame',id:'layers',name:'Player',width:320,height:400,fill:'#E6E7F1',children:[
  {kind:'text',id:'focus',name:'Track',text:'Track',x:10,y:15,fill:'#18181B'},
  {kind:'text',id:'locked',name:'Time',text:'Time',locked:true,x:10,y:50,fill:'#18181B'},
  {kind:'text',id:'hidden',name:'Duration',text:'Duration',visible:false,x:10,y:80,fill:'#18181B'},
  {kind:'rectangle',id:'rect',name:'Background',x:10,y:115,width:80,height:52,fill:'#817AF4'},
  {kind:'ellipse',id:'ellipse',name:'Play',x:120,y:115,width:52,height:52,fill:'#151619'},
  {kind:'rectangle',id:'image',name:'Artwork',x:180,y:115,width:60,height:52,fill:{type:'image',asset}},
  {kind:'frame',id:'component',name:'Transport',component:true,x:10,y:195,width:80,height:52,children:[{kind:'rectangle',id:'component-part',name:'Bar',width:12,height:16,fill:'#18181B'}]},
  {kind:'instance',id:'instance',name:'Pause',master:'component',x:110,y:195,width:80,height:52}
]})
'@
$request = @{label='Layer types'; request_id='catalog-rows'; whole_document=$true; source=$specimen}
Invoke-InkLines 'catalog-seed' @(('.call run_script ' + ($request | ConvertTo-Json -Compress)), '.save') | Out-Null

$reviewDoc = Join-Path $work 'Replies.ink'
$seed = Get-Content -Raw -LiteralPath $doc | ConvertFrom-Json -AsHashtable
$seed.id = [guid]::NewGuid().ToString()
$seed.name = 'Review'
$boards = @{
    rows = '{"t":0.8,"type":"move","key":"page/page-3"}'
    pagefocus = '{"t":1.0,"focus_key":"page/page-4","ring":true}'
    layerfocus = '{"t":0.8,"type":"tap","key":"find-layer"},{"t":0.9,"type":"move","x":400,"y":400},{"t":0.95,"type":"key","name":"Tab"},{"t":1.1,"type":"key","name":"End"}'
}

function New-ReviewDocument {
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    # Offline participants keep their assigned presence colours by session ID.
    $sessions = 'vale-2','noa-1','jay-4','tom-7','lea-6','sam-6'
    $names = 'Vale','Noa','Jay','Tom','Lea','Sam'
    $seed.comments = @(for ($i=0; $i -lt $names.Count; $i++) {
        @{ id="example-$i"; page_id='page-1'; node_id='focus'; author='Designer'; session='human';
           created_at=$now; updated_at=$now; text='Move the title down 8 px.'; request_to=$sessions[$i]
           replies=@(@{ id="answer-$i"; author=$names[$i]; session=$sessions[$i]; text='Moved the title down 8 px.'; created_at=$now; updated_at=$now }) }
})
$seed | ConvertTo-Json -Compress -Depth 100 | Set-Content -LiteralPath $reviewDoc -Encoding utf8NoBOM
}

$original = $env:INK_DATA_DIR, $env:RUNE_DIRS_ROOT
try {
    foreach ($mode in 'dark','light') {
        $theme = '{"t":0.05,"type":"key","name":"k","cmd":true},{"t":0.17,"type":"type","text":"Use the ' + $mode + ' theme","every":0.01},{"t":0.47,"type":"key","name":"Enter"}'
        foreach ($name in $states.Keys) {
            # Width, panel expansion and theme are persisted between launches.
            $tag = if ($name -eq 'ready') { $mode } else { "$mode-$name" }
            $env:INK_DATA_DIR = "$work\$tag\library"
            $env:RUNE_DIRS_ROOT = "$work\$tag\rune"
            $events = @($theme, $states[$name]) -ne ''
            $at = if ($name -in 'export','prototype','fill') { '3.5' } elseif ($name -eq 'note') { '2' } else { '1.5' }
            Show-InkStep $tag ('[' + ($events -join ',') + ']') -At $at
        }
        foreach ($name in $boards.Keys) {
            $tag = "$mode-$name"
            $env:INK_DATA_DIR = "$work\$tag\library"
            $env:RUNE_DIRS_ROOT = "$work\$tag\rune"
            Show-InkStep $tag ('[' + $theme + ',{"t":0.65,"type":"tap","key":"arrow"},' + $boards[$name] + ']') -Board
        }

        $tag = "$mode-answers"
        $env:INK_DATA_DIR = "$work\$tag\library"
        $env:RUNE_DIRS_ROOT = "$work\$tag\rune"
        & {
            New-ReviewDocument
            $doc = $reviewDoc
            Show-InkStep $tag ('[' + $theme + ',{"t":0.7,"type":"tap","key":"requests-tab"}]') -Board -Size '1280x1760'
        }

        foreach ($name in 'canvas','presence') {
            $tag = "$mode-$name"
            $env:INK_DATA_DIR = "$work\$tag\library"
            $env:RUNE_DIRS_ROOT = "$work\$tag\rune"
            $out = New-InkArtifact $tag
            $events = if ($name -eq 'canvas') { "[$theme]" } else {
                '[' + $theme + ',{"t":2.05,"type":"tap","key":"activity-button"}]'
            }
            Set-Content -LiteralPath "$out.events.json" -Value $events -Encoding utf8NoBOM
            uv run --with pillow python -B "$PSScriptRoot/catalog-presence.py" $work $out > "$out.stdout" 2> "$out.stderr"
            if ($LASTEXITCODE) { throw "Presence capture failed. See $out.stderr" }
        }
    }
} finally {
    $env:INK_DATA_DIR, $env:RUNE_DIRS_ROOT = $original
}
