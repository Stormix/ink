// @@title@@. Exported from Ink for SwiftUI.
// Add @@type@@Effect.metal to the same target.
import SwiftUI

/// What can change, with the values from the design. Colors run from 0 to 1.
@available(iOS 17, macOS 14, tvOS 17, *)
public struct @@type@@Settings: Equatable, Sendable {
@@fields@@
    public init() {}
}

@available(iOS 17, macOS 14, tvOS 17, *)
private struct @@type@@Look: Sendable {
//#if backdrop
    var backdrop: Image
//#end
    var settings: @@type@@Settings
    var seconds: Double
//#if outline
    var corner: Double
//#end
//#if pointer
    var pointer: CGPoint?
//#end

    func shader(_ size: CGSize) -> Shader {
//#if pointer
        // Zero for both means that there is no pointer.
        let at = pointer.map { CGPoint(x: $0.x, y: size.height - $0.y) } ?? .zero
//#end
        return Shader(
            function: ShaderFunction(library: .default, name: "@@function@@"),
            arguments: [
                .float2(size.width, size.height),
//#if backdrop
                .image(backdrop),
//#end
//#if outline
                .float(corner),
//#end
//#if time
                .float(seconds),
//#end
//#if pointer
                .float2(at.x, at.y),
//#end
@@values@@            ]
        )
    }
}

//#if layer
/// Changes the view it is applied to.
@available(iOS 17, macOS 14, tvOS 17, *)
public struct @@type@@Effect: ViewModifier {
//#else
/// Fills the space it gets.
@available(iOS 17, macOS 14, tvOS 17, *)
public struct @@type@@Effect: View {
//#end
//#if backdrop
    public var backdrop: Image
//#end
    public var settings: @@type@@Settings
    /// Seconds to show instead of playing.
    public var time: Double?
    /// Shows the first moment.
    public var paused: Bool
//#if outline
    /// Radius of the rounded corners.
    public var corner: Double
//#end
//#if pointer
    /// Where the finger is, from the top left of the view.
    public var pointer: CGPoint?
//#end
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var start = Date.now

    public init(
//#if backdrop
        backdrop: Image = Image(systemName: "photo"),
//#end
        settings: @@type@@Settings = .init(),
        time: Double? = nil,
//#if outline
        corner: Double = @@corner@@,
//#end
//#if pointer
        pointer: CGPoint? = nil,
//#end
        paused: Bool = false
    ) {
//#if backdrop
        self.backdrop = backdrop
//#end
        self.settings = settings
        self.time = time
//#if outline
        self.corner = corner
//#end
//#if pointer
        self.pointer = pointer
//#end
        self.paused = paused
    }

    private var still: Bool { paused || reduceMotion || time != nil || !@@moves@@ }

    private func look(at date: Date) -> @@type@@Look {
        @@type@@Look(
//#if backdrop
            backdrop: backdrop,
//#end
            settings: settings,
//#if outline
            seconds: time ?? (still ? 0 : date.timeIntervalSince(start)),
//#if pointer
            corner: corner,
            pointer: pointer
//#else
            corner: corner
//#end
//#else
//#if pointer
            seconds: time ?? (still ? 0 : date.timeIntervalSince(start)),
            pointer: pointer
//#else
            seconds: time ?? (still ? 0 : date.timeIntervalSince(start))
//#end
//#end
        )
    }

//#if layer
    public func body(content: Content) -> some View {
        TimelineView(.animation(paused: still)) { context in
            let now = look(at: context.date)
            content.visualEffect { content, proxy in
                content.layerEffect(now.shader(proxy.size), maxSampleOffset: proxy.size)
            }
        }
    }
}

@available(iOS 17, macOS 14, tvOS 17, *)
extension View {
    public func @@variable@@Effect(_ settings: @@type@@Settings = .init()) -> some View {
        modifier(@@type@@Effect(settings: settings))
    }
}

@available(iOS 17, macOS 14, tvOS 17, *)
#Preview {
    Text("Ink")
        .font(.system(size: 80, weight: .bold))
        .frame(width: @@width@@, height: @@height@@)
        .background(.orange.gradient)
        .modifier(@@type@@Effect())
}
//#else
    public var body: some View {
        TimelineView(.animation(paused: still)) { context in
            let now = look(at: context.date)
            Rectangle().visualEffect { content, proxy in
                content.colorEffect(now.shader(proxy.size))
            }
        }
        .accessibilityHidden(true)
    }
}

@available(iOS 17, macOS 14, tvOS 17, *)
#Preview {
    @@type@@Effect().frame(width: @@width@@, height: @@height@@)
}
//#end
