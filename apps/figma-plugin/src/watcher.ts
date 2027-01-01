/** Which layers directly on the page may look different now. */
export type Changed = ReadonlySet<string> | "all";

/** Notices edits on one page, by this person and by everyone else in the file. */
export class Watcher {
  private page: PageNode | undefined;
  private changed: Set<string> | "all" = new Set();
  /** The layer directly on the page that each layer was in when it was read. */
  private readonly homes = new Map<string, string>();

  constructor(private readonly tell: () => void) {
    // Figma does not say which layers use a style.
    figma.on("stylechange", () => {
      if (!this.page) return;
      this.changed = "all";
      this.tell();
    });
  }

  follow(page: PageNode) {
    this.changed = new Set();
    if (page === this.page) return;
    this.page?.off("nodechange", this.notice);
    this.page = page;
    this.homes.clear();
    page.on("nodechange", this.notice);
  }

  /** What changed since the last time. Edits during the reading that follows count as new. */
  take(): Changed {
    const { changed } = this;
    this.changed = new Set();
    return changed;
  }

  remember(root: SceneNode) {
    const visit = (node: SceneNode) => {
      this.homes.set(node.id, root.id);
      if ("children" in node) node.children.forEach(visit);
    };
    visit(root);
  }

  private readonly notice = ({ nodeChanges }: NodeChangeEvent) => {
    for (const { node } of nodeChanges) {
      // Where it was matters too, when it moved or went away.
      const last = this.homes.get(node.id);
      if (last !== undefined) this.mark(last);
      if (node.removed) {
        this.homes.delete(node.id);
        continue;
      }
      let home: BaseNode = node;
      let isShared = false;
      while (home.parent && home.parent.type !== "PAGE") {
        isShared ||= home.type === "COMPONENT";
        home = home.parent;
      }
      // Copies of a component change along with it, wherever they are.
      if (isShared || home.type === "COMPONENT" || home.type === "COMPONENT_SET") this.changed = "all";
      else this.mark(home.id);
    }
    this.tell();
  };

  private mark(root: string) {
    if (this.changed !== "all") this.changed.add(root);
  }
}
