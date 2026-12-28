---
name: ink-shader
description: Write an animated or still GLSL shader for a fill, stroke or effect in Ink from a description or a reference image, check it, preview it and apply it. Also repairs a shader Ink cannot preview.
---

# Shaders for Ink

Ink runs a subset of GLSL on the CPU. Write original code. Do not copy a published shader or a preset from another tool.

## 1. Find the target

Read the layer with `Get(id)` and `capture` it. Note its size, what is in front of it and which paint or effect the user means. When a message says fill 2 or effect 1, count from the back. The layer's own `fill`, `stroke` or `shadow` is number 1 when it has one, and the lists in `appearance` follow it.

Use a **fill** for a picture inside the shape. Use an **effect** to change what the layer already shows. Ask only when the request fits neither.

From an image, write down what makes it recognizable before you code: three to five colors as hex values, the large shapes and where they sit, the direction of light, the grain and the edges. Build those from gradients, distances and noise. The aim is the same look, not a trace. If the user needs the exact picture, suggest an image fill.

## 2. Write it

```glsl
precision highp float;
/** @label Speed @default 0.3 @min 0 @max 2 @step 0.05 */
uniform float speed;
/** @label Base @default #14213D */
uniform vec3 base;
/** @label Glow @default #F2A65A */
uniform vec3 glow;
/** @label Center @default 0.5,0.4 */
uniform vec2 center;

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(41.3, 289.1))) * 24634.6);
}

float noise(vec2 p) {
    vec2 cell = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float low = mix(hash(cell), hash(cell + vec2(1.0, 0.0)), f.x);
    float high = mix(hash(cell + vec2(0.0, 1.0)), hash(cell + vec2(1.0, 1.0)), f.x);
    return mix(low, high, f.y);
}

void mainImage(out vec4 color, in vec2 point) {
    vec2 uv = point / iResolution.xy;
    vec2 p = (point - center * iResolution.xy) / min(iResolution.x, iResolution.y);
    float drift = noise(p * 3.0 + vec2(iTime * speed, 0.0));
    float light = 1.0 - smoothstep(0.0, 0.9, length(p) + 0.3 * drift);
    color = vec4(mix(base, glow, light), 1.0);
}
```

- `uv` starts at the bottom left. Divide by the shorter side to keep circles round.
- `iTime` is 0 at rest, so the first moment must look finished. For a loop, use whole turns of `sin` and `cos`.
- Inputs: `iResolution`, `iTime`, `iMouse`, `uEdge` (distance inside the outline), `uLayer` (the picture so far), `uBackdrop` (behind the layer) and `iChannel0` to `iChannel3`.
- Give each thing the user may adjust a `uniform` with a `/** */` comment, four to eight in all. Ink makes a slider from `float` or `int`, a color from `vec3` or `vec4`, a canvas point from `vec2` and a switch from `bool` or `@type switch`.
- Available: helper functions, `for` loops with a fixed limit, `if`, `? :`, `mat2`, swizzles and the common math functions.
- Missing: `while`, `discard`, arrays, structs, `mat3`, `mat4`, `#if`, macros with arguments and functions with the same name.
- Limits: 16 KiB, 256 turns for each loop, 8,192 steps after loops are unrolled. Start with at most four layers of noise.

An effect usually reads the layer. This one bends it:

```glsl
/** @label Bend @default 0.02 @min 0 @max 0.1 @step 0.005 */
uniform float bend;
void mainImage(out vec4 color, in vec2 point) {
    vec2 uv = point / iResolution.xy;
    uv.x += bend * sin(uv.y * 20.0 + iTime);
    color = texture(uLayer, uv);
}
```

## 3. Try it on the layer

`check_shader` with `layer` draws the shader on the real layer, over what is behind it, at several moments. Nothing in the design changes. Send this with `dry_run: true`:

```js
const code = `…`;
const { patch, ...seen } = Call("check_shader", { code, layer: { node_id: "LAYER", fill: 2, at_ms: [0, 500, 1500, 3000] } });
return seen;
```

