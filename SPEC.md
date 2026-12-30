# Form (working name), version 1

A standalone Windows program for hard-surface models: open a model, lay clean quads over it, unwrap, bake, paint in layers, export. Everything can be changed later. The approved picture of it is the prototype `form-v1`.

- **New file** (Ctrl+N): an empty project. A model with no points is allowed everywhere; its box is the room something is going to stand in.
- **Retopo**: automatic quads over any OBJ, GLB, glTF or STL; a list of steps on top (guide, density, move, relax, add and remove loop); lock a part; X, Y, Z symmetry; or use the mesh as it is.
- **UV**: seams by angle and along the lines of the quads, cut and join by hand, move islands, checker.
- **Bake**: normal, ambient occlusion, curvature, thickness, position, part ID.
- **Paint**: layers of paint, fill, material and adjustment, with blend modes, generated and painted masks, smart filters on a layer or its mask, patterns and effects. Brush on the model and on the flat map. Looks, materials, wear and filters in the asset browser. Brush tips are pictures from the library.
- **Masks**: every layer has one master mask, the small picture in Layers, over all its content, filters and masks. Click it to paint black and white on it, as in Imagine. Under a layer lie its filters and masks as rows, last one on top (`panels/inside.rs`). Painted masks lie among the smart ones and are see-through until painted. Every filter has a mask. Layers lie in groups (`app_project/src/order.rs`: the list stays flat, what is in a group lies right below it), can be clipped to the one below, and a mask can be linked: the same number in `Cover::link` makes them follow each other (`Project::follow`). One system for every mask: `Cover` in `app_project`, `panels/covers.rs` for clicks, menu, drag and values.
- **Selection**: tool W in Paint. A press takes the surface to the next sharp edge, twice the whole part; island, face and lasso (L) in the bar. Shift adds, Alt takes away. While something is chosen the brush and fill stay inside, and new fill and adjust layers get it as their mask. An `Area` (`app_project/src/area.rs`) is a list of steps in space on the model, not in the maps, so it holds through a new shape; `app_engine/src/area.rs` lays it into the maps, `crates/app/src/pick.rs` is the tool.
- **Shapes**: rectangle, circle, polygon and gradients are masks (`MaskKind::SHAPES`) with a place on the model, the same `Decal` place as a decal has, so G, R, S and the handles are the same code (`crates/app/src/decals.rs`). A gradient is drawn by dragging with the tool.
- **Smart masks** read the model and, unless turned off for the mask (`Mask::below`), what the layers below build up: the pass `built` in `layer.wgsl` puts their height and normals into the shade, edges and normal the mask reads. **My recipes** in the asset browser are the smart masks and filters of a layer, kept as files next to the settings (`OwnRecipe`, `crates/app/src/own.rs`). Nothing painted and nothing that lies on one place goes in.
- **Drag to the model**: looks, materials, wear, filters and pictures go from the asset browser onto the part under the pointer, onto the selection, or with Shift onto the whole model. What will be covered is purple before he lets go.
- **Decals**: signs, tape, screws and leaks from the collection lie on one place of the model as a layer. Handles, or G, R and S as in Blender, move, turn and scale them.
- **Export**: OBJ with quads, GLB with textures inside, PNG textures, baked maps. Projects are saved as `.form`.
- **Camera**: as in Blender. The wheel goes to what is under the pointer and turning goes around it.
- **Panels**: dragged, swapped, split, joined, tabbed and floated as in Create. Each workspace keeps its own named layouts.
- **Collection and updates**: the app fetches the master collection and what is new in it, and builds new versions of itself on his PC. See `docs/updates.md`.

Not in version 1: UDIM, animation, placing single quads by hand.
Known limits: small knurled parts (the cap of the sample) get spiral loops; broken models (overlapping faces) give broken quads.
