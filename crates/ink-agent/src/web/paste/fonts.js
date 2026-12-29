// Only installed in Paste HTML's private, offline world.
globalThis.inkFonts = (() => {
  let bytes;
  return {
    start(size) {
      bytes = new Uint8Array(size);
    },
    append(offset, data) {
      const binary = atob(data);
      for (let i = 0; i < binary.length; i++) bytes[offset + i] = binary.charCodeAt(i);
    },
    async load(family, weight, style) {
      try {
        const face = new FontFace(family, bytes, { weight, style });
        await face.load();
        document.fonts.add(face);
        return true;
      } catch {
        return false;
      } finally {
        bytes = null;
      }
    },
    async ready() {
      document.body.getBoundingClientRect();
      await document.fonts.ready;
      return true;
    },
  };
})();
