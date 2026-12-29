# Form (working name), version 1

A standalone Windows program for hard-surface models: open a model, lay clean quads over it, unwrap, bake, paint in layers, export. Everything can be changed later. The approved picture of it is the prototype `form-v1`.

- **Retopo**: automatic quads over any OBJ, GLB, glTF or STL; a list of steps on top (guide, density, move, relax, add and remove loop); lock a part; X, Y, Z symmetry; or use the mesh as it is.
- **UV**: seams by angle and along the lines of the quads, cut and join by hand, move islands, checker.
- **Bake**: normal, ambient occlusion, curvature, thickness, position, part ID.
- **Paint**: layers of paint, fill, material and adjustment, with blend modes, generated and painted masks, smart filters on a layer or its mask, patterns and effects. Brush on the model and on the flat map. Looks, materials, wear and filters on the shelf. Brush tips are pictures from the library.
- **Export**: OBJ with quads, GLB with textures inside, PNG textures, baked maps. Projects are saved as `.form`.
- **Camera**: as in Blender.

Not in version 1: decals, an update button, UDIM, animation, placing single quads by hand.
Known limits: small knurled parts (the cap of the sample) get spiral loops; broken models (overlapping faces) give broken quads.
