async (css, html) => {
  const style = document.createElement("style");
  style.textContent = css;
  document.head.append(style);
  const body = document.body;
  body.innerHTML = html;
  await Promise.all([...document.images].map(image => image.decode().catch(() => {})));
  await document.fonts.ready;
  const nodes = [...body.childNodes].filter(node =>
    node.nodeType === Node.ELEMENT_NODE || (node.nodeType === Node.TEXT_NODE && node.data.trim()));
  if (!nodes.length) return null;
  if (nodes.length === 1 && nodes[0] instanceof Element &&
      getComputedStyle(nodes[0]).display !== "contents") {
    return "body > :first-child";
  }
  return "body";
}
