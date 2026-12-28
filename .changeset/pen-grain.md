---
default: patch
---

On Windows, imported Pen shaders use the graphics card's pixel coordinates for grain, keeping fine texture steady across still and animated frames. Large photos in linked Pen shaders now use a filtered texture sized for the layer.
