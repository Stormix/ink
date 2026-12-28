#version 300 es
precision highp float;

uniform vec2 ink_size;
uniform vec2 ink_pixels;
//#if outline
uniform float ink_corner;
//#end
//#if time
uniform float ink_time;
//#end
//#if pointer
uniform vec2 ink_pointer;
//#end
//#if layer
uniform sampler2D ink_content;
//#end
//#if backdrop
uniform sampler2D ink_background;
//#end
@@uniforms@@
out vec4 ink_output;

//#if layer
vec4 ink_layer(vec2 uv) {
    vec2 rim = 0.5 / vec2(textureSize(ink_content, 0));
    vec4 found = texture(ink_content, clamp(uv, rim, 1.0 - rim));
    @@sampled@@
}

//#end
//#if backdrop
vec4 ink_backdrop(vec2 uv) {
    vec4 found = texture(ink_background, clamp(uv, 0.0, 1.0));
    return found.a > 0.0 ? vec4(found.rgb / found.a, found.a) : vec4(0.0);
}

//#end
@@helpers@@
void main() {
    vec2 ink_point = gl_FragCoord.xy / ink_pixels * ink_size;
@@body@@
    ink_output = ink_color;
}
