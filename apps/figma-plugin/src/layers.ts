import { inkId, inkKind } from "./names";

// Reports layers in the plugin API's own terms. Ink decides what to make of them, in
// crates/ink-pen/src/figma/live.rs.

function known<T>(value: T | PluginAPI["mixed"]): T | undefined {
  return value === figma.mixed ? undefined : value;
}

/** Collects the images of the layers it reads. */
export class Reader {
  readonly images = new Set<string>();

  read(node: SceneNode): object {
    return {
      ...this.own(node),
      // A boolean group arrives as its combined outline.
      ...("children" in node && node.type !== "BOOLEAN_OPERATION"
        ? { children: node.children.map((child) => this.read(child)) }
        : {}),
    };
  }

  /** A layer without what is inside it. */
  own(node: SceneNode): object {
    return {
      id: node.id,
      ink: inkId(node),
      keeps: inkKind(node),
      name: node.name,
      type: node.type,
      visible: node.visible,
      locked: node.locked,
      absoluteTransform: node.absoluteTransform,
      width: node.width,
      height: node.height,
      ...this.look(node),
      ...corners(node),
      ...outline(node),
      ...layout(node),
      ...place(node),
      ...(node.type === "TEXT" ? { text: this.text(node) } : {}),
    };
  }

  private look(node: SceneNode): object {
    return {
      ...("opacity" in node ? { opacity: node.opacity, blendMode: node.blendMode } : {}),
      ...("isMask" in node && node.isMask ? { isMask: true, maskType: node.maskType } : {}),
      ...("effects" in node ? { effects: node.effects.map(effect) } : {}),
      ...("fills" in node && node.type !== "TEXT" ? { fills: this.paints(known(node.fills)) } : {}),
      ...("strokes" in node && node.strokes.length > 0
        ? {
            strokes: this.paints(node.strokes),
            ...("strokeWeight" in node ? { strokeWeight: known(node.strokeWeight) } : {}),
            ...("strokeAlign" in node ? { strokeAlign: node.strokeAlign } : {}),
            ...("strokeJoin" in node ? { strokeJoin: known(node.strokeJoin) } : {}),
            ...("strokeCap" in node ? { strokeCap: known(node.strokeCap) } : {}),
            ...("dashPattern" in node ? { dashPattern: node.dashPattern } : {}),
            ...("strokeTopWeight" in node
              ? {
                  strokeWeights: [
                    node.strokeTopWeight,
                    node.strokeRightWeight,
                    node.strokeBottomWeight,
                    node.strokeLeftWeight,
                  ],
                }
              : {}),
          }
        : {}),
    };
  }

  private paints(paints: readonly Paint[] | undefined): object[] {
    return (paints ?? []).map((paint) => {
      const shared = {
        type: paint.type,
        visible: paint.visible,
        opacity: paint.opacity,
        blendMode: paint.blendMode,
      };
      switch (paint.type) {
        case "SOLID":
          return { ...shared, color: paint.color };
        case "GRADIENT_LINEAR":
        case "GRADIENT_RADIAL":
        case "GRADIENT_ANGULAR":
        case "GRADIENT_DIAMOND":
          return {
            ...shared,
            gradientTransform: paint.gradientTransform,
            gradientStops: paint.gradientStops.map(({ color, position }) => ({ color, position })),
          };
        case "IMAGE": {
          if (paint.imageHash !== null) this.images.add(paint.imageHash);
          const filters = Object.values(paint.filters ?? {});
          return {
            ...shared,
            imageHash: paint.imageHash,
            scaleMode: paint.scaleMode,
            imageTransform: paint.imageTransform,
            rotation: paint.rotation,
            filtered: filters.some((amount) => amount !== 0),
          };
        }
        default:
          return shared;
      }
    });
  }

  private text(node: TextNode): object {
    const segments = node.getStyledTextSegments([
      "fontName",
      "fontSize",
      "fontWeight",
      "lineHeight",
      "letterSpacing",
      "textDecoration",
      "textCase",
      "hyperlink",
      "fills",
      "listOptions",
      "indentation",
    ]);
    return {
      alignHorizontal: node.textAlignHorizontal,
      alignVertical: node.textAlignVertical,
      autoResize: node.textAutoResize,
      paragraphSpacing: known(node.paragraphSpacing),
      paragraphIndent: known(node.paragraphIndent),
      segments: segments.map((segment) => ({
        characters: segment.characters,
        fontFamily: segment.fontName.family,
        fontStyle: segment.fontName.style,
        fontWeight: segment.fontWeight,
        fontSize: segment.fontSize,
        lineHeight: segment.lineHeight.unit === "AUTO" ? {} : measure(segment.lineHeight),
        letterSpacing: measure(segment.letterSpacing),
        textDecoration: segment.textDecoration,
        textCase: segment.textCase,
        link: segment.hyperlink?.type === "URL" ? segment.hyperlink.value : null,
        fills: this.paints(segment.fills),
        list: segment.listOptions.type === "NONE" ? null : segment.listOptions.type,
        indentation: segment.indentation,
      })),
    };
  }
}

