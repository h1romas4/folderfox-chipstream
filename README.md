# folderfox-chipstream

[FolderFox](https://github.com/kitsuneorg/folderfox) plugin that uses chipstream to display metadata for VGM, VGZ, MDX,
S98, and XGM v1 files in columns and previews. For multi-track XGM files, metadata
and length are shown for the first track.

![FolderFox chipstream plugin](assets/images/folderfox-chipstream-01.png)

## Build the plugin

Requires Rust.

```sh
cargo plugin-build
```

This builds the release binary and copies it into `plugin/` alongside `plugin.json`.
