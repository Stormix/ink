# @@heading@@

Exported from Ink. Every version runs the same arithmetic and takes the same settings.

| Folder | Needs | Start with |
| --- | --- | --- |
//#if web
| `web` | WebGL 2 | Open `index.html`, or import `createEffect` from `effect.js` |
//#end
//#if react_native
| `react-native` | React Native Skia and Reanimated | `<@@type@@Effect width={@@width@@} height={@@height@@} />` |
//#end
//#if swiftui
| `swiftui` | iOS 17, macOS 14 or tvOS 17 | Add both files to one target and use `@@swift@@` |
//#end
//#if android
| `android` | Android 13 | Open the folder in Android Studio and run it, or copy `@@type@@Effect.kt` |
//#end

- **Size** is in CSS pixels, points or dp. It started at @@width@@ × @@height@@ and follows the element.
- **Time** is in seconds. Set it to hold one moment, for example to compare two platforms.
- **Less motion** is respected. The effect then shows its first moment.
//#if pointer
- **The pointer** is measured from the top left. Without one the effect uses its resting position.
//#end
//#if outline
- **The outline** is a box with one corner radius, @@corner@@ in the design.
//#end
//#if backdrop
- **Backdrop** is the part of the background under the effect. Supply a crop with the same bounds as the layer. The effect does not capture the screen.
- Web uses the `backdrop` option or `setBackdrop(image)`. Android uses the `backdrop` bitmap. SwiftUI takes `backdrop: Image`. React Native Skia takes a `backdrop` SkImage.
//#if layer
- **Content** is the separate foreground. On React Native Skia pass the `content` SkImage. On the web pass a `content` image, video or canvas. Android and SwiftUI render the foreground view.
//#end
//#else
//#if layer
- **Content** is what the effect changes. On the web, pass an image, canvas or video, because a page can’t read its own HTML. In React Native, use Skia elements.
//#end

//#end
@@settings@@@@notes@@
