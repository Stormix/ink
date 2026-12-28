// @@title@@. Exported from Ink for SwiftUI.
#include <metal_stdlib>
#include <SwiftUI/SwiftUI_Metal.h>
using namespace metal;

//#if layer
static float4 ink_layer(SwiftUI::Layer layer, float2 ink_size, float2 uv) {
    float2 at = float2(uv.x, 1.0 - uv.y) * ink_size;
    float4 found = float4(layer.sample(clamp(at, float2(0.5), ink_size - 0.5)));
    @@sampled@@
}

//#end
//#if backdrop
static float4 ink_backdrop(texture2d<half> image, float2 uv) {
    constexpr sampler linearSampler(coord::normalized, address::clamp_to_edge, filter::linear);
    float4 found = float4(image.sample(linearSampler, float2(uv.x, 1.0 - uv.y)));
    return found.a > 0.0 ? float4(found.rgb / found.a, found.a) : float4(0.0);
}

//#end
@@helpers@@
[[ stitchable ]] half4 @@function@@(
    float2 position,
//#if layer
    SwiftUI::Layer layer,
//#else
    half4 color,
//#end
    float2 ink_size@@params@@
) {
    float2 ink_point = float2(position.x, ink_size.y - position.y);
@@body@@
//#if layer
    return half4(ink_color);
//#else
    return half4(ink_color) * color.a;
//#end
}