function measure({ unit, value }: { unit: "PIXELS" | "PERCENT"; value: number }): object {
  return { value, percent: unit === "PERCENT" };
}

function effect(effect: Effect): object {
  const shared = { type: effect.type, visible: effect.visible };
  switch (effect.type) {
    case "DROP_SHADOW":
    case "INNER_SHADOW":
      return {
        ...shared,
        color: effect.color,
        offset: effect.offset,
        radius: effect.radius,
        spread: effect.spread,
        blendMode: effect.blendMode,
      };
    case "LAYER_BLUR":
    case "BACKGROUND_BLUR":
      return { ...shared, radius: effect.radius };
    default:
      return shared;
  }
}

function corners(node: SceneNode): object {
  return {
    ...("cornerRadius" in node ? { cornerRadius: known(node.cornerRadius) } : {}),
    ...("cornerSmoothing" in node ? { cornerSmoothing: node.cornerSmoothing } : {}),
    ...("topLeftRadius" in node
      ? {
          cornerRadii: [
            node.topLeftRadius,
            node.topRightRadius,
            node.bottomRightRadius,
            node.bottomLeftRadius,
          ],
        }
      : {}),
    ...("clipsContent" in node ? { clipsContent: node.clipsContent } : {}),
    ...("arcData" in node ? { arcData: node.arcData } : {}),
    ...("pointCount" in node ? { pointCount: node.pointCount } : {}),
  };
}

function outline(node: SceneNode): object {
  const own = node.type === "VECTOR" ? node.vectorPaths : [];
  if (own.length > 0) return { paths: own };
  const drawn = node.type === "VECTOR" || node.type === "STAR" || node.type === "BOOLEAN_OPERATION";
  return drawn ? { paths: node.fillGeometry } : {};
}

function layout(node: SceneNode): object {
  if (!("layoutMode" in node) || node.layoutMode === "NONE") return {};
  const shared = {
    layoutMode: node.layoutMode,
    padding: [node.paddingTop, node.paddingRight, node.paddingBottom, node.paddingLeft],
    strokesIncludedInLayout: node.strokesIncludedInLayout,
  };
  if (node.layoutMode === "GRID") {
    const columns = node.gridColumnSizes;
    const even = columns.every(({ type, value }) => type === "FLEX" && value === columns[0]?.value);
    return {
      ...shared,
      grid: {
        rowGap: node.gridRowGap,
        columnGap: node.gridColumnGap,
        columns: node.gridColumnCount,
        evenColumns: even,
      },
    };
  }
  return {
    ...shared,
    layoutWrap: node.layoutWrap,
    itemSpacing: node.itemSpacing,
    counterAxisSpacing: node.counterAxisSpacing,
    primaryAxisAlignItems: node.primaryAxisAlignItems,
    counterAxisAlignItems: node.counterAxisAlignItems,
    itemReverseZIndex: node.itemReverseZIndex,
  };
}

/** How the layer sizes itself and takes part in the layout around it. */
function place(node: SceneNode): object {
  const parent = node.parent;
  const inGrid = parent !== null && "layoutMode" in parent && parent.layoutMode === "GRID";
  return {
    ...("layoutSizingHorizontal" in node
      ? {
          layoutSizingHorizontal: node.layoutSizingHorizontal,
          layoutSizingVertical: node.layoutSizingVertical,
        }
      : {}),
    ...("layoutPositioning" in node ? { layoutPositioning: node.layoutPositioning } : {}),
    ...("minWidth" in node
      ? {
          minWidth: node.minWidth,
          maxWidth: node.maxWidth,
          minHeight: node.minHeight,
          maxHeight: node.maxHeight,
        }
      : {}),
    ...(inGrid && "gridRowAnchorIndex" in node
      ? {
          gridPlace: [
            node.gridRowAnchorIndex,
            node.gridColumnAnchorIndex,
            node.gridRowSpan,
            node.gridColumnSpan,
          ],
        }
      : {}),
  };
}
