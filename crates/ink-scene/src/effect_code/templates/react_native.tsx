// @@title@@. Exported from Ink for React Native Skia.
// Needs @shopify/react-native-skia and react-native-reanimated.
import type { ReactNode } from "react";
//#if backdrop
import { Canvas, Fill, ImageShader, Shader, Skia, type SkImage, useClock } from "@shopify/react-native-skia";
//#else
//#if layer
import { PixelRatio } from "react-native";
import { Canvas, Group, Paint, RuntimeShader, Skia, useClock } from "@shopify/react-native-skia";
//#else
import { Canvas, Fill, Shader, Skia, useClock } from "@shopify/react-native-skia";
//#end
//#end
import { type SharedValue, useDerivedValue, useReducedMotion } from "react-native-reanimated";

const source = Skia.RuntimeEffect.Make(`@@shader@@`);
if (!source) throw new Error("The @@name@@ effect didn’t compile");
const effect = source;

export type @@type@@Settings = {
@@fields@@};

/** The values from the design. Colors run from 0 to 1. */
export const @@variable@@Defaults: @@type@@Settings = {
@@defaults@@};

type Props = {
  width: number;
  height: number;
  settings?: Partial<@@type@@Settings>;
  /** Seconds to show instead of playing. */
  time?: number | SharedValue<number>;
  /** Shows the first moment. */
  paused?: boolean;
//#if pointer
  /** Where the finger is, from the top left. */
  pointer?: SharedValue<{ x: number; y: number } | null>;
//#end
//#if outline
  /** Radius of the rounded corners. */
  corner?: number;
//#end
  /** Describes the effect to screen readers. Without it they skip the effect. */
  accessibilityLabel?: string;
//#if backdrop
  backdrop: SkImage;
//#if layer
  content: SkImage;
//#end
  children?: ReactNode;
//#else
//#if layer
  /** Skia elements the effect changes. */
  children: ReactNode;
//#else
  /** Skia elements over the effect. */
  children?: ReactNode;
//#end
//#end
};

export function @@type@@Effect(props: Props) {
  const { width, height, time, paused = false, accessibilityLabel, children } = props;
//#if pointer
  const { pointer } = props;
//#end
//#if outline
  const { corner = @@corner@@ } = props;
//#end
  const settings = { ...@@variable@@Defaults, ...props.settings };
//#if backdrop
  const scale = 1;
  const rect = { x: 0, y: 0, width, height };
//#else
//#if layer
  const scale = PixelRatio.get();
//#else
  const scale = 1;
//#end
//#end
  const clock = useClock();
  const still = useReducedMotion() || paused;
  const uniforms = useDerivedValue(() => {
    const given = typeof time === "number" ? time : time?.value;
    const seconds = given ?? (still ? 0 : clock.value / 1000);
//#if pointer
    const at = pointer?.value;
//#end
    return {
      ink_size: [width, height],
      ink_scale: scale,
//#if outline
      ink_corner: corner,
//#end
//#if time
      ink_time: seconds,
//#end
//#if pointer
      ink_pointer: at ? [at.x, height - at.y] : [0, 0],
//#end
@@values@@    };
  });
  return (
    <Canvas
      style={{ width, height }}
      accessible={accessibilityLabel !== undefined}
      accessibilityRole="image"
      accessibilityLabel={accessibilityLabel}
      importantForAccessibility={accessibilityLabel === undefined ? "no-hide-descendants" : "yes"}
    >
//#if backdrop
      <Fill>
        <Shader source={effect} uniforms={uniforms}>
//#if layer
          <ImageShader image={props.content} rect={rect} fit="fill" />
//#end
          <ImageShader image={props.backdrop} rect={rect} fit="fill" />
        </Shader>
      </Fill>
      {children}
//#else
//#if layer
      {/* An image filter runs at one pixel for each unit, so the content is drawn larger. */}
      <Group transform={[{ scale: 1 / scale }]}>
        <Group
          transform={[{ scale }]}
          layer={
            <Paint>
              <RuntimeShader source={effect} uniforms={uniforms} />
            </Paint>
          }
        >
          {children}
        </Group>
      </Group>
//#else
      <Fill>
        <Shader source={effect} uniforms={uniforms} />
      </Fill>
      {children}
//#end
//#end
    </Canvas>
  );
}
