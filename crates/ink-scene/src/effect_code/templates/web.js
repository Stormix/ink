// @@title@@. Exported from Ink for WebGL 2. It has no dependencies.

const VERTEX = `#version 300 es
void main() {
    vec2 at = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4.0 - 1.0;
    gl_Position = vec4(at, 0.0, 1.0);
}`;

const FRAGMENT = `@@shader@@`;

/** What can change, with the values from the design. Colors run from 0 to 1. */
export const controls = @@controls@@;

const lanes = (value, count) => {
  if (typeof value === "string") {
    const hex = value.replace("#", "").padEnd(8, "f");
    return Array.from({ length: count }, (_, i) => parseInt(hex.slice(i * 2, i * 2 + 2), 16) / 255);
  }
  return [value].flat().map(Number);
};

/**
 * Draws the effect in a canvas, at the size the canvas has on the page.
 *
 * Options
 * - values: settings by name, such as { @@example@@ }
 * - time: seconds to show instead of playing
 * - paused: starts without playing
 * - ignoreReducedMotion: plays even when the user asked for less motion
//#if backdrop
 * - backdrop: an image, canvas or video behind the layer
//#end
 * - maxPixelRatio: limits the resolution on dense screens, 2 by default
//#if outline
 * - corner: radius of the rounded corners in CSS pixels
//#end
//#if layer
 * - content: the picture the effect changes, as an image, canvas or video
//#end
 */
export function createEffect(canvas, options = {}) {
  const gl = canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false });
  if (!gl) throw new Error("This browser can’t draw the effect, because it has no WebGL 2");

  const values = {};
  for (const [name, control] of Object.entries(controls)) values[name] = control.value;
  const less = matchMedia("(prefers-reduced-motion: reduce)");
  const ratio = options.maxPixelRatio ?? 2;
//#if outline
  let corner = options.corner ?? @@corner@@;
//#end
//#if pointer
  // Zero for both means that there is no pointer.
  let pointer = [0, 0];
//#end
//#if layer
  let content = options.content ?? null;
  let texture;
//#end
//#if backdrop
  let backdrop = options.backdrop ?? null;
  let background;
//#end
//#if pictures
  let stale = true;
//#end
  let playing = options.time === undefined && !options.paused;
  let seconds = options.time ?? 0;
  let before;
  let frame = 0;
  let program;
  let places;

  function compile(kind, source) {
    const shader = gl.createShader(kind);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
    return shader;
  }

  function build() {
    program = gl.createProgram();
    const shaders = [compile(gl.VERTEX_SHADER, VERTEX), compile(gl.FRAGMENT_SHADER, FRAGMENT)];
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) {
      const why = shaders.map((shader) => gl.getShaderInfoLog(shader)).join("\n");
      throw new Error(`The effect didn’t compile. ${why || gl.getProgramInfoLog(program)}`);
    }
    shaders.forEach((shader) => gl.deleteShader(shader));
    places = new Proxy({}, { get: (known, name) => (known[name] ??= gl.getUniformLocation(program, name)) });
//#if layer
    texture = gl.createTexture();
//#end
//#if backdrop
    background = gl.createTexture();
//#end
//#if pictures
    stale = true;
//#end
  }

//#if pictures
  function upload(unit, texture, content) {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, texture);
    const video = typeof HTMLVideoElement !== "undefined" && content instanceof HTMLVideoElement;
    if (!stale && !video) return;
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    const ready = content && (!video || content.readyState >= 2);
    if (ready) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, content);
    else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
    for (const side of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, side, gl.CLAMP_TO_EDGE);
    for (const size of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, size, gl.LINEAR);
  }

//#end
  function draw() {
    const [width, height] = [canvas.clientWidth, canvas.clientHeight];
    if (!width || !height || gl.isContextLost()) return;
    const scale = Math.min(devicePixelRatio || 1, ratio);
    const [w, h] = [Math.max(1, Math.round(width * scale)), Math.max(1, Math.round(height * scale))];
    if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
    gl.viewport(0, 0, w, h);
    gl.useProgram(program);
//#if layer
    upload(0, texture, content);
    gl.uniform1i(places.ink_content, 0);
//#end
//#if backdrop
    upload(1, background, backdrop);
    gl.uniform1i(places.ink_background, 1);
//#end
//#if pictures
    stale = false;
//#end
    gl.uniform2f(places.ink_size, width, height);
    gl.uniform2f(places.ink_pixels, w, h);
//#if outline
    gl.uniform1f(places.ink_corner, corner);
//#end
//#if time
    gl.uniform1f(places.ink_time, seconds);
//#end
//#if pointer
    gl.uniform2f(places.ink_pointer, ...pointer);
//#end
    for (const [name, control] of Object.entries(controls)) {
      gl[`uniform${control.lanes}fv`](places[control.uniform], lanes(values[name], control.lanes));
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  const moves = () => @@moves@@ && playing && (options.ignoreReducedMotion || !less.matches);

  function tick(now) {
    frame = 0;
    if (moves()) {
      if (before !== undefined) seconds += (now - before) / 1000;
      before = now;
      request();
    } else {
      before = undefined;
    }
    draw();
  }

  function request() {
    frame ||= requestAnimationFrame(tick);
  }

//#if pointer
  function follow(event) {
    const box = canvas.getBoundingClientRect();
    pointer = [event.clientX - box.left, box.bottom - event.clientY];
    request();
  }

  function leave() {
    pointer = [0, 0];
    request();
  }

//#end
  function restore() {
    build();
    request();
  }

  const lost = (event) => event.preventDefault();
  const resized = new ResizeObserver(request);
  build();
  resized.observe(canvas);
  less.addEventListener("change", request);
  canvas.addEventListener("webglcontextlost", lost);
  canvas.addEventListener("webglcontextrestored", restore);
//#if pointer
  canvas.addEventListener("pointermove", follow);
  canvas.addEventListener("pointerdown", follow);
  canvas.addEventListener("pointerleave", leave);
//#end
  draw();
  request();

  return {
    /** Changes settings by name. Colors can be lists or codes such as "#3DF5A6". */
    set(next) {
      for (const name of Object.keys(next)) {
        if (!(name in controls)) throw new Error(`The effect has no setting “${name}”`);
      }
      Object.assign(values, next);
      request();
    },
//#if backdrop
    setBackdrop(next) {
      backdrop = next;
      stale = true;
      request();
    },
//#end
//#if layer
    /** Call it again after a canvas used as content was redrawn. */
    setContent(next) {
      content = next;
      stale = true;
      request();
    },
//#end
//#if outline
    setCorner(next) {
      corner = next;
      request();
    },
//#end
    play() {
      playing = true;
      request();
    },
    pause() {
      playing = false;
    },
    /** Stops at a moment, in seconds. */
    seek(next) {
      playing = false;
      seconds = next;
      draw();
    },
    destroy() {
      cancelAnimationFrame(frame);
      resized.disconnect();
      less.removeEventListener("change", request);
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", restore);
//#if pointer
      canvas.removeEventListener("pointermove", follow);
      canvas.removeEventListener("pointerdown", follow);
      canvas.removeEventListener("pointerleave", leave);
//#end
      gl.deleteProgram(program);
//#if layer
      gl.deleteTexture(texture);
//#end
//#if backdrop
      gl.deleteTexture(background);
//#end
    },
  };
}
