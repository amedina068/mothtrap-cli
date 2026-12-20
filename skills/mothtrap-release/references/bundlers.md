# Bundlers and map names

The facts of mothtrap-cli 0.1.0-beta.1 for step 3 to step 5 of the release workflow: the bundler config, the release name in the app, and the names of the maps.

## How the server matches a map

The server matches a map to a JS file by its name. The name of a map is the `--url-prefix`, then the path of the map under the uploaded folder.

- `~/` at the start matches each host. Thus `~/assets/app.js.map` matches `https://shop.example.com/assets/app.js`.
- The name without `.map` must be the URL path of the JS file in the browser.
- If a JS file names a map with another name, the CLI sends the map as `<JS file>.map`.

`--dry-run` prints the name of each map. Compare each name with the URL of its JS file in the browser before the first upload.

## Vite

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

The Laravel Vite plugin writes to `public/build/assets/`, and the site serves them at `/build/assets/`. Upload that folder with its URL path:

```sh
mothtrap sourcemaps upload public/build/assets --release "$GITHUB_SHA" --url-prefix '~/build/assets/' --dry-run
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

If the app is not at the site root, Vite `base` is the URL path of the app. Put it in `--url-prefix`, for example `--url-prefix '~/shop/'` for `base: '/shop/'`.

## webpack

```js
// webpack.config.js
module.exports = {
  devtool: 'hidden-source-map',
}
```

Find `output.path` and `output.publicPath` in the config. Upload the folder of `output.path`. If `publicPath` is not `/`, put it in the prefix:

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
<!-- mothtrap-cli-version: 0.1.0-beta.1 sha256: 843c01e1a61a053eb34b30d853d5512994988354b2da398c5b78c0d976b2738f -->
