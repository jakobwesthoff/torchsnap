# rank-gadget

Test fixture built with the release profile the shipped gadgets use. Its
search ranks its rows with `ui::Matcher` and builds no view, so the
name-section test (`tests/matcher_name_section.rs`) shows that a search
links the matcher as a view's list does.
