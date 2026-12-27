# folderfox-chipstream

[FolderFox](https://github.com/kitsuneorg/folderfox) plugin that uses chipstream to display metadata for VGM, VGZ, MDX,
S98, and XGM v1 files in columns and previews. 

VGM, VGZ, and MDX previews can also request audio playback in a compatible
FolderFox build. This requires Linux, FolderFox built with
`--features gstreamer-playback`, and an installed `chipstreamsrc` GStreamer
plugin. S98 and XGM remain metadata-only.

![FolderFox chipstream plugin](assets/images/folderfox-chipstream-01.png)

## Build the plugin

Requires Rust.

```sh
cargo plugin-build
```

This builds the release binary and copies it into `plugin/` alongside `plugin.json`.
