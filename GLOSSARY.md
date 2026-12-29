# Words

| Word | Means | Where |
| --- | --- | --- |
| Source | the model as it was opened | `app_mesh` |
| Quads | the new mesh | `QuadMesh` |
| Step | one change on top of the automatic quads | `app_retopo::Step` |
| Odd point | where not four quads meet | `field.rs` |
| Island, seam | a piece of the flat map, and a cut | `app_uv` |
| Mask | where a layer shows; generated or painted | `app_project::layers` |
| Smart filter | a change on a layer or mask that can be edited later | `app_project::Filter` |
| Look, Material, Wear, Filter | the tabs of the shelf | `shelf.rs` |
| Tip | the picture a brush stamps along a stroke | `app_project::Tip`, `paint.rs` |
| Decal | a picture that lies on one place of the model, as a layer | `app_project::Decal`, `decals.rs` |
| Collection, pack | the master library that is fetched, and one packed file of it | `app_collection` |
| Channel | Stable or Experimental | `app_update::Channel` |
| Put aside, take up | what is open, over an update | `home.rs` |
