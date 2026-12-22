Browser extension to enable fast shift+hovering over text to quickly perform
dictionary lookups.

![Shift+hovering over text to quickly perform a dictionary lookup](https://github.com/udoprog/jpv/blob/main/extension/screencaps/screencap-ff.png?raw=true)

## Building

Building depends on:
* `make`.
* `node` 22.22 or later.
* ImageMagick (`convert`) for the icons, and `zip` for the packages.
* An operating system that can run all of those or WSL.

To build and package:

```
make firefox
make
```

> Note: replace `firefox` with `chrome` in case you're building the chrome
> extension. This picks the `manifest.json` which goes into every package.

## Developing

Once built as above, this directory can be loaded as an unpacked extension. To
only rebuild its scripts, run:

```
npm run build
```

Or have them rebuilt as they change:

```
npm run watch
```

To run the tests:

```
npm test
```
