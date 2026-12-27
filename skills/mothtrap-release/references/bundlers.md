# Bundlers and map names

The facts of mothtrap-cli 0.3.0 for step 3 to step 5 of the release workflow: the bundler config, the release name in the app, and the names of the maps.

## How the server matches a map

The server matches a map to a JS file by its name. The CLI finds the name in the build:

- Next.js: `~/_next/static/` for the browser part, with `basePath` and `assetPrefix`. For the server part, `~/` and the full path of the file.
- SvelteKit and Astro with a server part: `~/` for `client/`. For the server part, `~/` and the full path of the file.
- A folder with an `index.html`: the folder of the scripts in the script tags. A relative URL in a tag does not count.
- A folder in `public/`: the path under `public/`.
- Another folder: `~/`, then the path of the map under the folder.

`--url-prefix` replaces these rules. Then the name of a map is the prefix and the path of the map under the uploaded folder.

- `~/` at the start matches each host. Thus `~/assets/app.js.map` matches `https://shop.example.com/assets/app.js`.
- The name without `.map` must be the URL path of the JS file in the browser.
- If a JS file names a map with another name, the CLI sends the map as `<JS file>.map`.

`--dry-run` prints the name of each map. Compare each name with the URL of its JS file in the browser before the first upload.

## Next.js

```js
// next.config.js
module.exports = {
  productionBrowserSourceMaps: true,
}
```

Next.js 16 writes the server maps with its default build. With `next build --webpack`, also set `experimental.serverSourceMaps: true`. Upload both parts with one command, in the folder of the app:

```sh
mothtrap sourcemaps upload --release "$GITHUB_SHA" --delete-after
```

Give the release name to the browser SDK at build time, and to the server SDK at run time:

```sh
NEXT_PUBLIC_MOTHTRAP_RELEASE="$GITHUB_SHA" npm run build
```

Node.js sends the full path of each server file. If the app runs in another folder, for example `/app` in a container, upload the server part with that path. Run this command before the command with `--delete-after`:

```sh
mothtrap sourcemaps upload .next/server --release "$GITHUB_SHA" --url-prefix '~/app/.next/server/'
```

## Vite

Use the plugin `@mothtrap/vite`, which needs no release and no upload command. For a server older than v0.12.0, use this config and `sourcemaps upload`:

```ts
// vite.config.ts
import { defineConfig } from 'vite'

export default defineConfig({
  build: {
    sourcemap: 'hidden',
  },
})
```

Vite writes the files to `dist/assets/`, and the site serves them at `/assets/`. Upload `dist` with the default prefix:

```sh
mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --dry-run
```

The Laravel Vite plugin writes to `public/build/assets/`, and the site serves them at `/build/assets/`. The CLI finds this path:

```sh
mothtrap sourcemaps upload public/build --release "$GITHUB_SHA" --dry-run
```

Give the release name to the SDK at build time:

```sh
VITE_MOTHTRAP_RELEASE="$GITHUB_SHA" npm run build
```

Then pass `import.meta.env.VITE_MOTHTRAP_RELEASE` to the `release` option of the SDK. For example, the Vue SDK `@mothtrap/vue`:

```js
app.use(createMothtrap({
  url: import.meta.env.VITE_MOTHTRAP_URL,
  key: import.meta.env.VITE_MOTHTRAP_BROWSER_KEY,
  release: import.meta.env.VITE_MOTHTRAP_RELEASE,
}))
```

If the app is not at the site root, Vite `base` is the URL path of the app. The CLI reads it from the script tags of `dist/index.html`. If the build has no `index.html`, add the path, for example `--url-prefix '~/shop/'` for `base: '/shop/'`.

## webpack

```js
// webpack.config.js
module.exports = {
  devtool: 'hidden-source-map',
}
```

Find `output.path` and `output.publicPath` in the config. Upload the folder of `output.path`. If the folder has an `index.html`, the CLI finds `publicPath`. If it has none, and `publicPath` is not `/`, put it in the prefix:

```sh
mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --url-prefix '~/static/' --dry-run
```

To give the release name to the app, use the `DefinePlugin` of webpack:

```js
new webpack.DefinePlugin({
  'process.env.MOTHTRAP_RELEASE': JSON.stringify(process.env.GITHUB_SHA),
})
```

## Other bundlers

| Bundler | Hidden source maps |
|---|---|
| Rollup | `output.sourcemap: 'hidden'` |
| esbuild | `--sourcemap=external` |

If the bundler has no hidden mode, build normal source maps. The upload still works. `--delete-after` then removes the maps, but the `sourceMappingURL` comment stays in the JS files.

## A CDN or a full URL

If the JS files are on a CDN host, the prefix can be a full URL. Then the map matches that host only:

```sh
mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --url-prefix 'https://cdn.example.com/shop/' --dry-run
```

## Map errors

The CLI checks each map with the parser of the server before the upload. If one map fails, the CLI sends nothing and exits 20. `errors` has one item for each bad map.

- A map must be version 3.
- If a map has a `debugId`, it must be a UUID.
- A map larger than 48 MiB stops the command with exit 20.
- A `413` exits 20 with the code `request_too_large`. A web server or a proxy in front of Mothtrap has a body limit under 50 MiB. Ask the user to set the limit to 50 MiB, for example `client_max_body_size 50m;` in nginx.
<!-- mothtrap-cli-version: 0.3.0 sha256: d9dc7625234fa6a1b4fa6654c401b397d16f0aba2f3ea42097f12ecbcac34631 -->
