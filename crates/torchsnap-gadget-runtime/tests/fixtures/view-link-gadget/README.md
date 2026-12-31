# view-link-gadget

Test fixture built on the gadget SDK. Its view `docs` (prefix `dd `) is a
markdown document with one https link, and it reports the problem "the docs
are stale" when it opens. The tests use it to check that a click on a view's
link opens it through the host, and that a problem a view reports reaches
the host.

Its manifest grants the opener the scheme `https`, which the link needs.
