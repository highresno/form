# Words

| Word | Means | Where |
| --- | --- | --- |
| Text and shapes, form | an outline with depth and bevel that can always be changed | `app_project::Form`, `panels/forms.rs` |
| Sheet | one flat outline with its holes: a letter, a star | `app_outline::Sheet` |
| Source | the model as it was opened, and the text and shapes beside it | `app_mesh` |
| Quads | the mesh that is unwrapped and painted: new, or from the file | `QuadMesh` |
| High poly, low poly | the model that is baked from, and the one baked onto | `Project::others`, `Loaded::high`, `Loaded::low` |
| Given map | a map from a file in place of a baked one | `Bake::given`, `given.rs` |
| Mesh from file | the model used just as it came | `Retopo::keep`, `shape.rs` |
| Edited mesh | the mesh he works on by hand | `Retopo::hand`, `app_retopo::hand`, `mesh.rs` |
| Step | one change on top of the automatic quads | `app_retopo::Step` |
| Mark, offer | where automatic quads are wanted, and the quads he sees before he accepts them | `app_retopo::fill`, `app/src/fill.rs` |
| Shape (in Retopo) | an outline laid into the mesh with quads inside; not the shapes in "Text and shapes" | `app_retopo::shape`, `app/src/shape.rs` |
| Strip, ring around | quads along a drawn line; a ring of points where something round is cut across | `app_retopo::strip`, `app_retopo::around`, `app/src/strip.rs` |
| Under | the model and the mesh that new quads are laid on and beside | `app_retopo::under` |
| Odd point | where not four quads meet | `field.rs` |
| Island, seam | a piece of the flat map, and a cut | `app_uv` |
| Mask | where a layer shows; generated or painted | `app_project::layers` |
| Smart filter | a change on a layer or mask that can be edited later | `app_project::Filter` |
| Look, Material, Wear, Filter | the tabs of the asset browser | `shelf.rs` |
| Tip | the picture a brush stamps along a stroke | `app_project::Tip`, `paint.rs` |
| Decal | a picture that lies on one place of the model, as a layer | `app_project::Decal`, `decals.rs` |
| Collection, pack | the master library that is fetched, and one packed file of it | `app_collection` |
| Channel | Stable or Experimental | `app_update::Channel` |
| Put aside, take up | what is open, over an update | `home.rs` |
| Canvas | the panel with the model in 3D | `view.rs` |
| UV map | the panel with the model laid flat | `view.rs` |
| Properties | the panel for what is chosen in the list | `panels/` |
| Asset browser | the panel with looks, materials and decals to pick | `shelf.rs` |
| Layers, Maps, Islands, Steps and parts | the list panel, by workspace | `panels/`, `Panel::List` |
| Workspace | Retopo, UV, Bake or Paint | `app.rs` |
| Layout | how the panels lie, with a name; each workspace has its own | `app_docking`, `layout.rs` |
| Area | one place in a layout, with one panel or several behind tabs | `app_docking::Area` |
| Aim | where what he drags from the asset browser will lie: one part, the selection or all of it | `aim.rs`, `app_engine::Aim` |