Give one of `fill`, `stroke` and `effect`, with the number from step 1. One past the last adds an entry. The number 1 replaces the layer's own fill, stroke color or shadow when it has one. For a loop, choose moments inside one turn.

When `cost.estimate.level` is `high`, Ink draws the shader at a lower resolution on large areas. First try fewer layers of noise and fewer texture reads.

When `ok` is false, `error` has the message, line and source. Fix that line and check again. Each check reports the first problem only.

You get one contact sheet. The first picture is the layer without the shader, then one for each moment. `proof` measures the same pixels:

| Field | Meaning |
| --- | --- |
| `findings` | Problems to fix or explain, listed below. Empty is good, but does not mean that it looks right. |
| `moments[].changed` | The share of the layer that looks different without the shader, from 0 to 1. |
| `moments[].moved` | The share that moved since the moment before, where the background stood still. |
| `moments[].light` | The darkest, average and lightest of the changed pixels. |

| Finding | Usual fix |
| --- | --- |
| `unseen` | Check the number, the opacity, what covers it and the alpha you return. |
| `blank` | At 0 ms, make the first moment look finished, because exports use it as the still. Later on, check a fade or an edge that leaves the layer. |
| `still` | Raise the speed or the contrast of what moves, or choose moments that are not whole turns apart. |
| `flat` | Check that coordinates are divided by `iResolution`. |
| `clipped` | Lower the brightness or widen a `smoothstep`. |

## 4. Look, correct, look again

1. Look at the sheet. Compare it with the description or reference: colors first, then the large shapes, then motion. Check that text over the layer stays readable at every moment.
2. Write down what is wrong, change that and check again with the same `layer`. Two or three rounds are usual. Stop when the sheet matches and `findings` is empty, or when you can say why a finding is intended.
3. A lower `work_per_pixel` plays more smoothly. On a large layer, Ink draws an expensive shader at a lower resolution.

Some chats return no pictures. Then use the measurements and say that you have not seen the result.

## 5. Show it, then apply

Commit exactly what you looked at. Send the final code once more with a label and without `dry_run`:

```js
const id = "LAYER", code = `…`;
const made = Call("check_shader", { code, layer: { node_id: id, fill: 2 } });
if (!made.ok) throw new Error(`Line ${made.error.line}: ${made.error.message}`);
Update(id, made.patch);
return made.proof.findings;
```

`patch` keeps the other entries in order, and the mask, opacity and blending of the shader it replaces. An old `fallback` is dropped, because it shows the previous look. To change only a setting, keep the code and pass `uniforms`.

Keep `detail` as it is, unless the user wants a lighter version for slow devices. `Call("list_shader_costs", { node_id: id, measure: true })` has the estimate for `full`, `balanced` and `light` in `details`, and the time on this computer in `cost.measured`. Say which of the two you quote. Set `detail` beside `pen`, then `capture` the layer, because fine patterns and text under an effect get softer.

- In a chat with **Ask to edit**, this proposes the edit. The user sees the frames and findings in **Review** and accepts or rejects it. If `proposal.shader.findings` has something you did not intend, say so.
- In another harness, the edit goes straight into the design. Show the user the sheet or describe it first, unless they already asked you to apply it.
- With review access, use `dry_run` and describe the result.

After the edit is in the design, `capture` the layer with `at_ms: [0, 1500, 3000]`. Check that text over it stays readable at every moment. Finish by naming the settings the user can adjust and say that Alt+P plays the page.

## 6. Hand it to a developer

`export_effect` turns the shader into code for the web, React Native Skia, SwiftUI and Android, with its settings, size and time as parameters. Name the layer, or a preset with `preset: "aurora"`.

```js
return Call("export_effect", { node_id: "LAYER", output: "check" });
```

When `ok` is false, tell the user what `problems` says. A shader that reads `uBackdrop` or `iChannel0` to `iChannel3`, or has a mask, can't be exported. Otherwise ask for `output: "files"` with one of `targets` and write the files into the project, or leave `output` out to attach a zip. Pass on the `warnings`.

To keep a shader portable, avoid noise from `fract(sin(x) * 43758.5)`, whose grain differs between graphics processors, and give each loop a fixed number of turns.
