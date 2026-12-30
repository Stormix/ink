# Paint, strokes and effects

Everything a layer paints is described by `Node.fill`, `Node.stroke`, `Node.shadow` and `Node.appearance`. The scene renderer in `crates/ink-scene/src/paint.rs` draws the canvas, captures and raster exports from the same resolved lists, so they agree.

## How the stacks fit together

`fill`, `stroke` and `shadow` are still the first entry of each stack. `appearance` mixes that entry in and adds more after it. Files and agents that only know the plain properties keep working.

| Key in `appearance` | What it holds |
| --- | --- |
| `fill` | `visible`, `opacity` and `blend` of the plain fill |
| `fills` | More fills over it, bottom first |
| `stroke` | `base` (mix of the stroke color), `paints` over it, `align`, `sides`, `cap`, `join`, `miter`, `dashes`, `dash_offset`, and the parts of a [stroke shape](#stroke-shape) |
| `shadow` | `visible`, `opacity` and `blend` of the plain shadow |
| `effects` | More effects, in order |
| `motion_blur` | `visible`, `length` and `angle` of a smear over the finished layer |
| `blend` | Blend mode of the finished layer |
| `color_space` | `display_p3` for a layer with [colors past sRGB](#display-p3) |
| `headroom` | Stops [above white](#hdr), from 0 to 3 |
| `outer_glow`, `inner_glow` | Light around the layer or inside its edge. See [Glow, bevel and soft edge](#glow-bevel-and-soft-edge) |
| `bevel` | A lit and shaded edge |
| `soft_edge` | One side that fades out |
| `light` | The effects that follow the [screen light](#screen-light) |
| `mask` | `shape`, `transparency` or `brightness`. Hides parts of the layers above. See [Layer masks](masks.md) |
| `adjust` | `exposure`, `contrast`, `highlights`, `shadows`, `warmth` and `saturation` of the finished layer, each from -1 to 1 |
| `fade` | `angle`, `start`, `end` and `opacity` of a fade across the layer |
| `dissolve` | `amount`, `size` and `seed` of the grains taken out of the layer |
| `noise` | Grain in one to eight `colors`, with `visible`, `size`, `density`, `opacity` and `seed` |
| `rough_edge` | An uneven edge, with `visible`, `depth`, `size` and `seed` |

Patches merge by these keys. A list such as `fills` is replaced as a whole.

```json
{"appearance": {"fills": [
  {"source": {"type": "gradient", "shape": "angular",
    "from": {"x": 0.5, "y": 0.5}, "to": {"x": 1, "y": 0.5}, "side": {"x": 0.5, "y": 1},
    "stops": [{"offset": 0, "color": "tomato"}, {"offset": 1, "color": "hsl(210 80% 60%)"}]},
   "opacity": 0.6, "blend": "multiply"}
]}}
```

Colors accept hex codes, CSS names, `rgb()` and `hsl()`. They are stored as `#RRGGBB` or `#RRGGBBAA`.

## Display P3

`color_space: "display_p3"` reads the layer's own color codes as Display P3. The codes stay the same, so `#FF0000` becomes a redder red. Greys look the same. Children, and layers without the key, stay sRGB.

| Where | What P3 layers become |
| --- | --- |
| PNG, JPEG and WebP exports | P3 pixels with an ICC profile. PNG also has a `cICP` chunk. A file without P3 layers is written as before |
| Canvas with **Wide colour** on | P3 tiles on an extended sRGB surface |
| Everything else, including captures, previews, slides, motion, SVG, HTML and PDF | The nearest sRGB color with the same lightness and hue |

A picture with a Display P3 profile keeps its colors on a P3 layer. On other layers its values count as sRGB, as before.

**Wide colour** is off by default and applies after a restart. On Windows and other systems without a gamma-encoded wide surface, Rune then blends the window in linear light, so translucent edges over the canvas differ slightly from the usual look. The screen also has to be managed: Windows needs HDR or automatic colour management on, and otherwise clips to sRGB. When the window has no wide surface, Rune clips each channel.

Layers blend with their encoded values, in P3 where the canvas is P3. Translucent and blended sRGB layers can differ slightly there from an sRGB canvas.

## HDR

`headroom` makes the finished layer, with its children, that many stops brighter than its SDR look. One stop is twice the light, three is the most. A child is as bright as the brightest of itself and its parents. A layer over it covers the light. A layer that blends keeps the light behind it, unless it has more.

Ink draws a second picture, the gain map, with the stops of every pixel.

- **On the canvas**, a shader multiplies the tile by it. This needs **Wide colour**, a restart, and a screen in HDR mode. Rune reports how far the screen goes, and brighter layers stop there.
- **JPEG exports** hold the SDR picture and the gain map, in the format of Adobe gain maps and Ultra HDR 1.0. Readers without HDR show the SDR picture.
- PNG, WebP, SVG, HTML and PDF, and captures, previews, slides and prototypes, stay SDR.

Both pictures have 8 bits per channel, so smooth dark gradients can show steps at two or three stops. Where a see-through layer mixes with a bright one, the stops are mixed and not the light, which is close but not exact. Each bright tile takes an extra pass on the GPU.

## Paint sources

Points are fractions of the layer's box.

- `solid` has a `color`.
- `gradient` has a `shape` of `linear`, `radial` or `angular` and three points. A linear one runs from `from` to `to`. A radial one is an ellipse around `from` that reaches `to` and `side`. An angular one turns clockwise around `from`, starting towards `to`. An optional `style` holds [more about it](#gradient-styles).
- `mesh` has `columns`, `rows` and `(columns + 1) × (rows + 1)` points in rows from the top left. Each point has a `position`, a `color` and optional curve handles `left`, `right`, `up` and `down`. At most 24 columns and rows.
- `image` has an `asset`, a `fit`, an optional `crop` and an optional `link`. A rectangular crop uses fractions of the picture. A rotated or mirrored crop uses a six-number transform `[a,b,c,d,tx,ty]` from image fractions to crop fractions before fitting. The asset is never cut.
- An `image` whose `asset` is an MP4, MOV or WebM file is a video. Its optional `poster` names an image asset, which shows at rest and in captures, exports, slides and prototypes. Without a poster the paint is empty until it plays.
- `model` has a `model` with the `asset` of a GLB file, a `camera` and a `light`. See [3D models](#3d-models).
- A `shader` paint keeps the original Pen object under `source.shader.pen`. A shader effect keeps it under `kind.pen`. The adjacent `fallback` and `mask` fields accept image asset IDs for a still and an alpha mask. The optional `images` list accepts up to four asset IDs, with `null` for unused slots.

Use `linear_burn` or `linear_dodge` in the `blend` field of a layer, paint, shadow or shader effect. These modes subtract white from the sum of the colours or add the colours, respectively, and clamp each channel to the available range.

## Gradient styles

A gradient paint without `style` mixes its colours in sRGB, as before. Set any of these keys to change it.

| Key in `style` | What it does |
| --- | --- |
| `interpolation` | `srgb`, `oklab` or `oklch`. OKLab keeps the middle from getting dark or grey. OKLCH also keeps it saturated |
| `hue` | The way OKLCH takes around the hue circle: `shorter`, `longer`, `increasing` or `decreasing`, as in CSS |
| `spread` | `pad`, or `repeat` or `mirror` for the stretch between the first and last stop |
| `diamond` | Makes a `radial` gradient a diamond with corners at `to` and `side` |
| `dither` | Hides banding in the canvas, captures and image exports |
| `points` | A place for the colour of each stop, in the same order. Colours spread from them, and the line and offsets have no effect |

```json
{"type": "gradient", "shape": "linear",
 "from": {"x": 0, "y": 0.5}, "to": {"x": 1, "y": 0.5}, "side": {"x": 0, "y": 1},
 "stops": [{"offset": 0, "color": "#FF6B35"}, {"offset": 0.25, "color": "#3A86FF"}],
 "style": {"interpolation": "oklch", "spread": "mirror", "dither": true}}
```

Free points have no order to turn through the hues in, so OKLCH mixes them like OKLab. A gradient takes up to 64 of them.

SVG, PDF and HTML get extra stops along an OKLab or OKLCH gradient and repeat it themselves, without dithering. Diamonds and free points become images there. Pen files keep the plain gradient. A morph moves free points when the rest of both styles is the same, and otherwise fades between the gradients.

## Layer patterns

A paint with a `pattern` shows live copies of another layer in place of its `source`. It works in `fills` and in `stroke.paints`.

```json
{"appearance": {"fills": [
  {"source": {"type": "solid", "color": "#F4F1EA"},
   "pattern": {"layer": "star", "tiling": "brick", "spacing": {"x": 12, "y": 12}, "offset": {"x": 0, "y": 0}, "scale": 0.5}}
]}}
```

- `layer` is any layer in the document, on any page. One inside an instance goes by its expanded path. It can be hidden. Its own rotation, opacity and effects show, and those of what it is in do not.
- `tiling` is `grid`, `brick` or `hexagon`. Bricks move every other row by half a step. Hexagon does too and sets rows closer, so circles touch and hexagons with a point at the top interlock.
- `spacing` is the room between copies in document units, below zero to overlap them. A step is never less than a quarter of a copy.
- `offset` moves all copies from the top left of the painted layer's box. Copies turn and flip with that layer.
- `scale` is the size of a copy, from 0.01 to 100.

Copies follow every edit to the layer. Patterns can be inside the layer that is repeated, up to six deep. `source` shows when the layer is deleted, has no size, or would end up repeating itself. Duplicating both layers together points the new pattern at the new layer.

Animations, shaders and videos in a repeated layer stay still, and prototypes repeat it as designed. In a gain map, copies are as bright as the painted layer. SVG, HTML and PDF exports write a vector pattern. Pen has none, so Pen files show `source`.

In the inspector, choose **Pattern** as the kind of a fill or stroke, then click the layer to repeat on the canvas or in Layers.

## Texture

`noise` lays square grains over what a layer and its children paint. Each grain takes one of its `colors`, and transparency stays as it was. `rough_edge` eats up to `depth` into the edge of the same picture and never paints outside it. A drop shadow follows the rough edge, without its spread. Set either to `null` to remove it.

Grains and notches come from `seed` and the layer's own coordinates, so they stay in place at any zoom, in captures and when the layer moves. Grains much smaller than a pixel show as their average color. Blending inside a textured layer stops at that layer.

```json
{"appearance": {"noise": {"colors": ["#111111", "#FFFFFF"], "size": 2}, "rough_edge": {"depth": 6}}}
```

SVG and HTML exports turn a textured layer into an image. Interactive HTML and Pen files leave the texture out.

## Stroke shape

Use **Stroke shape** in the inspector, or these optional keys of `appearance.stroke`. An edit replaces `stroke` as a whole, so send its other keys too.

```json
{"stroke": {"color": "#191918", "width": 6}, "appearance": {"stroke": {
  "width_profile": [{"at": 0, "width": 0}, {"at": 0.5, "width": 1}, {"at": 1, "width": 0}],
  "brush": {"kind": "bristle", "bristles": 9, "gaps": 0.35, "seed": 1},
  "end_arrow": {"kind": "triangle", "size": 4},
  "wiggle": {"size": 3, "length": 24, "uneven": 1, "seed": 1}
}}}
```

- `width_profile` multiplies the width along each contour. `at` is a share of its length. A closed contour whose first and last widths differ has a step where it begins.
- `brush` is a `nib` with an `angle` and `roundness`, a `bristle` brush with `bristles` and `gaps`, or `dots` with `spacing`, `scatter`, `angle` and `roundness`.
- `start_arrow` and `end_arrow` are a `line`, `triangle`, `circle`, `diamond` or `bar`. They only show on open paths and arcs, whose stroke is then centred. The size is in stroke widths and ignores the width profile.
- `wiggle` moves the line up to `size` off its path. `uneven` goes from an even wave to an unsteady hand. The path keeps its anchors.

Everything is worked out from the path, the stroke's width and `seed` in the layer's own space, so it looks the same at any zoom. Dashes are cut from the finished line. In between two states the numbers blend, and strokes with another brush, seed or kind of arrowhead fade. An even wave on a closed shape always has whole waves, so it can jump while the shape changes size.

Edges with their own widths become separate straight lines, which stop at rounded corners. SVG and HTML exports write the stroke as a filled path. Pen files keep an even stroke.

## Paint order

1. Background blur and glass, inside the layer's shape
2. Drop shadows, then the outer glow. The layer's shape is cut out of the shadows when it has step 1
3. Fills
4. Inner shadows, inner glow, then the bevel
5. Stroke, then children. A clipping layer paints its children first
6. Shader effects over the layer, in stack order
7. Rough edge, then noise, over steps 3 to 6
8. Layer blur, motion blur, soft edge, colour adjustments, fade, dissolve, opacity and the layer's blend mode, over steps 2 to 7

Paints and shadows blend with everything behind the layer. A layer or parent with opacity below 100%, a layer blur, an adjustment, a fade, a dissolve or its own blend mode is flattened first, as in CSS, so blending and background effects inside it stop there. Clipping does not stop them.

Blur radii are twice the standard deviation. The plain `stroke` turns a stroke on and holds its width. `sides` works on frames and rectangles.

## Directional blurs

A `layer_blur` or `backdrop_blur` can change across the layer. Its `radius` is where it ends, and `progressive` holds the rest.

```json
{"type": "backdrop_blur", "radius": 32,
 "progressive": {"start": 0, "angle": 90, "from": 0.2, "to": 0.8}}
```

- `start` is the radius before the range. It can be larger than `radius`.
- `angle` is the direction in degrees clockwise from the right. It turns with the layer. 90 goes from top to bottom.
- `from` and `to` are fractions of the box along that direction. The radius stays the same outside them.

`motion_blur` averages the finished layer, children included, along a line. `length` is the whole distance, half on each side, and `angle` works as above. It comes after layer blur, and leaves the background alone.

SVG, PDF and static HTML turn a layer with either blur on it into an image. A progressive background blur becomes an image of what is behind the layer. Interactive HTML uses an even layer blur at the largest radius and leaves motion blur out. Pen files keep the end radius only.

## Glass

`glass` bends and frosts what is behind a layer, like a slab with rounded edges. Two settings are off until you set them, from 0 to 1.

```json
{"type": "glass", "depth": 32, "refraction": 0.8, "frost": 4, "color_split": 0.6, "light_spread": 0.5}
```

- `color_split` bends blue further than green and red less, which leaves coloured fringes along the edge. At 1 the difference is half of the bend. It needs `depth` and `refraction`, and a high `frost` hides it.
- `light_spread` widens the lit rim. At 0 it is a thin line, and at 1 it reaches across all of `depth`. It needs `light`.

Both can follow a variable. Static SVG and HTML keep them in the image of what is behind the layer. Pen files leave them out.

## Glow, bevel and soft edge

Use **Glow and edges** in the inspector, or these keys of `appearance`. A layer has at most one of each. Set a key to `null` to remove it.

```json
{"appearance": {
  "outer_glow": {"color": "#7CB7FF", "blur": 24, "spread": 0, "opacity": 0.8, "blend": "screen"},
  "bevel": {"depth": 8, "light": 0.6, "angle": 225, "highlight": "#FFFFFF", "shade": "#000000", "sunken": false},
  "soft_edge": {"side": "bottom", "depth": 32}
}}
```

- `outer_glow` paints over drop shadows and never shows through the layer itself.
- `inner_glow` and `bevel` paint after inner shadows, under the stroke and children. On a group, an inner glow goes over its children.
- `bevel` needs an outline, so it does nothing on groups and instances. Its `angle` works like the one of glass and doesn't turn with the layer.
- `soft_edge` runs from clear at one side of the layer's box to whole at `depth`. It turns with the layer and also fades its shadows, children and background effects.

They are not part of effect styles. SVG and HTML exports turn a layer that has them into an image. A glow with a blend mode, or a soft edge over a background effect, turns the whole selection into one. Interactive HTML and Pen files leave them out.

## Screen light

One light can set the direction of shadows, rims, bevels and glass across the whole design. Nothing follows it until you say so.

1. Select layers with a shadow, inner shadow, bevel or glass.
2. Under **Screen light**, turn on the effects that should follow. The first one adds the light.
3. Change **∠**, **Height** or **Strength %**. Every layer that follows changes with it. With nothing selected, the panel shows the same settings.

**Remove screen light** gives every layer its own directions back. The layers remember that they followed.

The light is part of the document, and each layer lists what follows it.

```js
Command({ op: "set_document", patch: { design: { light: { angle: 270, height: 45, strength: 1 } } } });
Update("card", { appearance: { light: { drop_shadow: true, inner_shadow: true, bevel: true, glass: true } } });
```

The first command needs `scope: "document"`. Leave a kind out of the layer's `light` to keep its own direction.

| Setting | What it does |
| --- | --- |
| `angle` | Where the light comes from, in degrees clockwise from the right. 270 is from the top. It stays put when a layer turns or flips |
| `height` | Degrees above the design, from 10 to 80. Shadows are as long as their layers say at 45, longer below it and shorter above |
| `strength` | Multiplies the opacity of shadows and the light of bevels and glass, from 0 to 1 |

- A **drop shadow** falls away from the light. Its `x` and `y` only set how far. One without an offset stays where it is.
- An **inner shadow** makes a rim on the side towards the light. One that points up, or straight left, stays on the far side, so a light rim and its shade can both follow.
- A **bevel** and the lit rim of **glass** take the angle. `height` leaves them alone.

Layers keep the values they had, so animating `shadow.x` or a bevel's `angle` still works. While a layer follows, an animated offset only changes the length and an animated angle does nothing. The light itself can't be animated or follow a variable.

Captures, images, SVG, HTML, slides, video and prototypes show the light. Lottie draws a layer that follows it while turning as a series of images. In clickable HTML, a layer that turns while someone plays takes its shadow around with it. Pen has no shared light, so Pen files keep the directions the light gave, and warn about it.

## Colour, fade and dissolve

These change a layer's finished picture, with its shadows and children. Set `visible` to false to keep the settings without using them, or the key to `null` to remove them.

```json
{"appearance": {
  "adjust": {"exposure": 0.2, "highlights": -0.4, "warmth": 0.1},
  "fade": {"angle": 90, "start": 0.5, "end": 1},
  "dissolve": {"amount": 0.3, "size": 2, "seed": 7}
}}
```

- **Adjustments** keep transparency as it is. An exposure of 1 is two stops. Exposure and warmth work on linear light and the rest on sRGB values. Highlights and shadows leave black and white in place. They work on 8-bit colour, so detail that exposure clips is gone.
- **A fade** runs along `angle`, clockwise from the right, between opposite corners of the layer's box. The layer is whole before `start` and at `opacity` after `end`. When both are equal the edge is one pixel soft.
- **A dissolve** has square grains of `size` pixels that belong to the layer, so they move, turn and scale with it. A higher `amount` takes out more grains and never brings one back. Zoomed out, grains smaller than a pixel become even transparency.

A fade and a dissolve also cut background blur and glass. Adjustments leave the background alone. SVG, HTML and slides get an image of the layer. In clickable HTML, a layer that reacts or holds others keeps its fade within its box, and loses the other two. Pen has none of these.

## Video playback

Drop a video on the canvas, or choose one in an image fill, to add it with its first frame as the poster. Press **Alt+P** to play the page. Every video starts with the page's motion clock, loops and has no sound.

Up to four visible videos play at once, at 30 frames per second or less. Frames are at most 960 pixels on their longest side, or 480 when several videos play. Ink holds two runs of 30 frames for each and skips frames when decoding falls behind. Files can be up to 64 MB. The system decodes them, so a format that Windows or macOS can't read is refused. Linux shows posters only and can't add videos.

## 3D models

Drop a `.glb` file on the canvas, or choose **3D model** as the kind of a fill. In Blender, export with **glTF Binary (.glb)**, or [send the selection straight to Ink](blender.md). The model has no background, so the design behind it shows through, with a soft shadow where it stands.

Double-click the layer, or select it and press Enter, to turn the model on the canvas. Drag to turn it, hold Shift and drag to move it, and scroll to zoom. Each drag is one undo step. Press Esc when you are done. The Fill section has the same camera as numbers, the light and a button that fits the whole model in again. Choose **3D model** once more to replace the file and keep the camera and light.

Copies of a layer share the file, and each has a camera and light of its own.

An agent puts a model in `appearance.fills`, never in `fill`.

```js
const asset = AddImage("model/gltf-binary", base64);
Insert(ink.page, {
  kind: "rectangle", name: "Keyboard", width: 640, height: 480,
  appearance: { fills: [{ source: { type: "model", model: { asset } } }] },
});
```

This turns a model that is there already and warms its light.

```js
const [layer] = Find({ name: "Keyboard" });
const fills = Get(layer).appearance.fills;
fills[0].source.model.camera = { yaw: -30, pitch: 14, lens: 100 };
fills[0].source.model.light = { yaw: 50, pitch: 30, color: "#FFD8B0", strength: 1.3 };
Update(layer, { appearance: { fills } });
```

| Field | Meaning |
| --- | --- |
| `camera.yaw`, `camera.pitch` | Degrees around the model, from -360 to 360, and above the ground, from -89 to 89 |
| `camera.lens` | Focal length in millimeters, from 8 to 400. A longer one flattens the perspective |
| `camera.target`, `camera.distance` | The point it looks at and how far away it is, in the units of the file with y up. Leave both out to fit the whole model in |
| `camera.blur`, `camera.focus` | Depth of field from 0 to 1, and what is sharp, from the nearest point of the model at 0 to the farthest at 1 |
| `light.yaw`, `light.pitch` | Where the key light is, in the same degrees. `pitch` is from 5 to 89 |
| `light.color`, `light.strength` | Its color and strength. A strength of 1 is normal and 10 the most |
| `light.fill` | How bright the studio around the model is, up to 10 |
| `light.shadow` | How dark the shadow on the ground is, from 0 to 1 |
| `artwork` | Up to 64 layers on materials, each as `material` and `layer` |
| `poses` | Up to 16 clips, each as `clip` and `at` from 0 to 1 |

A file can be up to 64 MB with 2 million points, and has to contain its textures as PNG or JPEG. Ink draws base colors, metal, roughness and glow. The Fill section lists what a file has that Ink doesn't show, such as normal maps, glass and skeletons. Bake procedural materials in Blender before you export.

The graphics card draws the canvas, captures and exports. Without one that can, the processor draws the same picture and takes a second or more. SVG, HTML and PDF get an image of the model. An export or capture fails with the reason when a model can't be drawn. Pen has no 3D models, so a Pen copy leaves them out. Older versions of Ink can't open a design that has one.

### Put a layer on a model

Under **Artwork** in the Fill section, choose **Cover a material** and then a material of the model, such as a screen or a label. Click a frame or another layer on the canvas or in Layers. The model shows it with the light and shadow of the material, and follows every edit to it, also from another page.

The layer is stretched over the whole UV map of the material, so give the frame the proportions of the surface. Clear parts of the layer show the material below. A material needs a UV map to be in the list. In Blender, unwrap the surface and give it a material of its own.

Copies of the layer with the model start with the same artwork, and you can change it for each. Sending the model from Blender again keeps it, even when a material was renamed. If the layer is deleted, the material looks as it does in the file, and undo brings the artwork back. A layer can't go on a model that is inside it.

An agent reads the materials with `Materials` and sets `artwork` in the model.

```js
const [layer] = Find({ name: "Phone" });
const fills = Get(layer).appearance.fills;
const model = fills[0].source.model;
const screen = Materials(model.asset).find(m => m.mapped && m.name === "Screen");
model.artwork = [{ material: screen.material, layer: "home-screen" }];
Update(layer, { appearance: { fills } });
```

### Play a clip

A model can bring movements with it, such as a key that goes down or a case that comes apart. Under **Clips** in the Fill section, choose **Add a clip** and set how far into it the model is. That is how it looks at rest, in captures and in still exports.

Press the play button beside a clip to put it on the [timeline](motion.md#timeline) with the length it has in the file. There you can change its keys, speed and repeats like those of any other animation, and export a video. The camera, lens, blur, focus and light of a model are properties to animate too, so a turn around the model needs no clip. Zoom with the wheel once to be able to animate the distance.

Ink plays clips that move, turn or scale whole objects. It leaves out skeletons and shape keys. Where two clips move the same object, the later one in the list does. The camera fits the model as it is in the file, so zoom out when a clip takes parts further.

```js
const [layer] = Find({ name: "Keyboard" });
const fills = Get(layer).appearance.fills;
const [clip] = Clips(fills[0].source.model.asset);
fills[0].source.model.poses = [{ clip: clip.clip, at: 0 }];
Update(layer, { appearance: { fills } });
Update(layer, { design: { motion: { play: { ms: clip.ms, repeat: "forever", direction: "alternate", tracks: [
  { property: `appearance.fills.0.source.model.poses.${clip.clip}.at`, keys: [{ at: 0, value: 0 }, { at: 1, value: 1 }] },
] } } } });
```

## Shader previews

Paste a fragment into the template string in this Code Mode example. Press **Alt+P** to play or pause the page.

```js
const code = `void mainImage(out vec4 color, in vec2 point) {
    vec2 uv = point / iResolution.xy;
    float glow = 0.5 + 0.5 * cos(iTime + 6.28 * uv.x);
    color = vec4(mix(tint, vec3(0.1, 0.7, 0.9), glow), 1.0);
}`
const pen = { type: "shader", code, uniforms: { tint: [0.24, 0.08, 0.52] } }
Insert(ink.page, {
    kind: "rectangle", width: 320, height: 180,
    appearance: { fills: [{ source: { type: "shader", shader: { pen } } }] }
})
```

For an effect, put `{ kind: { type: "shader", pen } }` in `appearance.effects`. A fill can read earlier paints. An effect can also read the children. The shader result is composited over the existing picture. Reading the layer or backdrop isolates the layer before blending. Texture reads clamp to the available pixels, so displacements across a tile boundary can show seams.

| Fragment input | Meaning |
| --- | --- |
| `iResolution.xy`, `uResolution` | Layer size in document units |
| `gl_FragCoord.xy`, `vUv` | Position from the bottom left, in document units or normalized to 0–1 |
| `iTime`, `uTime` | Playback time in seconds, zero at rest |
| `iMouse.xy`, `uPointer` | Canvas pointer in layer units during playback, zero for captures |
| `uEdge` | Distance inside the outline in layer units. Exact on circles and boxes with a uniform corner radius, approximate on other paths |
| `uLayer`, `uBackdrop` | Picture so far and the background before this layer |
| `iChannel0` through `iChannel3` | Extra images in list order |

Select **Shader** in the paint or effect menu, then **Paste GLSL**. The inspector reads up to 64 declared settings. A float or integer gets a slider, a boolean gets a switch, a vec2 gets a point on the canvas, and vec3 or vec4 gets a colour picker. Use a comment such as `/** @label Strength @default 0.5 @min 0 @max 1 @step 0.01 */` before a uniform. Use `@type switch` for a float that takes 0 or 1. Point coordinates are fractions measured from the bottom left. Type them as **X** and **Y**, or drag the point on the canvas. Use the link button beside a setting to follow a [variable](design-systems.md#binding-a-property). Choose **Mask…** for an alpha image. Select the corresponding channel button to supply an image.

Ink supports a subset of GLSL. Use `main` with `gl_FragColor` or `mainImage` with an output argument. Helper functions, bounded for loops, branches, early return, constants, simple defines, vectors, mat2, swizzles, common math functions, textureSize, texture and texture2D are supported. Uniform values can be numbers, arrays of up to four numbers or objects with a `value` field.

On Windows, Ink can draw linked Pen shaders that use sine-based noise through Direct3D 11. These shaders can read up to four image inputs. Shaders that read the canvas, backdrop or edge field use the software renderer. Ink also uses software if the graphics card is unavailable, the draw exceeds its limits or the driver takes too long. Fine grain can look different across devices because a tiny change in the sine calculation can move a grain.

### Cost and lighter versions

Unfold a shader fill, stroke or effect on one layer to see what it costs. This works for the built-in presets and for your own GLSL.

- **Estimate** comes from the compiled code, so it is the same on every computer. **Low** takes up to a quarter of the work a canvas tile has room for and **Medium** up to all of it. **High** takes more, so Ink already draws the shader more coarsely on large areas. Hover over the row for the units per pixel.
- **Measured** is the processor time your computer needs to draw the whole layer once at 100%, going by the draws so far. Several threads can share that time, so a frame can take less. It starts over when you change the shader.

Neither counts what the rest of the layer costs, such as blurs, glass and shadows, or the distance field behind `uEdge`.

Choose a **Detail** when a shader is too slow. **Balanced** works out about 1/4 of the pixels and **Light** about 1/16, on top of what Ink leaves out by itself. Ink blends between the results. Soft shaders such as Aurora and Clouds change little. Fine patterns such as Dither, Halftone and Film grain, and text under an effect, get visibly softer. Tiny layers save less, because the results reach just past each edge.

New and existing shaders use **Full**, and Ink never changes the setting itself. It is saved with the design and applies to everyone who opens it and to exports. Changing the preset or pasting other GLSL keeps it. Files for Pen don't have it. A file with a lighter shader needs this version of Ink or a later one.

In Code Mode, `list_shader_costs` reads the same numbers. `measure: true` draws the layer first. This program makes every costly shader of a layer lighter:

```js
const id = "LAYER";
const costly = Call("list_shader_costs", { node_id: id }).shaders
  .filter(shader => shader.cost?.estimate.level === "high");
const appearance = Get(id).appearance;
for (const { path } of costly) {
  const keys = path.split(".").slice(1);
  keys.reduce((at, key) => at[key], appearance).detail = "balanced";
}
const { fills, effects, stroke } = appearance;
Update(id, { appearance: { fills, effects, stroke: { paints: stroke.paints } } });
```

Each entry has `path`, `name` for a preset, `visible`, `detail`, `cost.estimate`, `cost.measured` and `details` with the estimate for all three. `canvas_step` is how many pixels along each side share one result on the canvas at 100%. `cost.measured` is `null` until something has drawn the shader.

### Write a shader with an agent

1. Select one layer and choose **Shader** for a fill, stroke or effect.
2. Choose **Write in Chat…**. Ink tags the layer in your message and adds the [ink-shader](../skills/ink-shader/SKILL.md) skill. Nothing is sent yet.
3. Describe the look, or paste or drop a reference image, and send. Use **Ask to edit** so the agent can propose the change.
4. Choose **Review** on the proposal. **Over time** shows the shader on its layer at several moments, with anything Ink noticed under it. Then choose **Accept** or **Reject**. The settings appear in the inspector after you accept.

Images need a [provider and model that accept them](agents.md#canvas-tools). When Ink can’t preview a shader, the inspector shows the first problem with its line, and the button becomes **Fix in Chat…**.

External harnesses use the same skill with `read_skill({ skill: "ink:ink-shader" })`. In Code Mode, check a draft with `Call`:

```js
return Call("check_shader", { code, preview: { width: 320, height: 180, at_ms: [0, 1500] } });
```

To use a shader in an app or website, export it as [code](export.md#effects-as-code).

The result has `ok`. If it is false, `error` has `message`, `line` and `source`. Otherwise you get `controls`, `reads`, `animated`, `work_per_pixel`, `cost`, `details` and a `shader` to put in a fill as `{ source: { type: "shader", shader } }` or in an effect as `{ kind: { type: "shader", ...shader } }`. A preview can be up to 1,024 pixels on each side at up to 8 moments. It draws the shader alone, so `uLayer` and `uBackdrop` are empty. With a preview, `cost.measured` is the time those pictures took. Pass `detail` to try a [lighter version](#cost-and-lighter-versions). Ink sends nothing over the network for a check.

To see it where it will be used, give a layer instead:

```js
const { patch, ...seen } = Call("check_shader", { code, layer: { node_id, fill: 2, at_ms: [0, 500, 1500, 3000] } });
return seen;
```

`layer` takes one of `fill`, `stroke` and `effect`, counted from the back with the layer's own fill, stroke color or shadow first. The result has one contact sheet of the layer and the page around it, first without the shader and then at each moment. `patch` replaces `shader` in the result, and `Update(node_id, patch)` commits what the sheet shows. `proof` has measurements of the same pixels and `findings`:

| Finding | Reported when |
| --- | --- |
| `broken` | Ink can’t run a shader in a proposal |
| `unseen` | Less than 0.1% of the layer changes at every moment |
| `blank` | That is so at some moments only |
| `still` | The code reads the time, but no pixel moves between the moments |
| `flat` | At least 80% of the changed pixels have the same color in every moment where it shows |
| `clipped` | At least three quarters of the changed pixels are pure black or white |

The numbers describe pixels, not taste. They do not measure text contrast, and a movement that returns to the same place at each moment counts as still. The pointer stays at 0,0. Give the component, not a layer inside an instance. Layers in front are drawn, so a covered shader is `unseen`.

An imported shader can store its local GLSL in `linked_code` and its named sampler bindings in `image_uniforms`, in the same order as `images`. Pen annotations such as `@resolution`, `@time`, `@mouse`, `@content`, `@sdf` and `@default` supply inputs and defaults. Linked shaders use premultiplied colours. Linked fills draw over the earlier paints even when they sample those paints. A linked effect reading layer content replaces the content with its result in normal mode without a mask. Hex colours can supply three or four components. A comparison can select a value or a single assignment. Constant comparisons can select a block during compilation.

Previews are limited to 16 KiB of ASCII source, 2,048 tokens, 24 expression levels, 8 nested calls, 256 iterations per loop, 65,536 token reads and 8,192 instructions. Ink compiles up to 1,024 distinct combinations of source, uniforms and sampler bindings per scene, with a 64 MiB limit on compiled instruction storage. Repeated instances share the result, including across edits and animation frames. The renderer reduces sample density on large areas and limits the total work per tile or capture. Unbounded loops, recursive calls beyond the depth limit, unsupported syntax, missing channels or exhausted budgets use the saved still when possible. Otherwise the shader contributes no pixels. Ink preserves the source either way. Static SVG and HTML flatten the selection to keep the appearance. Interactive HTML uses saved stills.

## On the canvas

| Paint | Handles |
| --- | --- |
| Gradient | Drag the ends to move, turn and stretch. Drag just past the square end to turn only. Shift snaps to 15°. Press the line to add a stop, and drag a swatch to move one. |
| Mesh | Drag points and their curve handles. Alt moves one handle without its opposite. Double-click a point to make it smooth or straight. |
| Image | Drag to move the picture and drag a corner to scale it. Alt lets the picture leave the box uncovered. |
| 3D model | Double-click the layer, then drag to turn, Shift-drag to move and scroll to zoom |

Unfolding a gradient or mesh in the inspector shows its handles. Escape, or a press anywhere else, puts them away.

The eyedropper in the color popover reads any pixel on the screen. Click to pick, or press Escape or the right button to cancel.

## Linked images

The document keeps a copy of the pixels, so it opens and exports offline. During [Pen import](pen.md#pen-files), Ink asks before downloading linked web images. To refresh a saved copy, use the update button on a paint or **Update linked images**.

- File links are relative to the design file. The design has to be saved, and the image has to be on the same drive.
- A link that leaves the design's folder, or passes through a symbolic link or junction, is named in a confirmation before it is read.
- **Update linked images** also asks before it contacts a web address. Loading a typed address, or updating the one shown on a paint, does not ask again.
- Web images are limited to 32 MB and files to 64 MB. PNG, JPEG and WebP work.
- If a file is missing, damaged or only partly written, a refresh reports it and keeps the copy.
- File links are not rewritten when the design is saved in another folder.

### Changed files

While a saved design is on screen, Ink checks its linked files every few seconds. When a file differs from the copy, a message names it and offers **Refresh**, and the paint in the inspector says **Linked image changed**. The copy changes only when you refresh, as one undo step. Dismissing the message hides it until the file is saved again.

These links are not checked by themselves, but you can still update them:

- Web addresses, and links that leave the design's folder or pass through a symbolic link or junction
- Any link of a design on a network drive or, on macOS, on any disk under `/Volumes`
- Files that OneDrive, iCloud or a similar service keeps online only

## Limits

- Background effects need a shape, so they do nothing on groups and instances themselves.
- A shadow of an image, a mesh, a 3D model or an unfilled layer follows its pixels and ignores spread.
- Glass uses the shape's distance field at pixel resolution. Its look can shift slightly between zoom levels.
- Blurs reach at most 512 pixels past the edge of the view when they pick up what is behind a layer.
