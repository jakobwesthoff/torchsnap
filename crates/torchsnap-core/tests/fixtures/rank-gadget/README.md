# rank-gadget

Test fixture built with the release profile the shipped gadgets use. Its
search ranks its rows with `ui::rank` and asks for no list filter, so the
name-section test (`tests/matcher_name_section.rs`) shows that the second
entry point into the model crate's matcher links the matcher too.
