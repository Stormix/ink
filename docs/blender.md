# Send models from Blender

The add-on in [tools/blender](../tools/blender/ink_link) places what you select in Blender in an open design, and updates it there when you send it again. It needs Blender 4.2 or later. [3D models](appearance.md#3d-models) explains what Ink draws.

## Install

1. Download [Ink-Blender-Add-on.zip](https://github.com/stormixlabs/ink/releases/latest/download/Ink-Blender-Add-on.zip). Leave it zipped.
2. In Blender, open **Edit > Preferences > Get Extensions**.
3. Choose **Install from Disk** in the menu at the top right and pick the ZIP.

Get the add-on again when you update Ink, so that the two fit together.

To pack it from a checkout, run this at the root.

```sh
git archive --format=zip -o target/Ink-Blender-Add-on.zip HEAD:tools/blender/ink_link
```

## Send

1. Open the design in Ink. Keep only one Ink window open.
2. In Blender’s 3D view, press N, open the **Ink** tab and choose **Connect to Ink**.
3. Ink names the Blender file and the design. Choose **Allow**.
4. Select objects in Object Mode and choose **Send to Ink**.

The model lands in the middle of the view. Turn it, light it and duplicate it like any other. After a change in Blender, select the same objects and send again. Every view shows the new model in one undo step and keeps its own camera, light and [artwork](appearance.md#put-a-layer-on-a-model).

The connection belongs to that one design and lasts until you close the design, Ink or Blender. The design keeps its links, so after you connect again the next send still updates the model.

Actions of the objects come along as [clips](appearance.md#play-a-clip) with their names. Skeletons and shape keys stay in the form they have when you send.

## What counts as the same model

The add-on writes an `ink_id` property on the objects you send and on their materials, so renaming them changes nothing. Save the Blender file to keep the IDs. A duplicate gets an ID of its own.

A model is the set of objects you selected. Selecting more or fewer places a new model. To add parts to a model later, parent them all to one object and send that object. Its children come along.

Objects linked from another Blender file can’t take an ID. Make them local first. Their materials can stay linked.

To keep a view as it is, select it in Ink and choose **Unlink from Blender** under its 3D model fill. Other views stay linked.

## What Blender can reach

Blender can place and update models in the design you allowed, and nothing else. It can’t read the design. Ink accepts it over a pipe or socket that only your user account can open, never over the network. The model passes through a private folder in Ink’s data folder and is deleted once it’s read. Of an object’s custom properties, only `ink_id` is sent. Models can be up to 64 MB.
