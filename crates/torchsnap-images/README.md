# torchsnap-images

Everything the host does with pictures: the pool that decodes them, the
cache that keeps processed icons on disk, and the icons of installed
applications.

## How it works

Pictures that a gadget or a website supplied are decoded by code that can
run for a very long time on a hostile input, and a thread cannot be
interrupted. `image_pool::ImagePool` runs these jobs on threads of its own,
so a decode that never ends holds one of few threads and no thread that a
gadget call needs. Each source of pictures gets a share of the pool: places
for its running jobs (two for a gadget, one for a website) and a short
queue. A job that runs far longer than any picture needs counts as hung, and
the pool starts another thread in its place, up to `MAX_HUNG` such threads.
A gadget whose places all hold hung jobs loses its queue, and its card says
so through the `Pictures` host note of `torchsnap-host-api`.

`icons::IconCache` is a disk cache of processed icons. Each gadget scopes its
icons under its own subdirectory, files are sharded by the first two hex
characters of the key and a source modification time marks an icon stale.
`process_icon` is the one place that resizes an icon and encodes it as WebP.
`AppIconResolver` turns a bundle identifier into the path of a cached icon.
It asks the cache's `AppLookup` where the application lives and what its
icon looks like. The embedding application implements `AppLookup` over the
operating system, so this crate contains no platform code.

## Getting started

1. Use the pool of the process for decode jobs. `ImagePool::new(threads)`
   builds one of its own for a test.

   ```rust
   let pool = ImagePool::shared();
   ```

2. Build the icon cache over a directory and hand it the platform's answers.

   ```rust
   let cache = IconCache::new(base_dir).with_app_lookup(Arc::new(PlatformAppLookup));
   let resolver = AppIconResolver::new(Arc::new(cache));
   ```

3. Resolve the icon of an application for a gadget.

   ```rust
   let path = resolver.resolve("test-gadget", "com.apple.finder");
   ```

The `test-support` feature adds `ImagePool::mark_job` and `running_ids`, for
tests of a hang. Only dev-dependencies enable it.
