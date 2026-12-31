// Layers that came from Ink keep the ID they have there, in the plugin's own data on the layer.

const KEY = "ink";

export function keepInkId(node: SceneNode, id: string) {
  // Copies of the layer take the data along, so it says whose it is.
  node.setPluginData(KEY, `${node.id} ${id}`);
}

export function inkId(node: SceneNode): string | undefined {
  const [owner, ...rest] = node.getPluginData(KEY).split(" ");
  return owner === node.id && rest.length > 0 ? rest.join(" ") : undefined;
}
